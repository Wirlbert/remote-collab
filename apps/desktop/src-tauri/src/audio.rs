use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::{Duration, Instant, sleep_until};
use transport::{AudioNotice, AudioState, Host};

pub struct Sharing<P> {
    pipeline: Option<P>,
    notices: UnboundedReceiver<AudioNotice>,
    retry_at: Option<Instant>,
    pub state: Option<AudioState>,
}

impl<P> Default for Sharing<P> {
    fn default() -> Self {
        Self {
            pipeline: None,
            notices: unbounded_channel().1,
            retry_at: None,
            state: None,
        }
    }
}

impl<P> Sharing<P> {
    // A new receiver per start prevents late callbacks from an old capture
    // thread overwriting Off or the state of a later session.
    pub fn sync(
        &mut self,
        connected: bool,
        enabled: bool,
        start: impl FnOnce(UnboundedSender<AudioNotice>) -> P,
    ) -> Option<AudioState> {
        if !connected || !enabled {
            self.pipeline = None;
            self.retry_at = None;
            self.notices.close();
            let next = connected.then_some(AudioState::Off);
            if next != self.state {
                self.state = next;
                return next;
            }
        } else if self.pipeline.is_none() && self.retry_at.is_none() {
            let (tx, rx) = unbounded_channel();
            self.notices = rx;
            self.state = None;
            self.pipeline = Some(start(tx));
        }
        None
    }

    // None wakes the session loop to re-check the switch and connection before
    // restarting. Keep the deadline across cancellations by tokio::select!.
    pub async fn update(&mut self) -> Option<AudioState> {
        if self.pipeline.is_some()
            && let Some(notice) = self.notices.recv().await
        {
            self.state = match notice {
                AudioNotice::Available => Some(AudioState::On),
                AudioNotice::Unavailable => Some(AudioState::Unavailable),
                AudioNotice::SendFailed => {
                    self.pipeline = None;
                    self.notices.close();
                    self.retry_at = Some(Instant::now() + Duration::from_millis(250));
                    None
                }
            };
            if self.state.is_some() {
                return self.state;
            }
        }
        if let Some(deadline) = self.retry_at {
            sleep_until(deadline).await;
            self.retry_at = None;
            return None;
        }
        std::future::pending().await
    }
}

pub async fn notify(host: &Host, state: AudioState) {
    if let Err(e) = host.set_audio_state(state).await {
        eprintln!("Audio status failed: {e:#}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn switch_order_interrupt_and_recovery() {
        let mut audio = Sharing::default();
        let start = |tx: UnboundedSender<AudioNotice>| {
            tx.send(AudioNotice::Available).unwrap();
            tx
        };
        assert_eq!(audio.sync(true, false, start), Some(AudioState::Off));
        assert!(audio.pipeline.is_none());
        assert_eq!(audio.sync(true, true, start), None);
        assert_eq!(audio.update().await, Some(AudioState::On));
        let old = audio.pipeline.clone().unwrap();
        assert_eq!(audio.sync(true, false, start), Some(AudioState::Off));
        assert!(old.is_closed());
        audio.sync(true, true, start);
        assert_eq!(audio.update().await, Some(AudioState::On));
        audio.sync(false, true, start);
        assert!(audio.pipeline.is_none());
        audio.sync(true, true, start);
        assert_eq!(audio.update().await, Some(AudioState::On));
    }

    async fn failed_sharing() -> Sharing<UnboundedSender<AudioNotice>> {
        let mut audio = Sharing::default();
        audio.sync(true, true, |tx| tx);
        let old = audio.pipeline.clone().unwrap();
        old.send(AudioNotice::Available).unwrap();
        assert_eq!(audio.update().await, Some(AudioState::On));
        old.send(AudioNotice::SendFailed).unwrap();
        // Simulate another session event winning select during the retry delay.
        tokio::select! {
            biased;
            _ = audio.update() => panic!("unexpected status on send failure"),
            _ = std::future::ready(()) => {}
        }
        assert!(old.is_closed());
        assert_eq!(audio.state, None);
        audio
    }

    #[tokio::test]
    async fn send_failure_restarts_without_capture_warning() {
        tokio::time::timeout(Duration::from_secs(2), async {
            let mut audio = failed_sharing().await;
            audio.sync(true, true, |_| panic!("retry too early"));
            assert_eq!(audio.update().await, None);
            audio.sync(true, true, |tx| tx);
            assert_eq!(audio.state, None);
            audio
                .pipeline
                .as_ref()
                .unwrap()
                .send(AudioNotice::Available)
                .unwrap();
            assert_eq!(audio.update().await, Some(AudioState::On));
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn disabling_during_retry_prevents_restart() {
        let mut audio = failed_sharing().await;
        assert_eq!(
            audio.sync(true, false, |_| unreachable!()),
            Some(AudioState::Off)
        );
        assert!(audio.retry_at.is_none());
        assert!(audio.pipeline.is_none());
    }

    #[tokio::test]
    async fn capture_failure_leaves_video_running() {
        struct Video(UnboundedSender<()>);
        impl capture::FrameSource for Video {
            fn size(&self) -> (u32, u32) {
                (64, 64)
            }
            fn next_frame(&mut self) -> anyhow::Result<capture::Frame> {
                let _ = self.0.send(());
                Ok(capture::Frame {
                    pixels: capture::Pixels::I420(vec![128; 64 * 64 * 3 / 2]),
                    size: self.size(),
                    timestamp: std::time::Instant::now(),
                })
            }
        }
        let (events, mut errors) = unbounded_channel();
        let host = Host::new(vec![], events).await.unwrap();
        let mut audio = Sharing::default();
        let (frames, mut received) = unbounded_channel();
        let (media, mut updates) = unbounded_channel();
        let video = host.stream(
            move || {
                Ok((
                    Box::new(Video(frames)),
                    None,
                    Box::new(capture::SoftwareEncoder::new(None)?),
                ))
            },
            media,
        );
        assert!(matches!(
            updates.recv().await,
            Some(transport::StreamNotice::Encoder(_))
        ));
        audio.sync(true, true, |tx| tx);
        for (notice, state) in [
            (AudioNotice::Unavailable, AudioState::Unavailable),
            (AudioNotice::Available, AudioState::On),
        ] {
            audio.pipeline.as_ref().unwrap().send(notice).unwrap();
            let current = audio.update().await.unwrap();
            assert_eq!(current, state);
            notify(&host, current).await;
            assert!(errors.try_recv().is_err());
            while received.try_recv().is_ok() {}
            assert_eq!(
                tokio::time::timeout(std::time::Duration::from_secs(1), received.recv())
                    .await
                    .unwrap(),
                Some(())
            );
            assert!(updates.try_recv().is_err());
        }
        drop(video);
        host.close().await;
    }
}
