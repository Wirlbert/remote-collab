use super::Host;
use anyhow::{Context, Result};
use capture::{
    AudioEncoder, EncoderKind, FrameSource, VideoEncoder,
    platform::audio::{AudioFrame, AudioSource, PERIOD as AUDIO_PERIOD},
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioNotice {
    Available,
    Unavailable,
    SendFailed,
}

// The track survives pipeline restarts. Keep its next RTP timestamp on the
// same monotonic timeline, including time with no capture thread running.
#[derive(Clone, Default)]
pub(super) struct AudioClock(Arc<tokio::sync::Mutex<Option<Instant>>>);

impl AudioClock {
    async fn write<F: Future<Output = bool>>(
        &self,
        now: Instant,
        sample: Sample,
        write: &mut impl FnMut(Sample) -> F,
    ) -> bool {
        let mut clock = self.0.lock().await;
        let next = clock.get_or_insert(now);
        while now.saturating_duration_since(*next) >= AUDIO_PERIOD {
            // webrtc-rs advances the packetizer for an empty Opus payload
            // without sending RTP or burning sequence numbers. Keep each
            // increment within u32 ticks at 48 kHz, even after a long pause.
            let gap = (now - *next).min(Duration::from_secs(86_400));
            if !write(Sample {
                duration: gap,
                ..Default::default()
            })
            .await
            {
                return false;
            }
            *next += gap;
        }
        // Packetization advances the clock before the network write completes.
        *next += sample.duration;
        write(sample).await
    }
}

pub struct AudioPipeline {
    stop: Arc<AtomicBool>,
    writer: JoinHandle<()>,
}

impl Drop for AudioPipeline {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.writer.abort();
    }
}

impl Host {
    pub fn audio(&self, notices: UnboundedSender<AudioNotice>) -> AudioPipeline {
        let track = self.audio_track.clone();
        AudioPipeline::spawn(
            self.audio_clock.clone(),
            notices,
            AudioSource::new,
            move |sample| {
                let track = track.clone();
                async move { track.write_sample(&sample).await.is_ok() }
            },
        )
    }
}

trait AudioInput {
    fn poll(&mut self, now: Instant);
    fn frame(&mut self, now: Instant) -> Option<AudioFrame>;
}
impl AudioInput for AudioSource {
    fn poll(&mut self, now: Instant) {
        self.poll(now);
    }
    fn frame(&mut self, now: Instant) -> Option<AudioFrame> {
        self.next_frame(now)
    }
}

impl AudioPipeline {
    fn spawn<S: AudioInput, F: Future<Output = bool> + Send + 'static>(
        clock: AudioClock,
        notices: UnboundedSender<AudioNotice>,
        open: impl FnOnce() -> Result<S> + Send + 'static,
        write: impl FnMut(Sample) -> F + Send + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let (tx, rx) = mpsc::channel(2);
        let writer = tokio::spawn(write_audio(clock, rx, notices.clone(), write, Instant::now));
        std::thread::spawn(move || {
            let source = match open() {
                Ok(source) => source,
                Err(err) => {
                    eprintln!("Audio capture failed: {err:#}");
                    let _ = notices.send(AudioNotice::Unavailable);
                    return;
                }
            };
            if let Err(err) = run_audio(
                source,
                Instant::now(),
                |deadline| {
                    std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
                    (!stopped.load(Ordering::Acquire) && !tx.is_closed()).then(Instant::now)
                },
                |sample, captured| {
                    // Never let a stalled network writer block shutdown or build a backlog.
                    if !stopped.load(Ordering::Acquire) {
                        let _ = tx.try_send((sample, captured));
                    }
                },
            ) {
                eprintln!("Audio encoding failed: {err:#}");
                let _ = notices.send(AudioNotice::SendFailed);
            }
        });
        Self { stop, writer }
    }
}

async fn write_audio<F: Future<Output = bool>>(
    clock: AudioClock,
    mut rx: mpsc::Receiver<(Sample, bool)>,
    notices: UnboundedSender<AudioNotice>,
    mut write: impl FnMut(Sample) -> F,
    mut now: impl FnMut() -> Instant,
) {
    let mut failed_since = None;
    let mut last = None;
    while let Some((sample, captured)) = rx.recv().await {
        if !captured && last != Some(AudioNotice::Unavailable) {
            let _ = notices.send(AudioNotice::Unavailable);
            last = Some(AudioNotice::Unavailable);
        }
        let at = now();
        if clock.write(at, sample, &mut write).await {
            failed_since = None;
            // Silence sent during a capture outage is not a recovery.
            if captured && last != Some(AudioNotice::Available) {
                let _ = notices.send(AudioNotice::Available);
                last = Some(AudioNotice::Available);
            }
        } else if at.duration_since(*failed_since.get_or_insert(at)) > Duration::from_secs(1) {
            let _ = notices.send(AudioNotice::SendFailed);
            break;
        }
    }
}

fn run_audio(
    mut source: impl AudioInput,
    mut deadline: Instant,
    mut wait: impl FnMut(Instant) -> Option<Instant>,
    mut write: impl FnMut(Sample, bool),
) -> Result<()> {
    let mut encoder = AudioEncoder::new()?;
    while let Some(midpoint) = wait(deadline + AUDIO_PERIOD / 2) {
        source.poll(midpoint);
        deadline += AUDIO_PERIOD;
        let Some(now) = wait(deadline) else {
            break;
        };
        let frame = source.frame(now);
        write(
            Sample {
                data: encoder.encode(&frame.unwrap_or([0.; 1920]))?.into(),
                duration: AUDIO_PERIOD,
                ..Default::default()
            },
            frame.is_some(),
        );
        if now >= deadline + AUDIO_PERIOD {
            deadline = now;
        }
    }
    Ok(())
}

#[cfg(test)]
mod audio_tests {
    use super::*;

    struct Fake(usize, Option<std::sync::mpsc::Sender<()>>);
    impl Drop for Fake {
        fn drop(&mut self) {
            if let Some(done) = self.1.take() {
                let _ = done.send(());
            }
        }
    }
    impl AudioInput for Fake {
        fn poll(&mut self, _: Instant) {}
        fn frame(&mut self, _: Instant) -> Option<AudioFrame> {
            self.0 += 1;
            match self.0 {
                1..=25 => Some([0.; 1920]),
                26..=50 => None,
                _ => Some([0.1; 1920]),
            }
        }
    }

    async fn fake_track(
        frames: Vec<(Sample, bool)>,
        mut succeeds: impl FnMut(usize) -> bool,
    ) -> (usize, Vec<AudioNotice>) {
        let (tx, rx) = mpsc::channel(frames.len());
        for frame in frames {
            tx.try_send(frame).unwrap();
        }
        drop(tx);
        let (notices, mut events) = mpsc::unbounded_channel();
        let mut attempts = 0;
        let mut now = Instant::now();
        write_audio(
            AudioClock::default(),
            rx,
            notices,
            |sample| {
                assert!(!sample.data.is_empty());
                attempts += 1;
                std::future::ready(succeeds(attempts))
            },
            || {
                now += AUDIO_PERIOD;
                now
            },
        )
        .await;
        let mut result = vec![];
        while let Ok(notice) = events.try_recv() {
            result.push(notice);
        }
        (attempts, result)
    }

    #[tokio::test]
    async fn audio_send_failures_require_over_one_continuous_second() {
        use AudioNotice::{Available, SendFailed};
        let frames = |n| {
            (0..n)
                .map(|_| {
                    (
                        Sample {
                            duration: AUDIO_PERIOD,
                            data: vec![1].into(),
                            ..Default::default()
                        },
                        true,
                    )
                })
                .collect()
        };
        // An isolated error is followed by success without an extra notice.
        assert_eq!(
            fake_track(frames(60), |n| n != 2).await,
            (60, vec![Available])
        );
        // A successful write resets the timer. 51 failures span exactly 1 s.
        assert_eq!(
            fake_track(frames(54), |n| n == 2 || n == 54).await,
            (54, vec![Available])
        );
        assert_eq!(
            fake_track(frames(60), |n| n == 1).await,
            (53, vec![Available, SendFailed])
        );
        // A fresh pipeline must not announce On before its first success.
        assert_eq!(
            fake_track(frames(60), |_| false).await,
            (52, vec![SendFailed])
        );
    }

    #[tokio::test]
    async fn audio_clock_and_recovery() -> Result<()> {
        let start = Instant::now();
        let mut samples = Vec::new();
        run_audio(
            Fake(0, None),
            start,
            |t| (t <= start + Duration::from_secs(2)).then_some(t),
            |s, captured| samples.push((s, captured)),
        )?;
        assert_eq!(samples.len(), 100);
        assert!(
            samples
                .iter()
                .all(|(s, _)| s.duration == Duration::from_millis(20) && !s.data.is_empty())
        );
        assert!(samples[..50].iter().all(|(s, _)| s.data.len() <= 10));
        assert_eq!(
            fake_track(samples, |_| true).await,
            (
                100,
                vec![
                    AudioNotice::Available,
                    AudioNotice::Unavailable,
                    AudioNotice::Available
                ]
            )
        );
        Ok(())
    }

    #[tokio::test]
    async fn audio_track_clock_survives_toggle_and_ice_restart() {
        use webrtc::rtp::{
            codecs::opus::OpusPayloader,
            packetizer::{Packetizer, new_packetizer},
            sequence::new_fixed_sequencer,
        };
        let clock = AudioClock::default();
        let mut rtp = new_packetizer(
            1200,
            111,
            1,
            Box::new(OpusPayloader),
            Box::new(new_fixed_sequencer(1)),
            48_000,
        );
        let mut samples = Vec::new();
        let mut packets = Vec::new();
        let start = Instant::now();
        let mut now = start;
        for pause in [0, 3, 5] {
            now += Duration::from_secs(pause);
            let pipeline_clock = clock.clone();
            for _ in 0..3 {
                let sample = Sample {
                    duration: AUDIO_PERIOD,
                    data: vec![1].into(),
                    ..Default::default()
                };
                assert!(
                    pipeline_clock
                        .write(now, sample, &mut |s| {
                            samples.push((s.duration, s.prev_dropped_packets));
                            let ticks = (s.duration.as_secs_f64() * 48_000.) as u32;
                            let encoded = rtp.packetize(&s.data, ticks).unwrap();
                            assert_eq!(encoded.len(), usize::from(!s.data.is_empty()));
                            packets.extend(encoded);
                            std::future::ready(true)
                        })
                        .await
                );
                let elapsed = now - start;
                let ticks = packets
                    .last()
                    .unwrap()
                    .header
                    .timestamp
                    .wrapping_sub(packets[0].header.timestamp);
                assert!(
                    Duration::from_secs_f64(ticks as f64 / 48_000.).abs_diff(elapsed)
                        <= Duration::from_millis(40)
                );
                now += AUDIO_PERIOD;
            }
        }
        assert_eq!(packets.len(), 9);
        assert_eq!(samples.len(), 11);
        assert_eq!(samples[3], (Duration::from_secs(3), 0));
        assert_eq!(samples[7], (Duration::from_secs(5), 0));
    }

    #[tokio::test]
    async fn audio_drop_stops_even_with_blocked_writer() -> Result<()> {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (entered, mut writing) = mpsc::unbounded_channel();
        let (done, wait) = std::sync::mpsc::channel();
        let pipeline = AudioPipeline::spawn(
            AudioClock::default(),
            tx,
            move || Ok(Fake(0, Some(done))),
            move |_| {
                entered.send(()).unwrap();
                std::future::pending()
            },
        );
        assert_eq!(writing.recv().await, Some(()));
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(rx.try_recv().is_err());
        drop(pipeline);
        wait.recv_timeout(Duration::from_secs(1))?;
        Ok(())
    }
}
