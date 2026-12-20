use super::Host;
use anyhow::{Context, Result};
use capture::{
    EncoderKind, FrameSource, VideoEncoder,
    platform::{AdaptiveEncoder, Device, Scaler, output_size, primary},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    sync::mpsc::{self, UnboundedSender},
    task::JoinHandle,
};
use webrtc::{
    media::Sample,
    rtcp::payload_feedbacks::{
        full_intra_request::FullIntraRequest, picture_loss_indication::PictureLossIndication,
    },
};

const PERIOD: Duration = Duration::from_nanos(1_000_000_000 / 30);

pub enum StreamNotice {
    Encoder(EncoderKind),
    Failed(String),
}

pub struct Pipeline {
    stop: Arc<AtomicBool>,
    feedback: JoinHandle<()>,
    writer: JoinHandle<()>,
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.feedback.abort();
        self.writer.abort();
    }
}

impl Host {
    pub fn desktop(&self, software: bool, notices: UnboundedSender<StreamNotice>) -> Pipeline {
        self.stream(
            move || {
                let device = Device::new()?;
                let source = primary(device.clone())?;
                let size = source.size();
                let scaler = Scaler::new(device.clone(), size)?;
                let encoder = AdaptiveEncoder::new(device, output_size(size), software);
                Ok((source, Some(scaler), Box::new(encoder)))
            },
            notices,
        )
    }

    pub fn stream<F>(&self, open: F, notices: UnboundedSender<StreamNotice>) -> Pipeline
    where
        F: FnOnce() -> Result<(Box<dyn FrameSource>, Option<Scaler>, Box<dyn VideoEncoder>)>
            + Send
            + 'static,
    {
        let key = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let sender = self.sender.clone();
        let requested = key.clone();
        let feedback = tokio::spawn(async move {
            while let Ok((packets, _)) = sender.read_rtcp().await {
                if packets.iter().any(|packet| {
                    packet.as_any().is::<PictureLossIndication>()
                        || packet.as_any().is::<FullIntraRequest>()
                }) {
                    requested.store(true, Ordering::Release);
                }
            }
        });
        let track = self.track.clone();
        let (tx, mut rx) = mpsc::channel::<Sample>(1);
        let writer = tokio::spawn(async move {
            while let Some(sample) = rx.recv().await {
                if track.write_sample(&sample).await.is_err() {
                    break;
                }
            }
        });
        let stopped = stop.clone();
        std::thread::spawn(move || {
            let run = || -> Result<()> {
                let (mut source, mut scaler, mut encoder) = open()?;
                let mut reported = None;
                let mut deadline = Instant::now();
                while !stopped.load(Ordering::Acquire) {
                    let mut frame = source.next_frame()?;
                    if stopped.load(Ordering::Acquire) {
                        break;
                    }
                    if let Some(s) = scaler.as_mut() {
                        frame = s.convert(&frame)?;
                    }
                    if key.swap(false, Ordering::AcqRel) {
                        encoder.request_keyframe();
                    }
                    let data = encoder.encode(&frame)?;
                    if reported != Some(encoder.kind()) {
                        reported = Some(encoder.kind());
                        let _ = notices.send(StreamNotice::Encoder(encoder.kind()));
                    }
                    if !data.is_empty() && !stopped.load(Ordering::Acquire) {
                        tx.blocking_send(Sample {
                            data: data.into(),
                            duration: PERIOD,
                            ..Default::default()
                        })
                        .context("track closed")?;
                    }
                    deadline = (deadline + PERIOD).max(Instant::now());
                    std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
                }
                Ok(())
            };
            if let Err(e) = run()
                && !stopped.load(Ordering::Acquire)
            {
                let _ = notices.send(StreamNotice::Failed(format!("{e:#}")));
            }
        });
        Pipeline {
            stop,
            feedback,
            writer,
        }
    }
}
