use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use transport::{AudioNotice, AudioState, Host};

pub struct Sharing<P> {
    pipeline: Option<P>,
    notices: UnboundedReceiver<AudioNotice>,
    pub state: Option<AudioState>,
}

impl<P> Default for Sharing<P> {
    fn default() -> Self {
        Self {
            pipeline: None,
            notices: unbounded_channel().1,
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
            self.notices.close();
            let next = connected.then_some(AudioState::Off);
            if next != self.state {
                self.state = next;
                return next;
            }
        } else if self.pipeline.is_none() {
            let (tx, rx) = unbounded_channel();
            self.notices = rx;
            self.state = None;
            self.pipeline = Some(start(tx));
        }
        None
    }

    pub async fn update(&mut self) -> AudioState {
        if self.pipeline.is_some()
            && let Some(notice) = self.notices.recv().await
        {
            let state = match notice {
                AudioNotice::Available => AudioState::On,
                AudioNotice::Unavailable => AudioState::Unavailable,
            };
            self.state = Some(state);
            return state;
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
        assert_eq!(audio.update().await, AudioState::On);
        let old = audio.pipeline.clone().unwrap();
        assert_eq!(audio.sync(true, false, start), Some(AudioState::Off));
        assert!(old.is_closed());
        audio.sync(true, true, start);
        assert_eq!(audio.update().await, AudioState::On);
        audio.sync(false, true, start);
        assert!(audio.pipeline.is_none());
        audio.sync(true, true, start);
        assert_eq!(audio.update().await, AudioState::On);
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
            let current = audio.update().await;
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
