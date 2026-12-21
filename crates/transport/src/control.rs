use super::*;
use input::protocol::{Notice, Reason};
use tokio::time::{Duration, sleep};
use webrtc::{
    data_channel::data_channel_state::RTCDataChannelState,
    ice_transport::ice_connection_state::RTCIceConnectionState as Ice,
};

pub fn install(
    pc: &RTCPeerConnection,
    channel: &Arc<RTCDataChannel>,
    events: UnboundedSender<Event>,
    enabled: Arc<tokio::sync::Mutex<bool>>,
) {
    let ice = events.clone();
    pc.on_ice_connection_state_change(Box::new(move |state| {
        let event = match state {
            Ice::Connected | Ice::Completed => Some(Event::IceConnected),
            Ice::Disconnected => Some(Event::IceDisconnected),
            Ice::Failed => Some(Event::IceFailed),
            _ => None,
        };
        if let Some(e) = event {
            let _ = ice.send(e);
        }
        Box::pin(async {})
    }));
    let weak = Arc::downgrade(channel);
    channel.on_open(Box::new(move || {
        Box::pin(async move {
            if let Some(dc) = weak.upgrade() {
                let value = enabled.lock().await;
                let _ = send(&dc, Notice::Control { enabled: *value }).await;
            }
            tokio::spawn(async move {
                loop {
                    sleep(Duration::from_secs(2)).await;
                    let Some(dc) = weak.upgrade() else {
                        break;
                    };
                    if dc.send_text(r#"{"t":"ping"}"#).await.is_err() {
                        break;
                    }
                }
            });
        })
    }));
    let messages = events.clone();
    channel.on_message(Box::new(move |msg| {
        if msg.is_string && msg.data.as_ref() == br#"{"t":"bye"}"# {
            let _ = messages.send(Event::Bye);
        }
        Box::pin(async {})
    }));
    channel.on_close(Box::new(move || {
        let _ = events.send(Event::Bye);
        Box::pin(async {})
    }));
}

async fn send(dc: &RTCDataChannel, message: Notice) -> Result<()> {
    dc.send_text(serde_json::to_string(&message)?).await?;
    Ok(())
}
impl Host {
    pub fn forward_input(&self, tx: std::sync::mpsc::Sender<String>) {
        self.on_input(move |text| {
            let _ = tx.send(text);
        });
    }
    pub fn on_input(&self, receive: impl Fn(String) + Send + Sync + 'static) {
        self.input.on_message(Box::new(move |msg| {
            if msg.is_string
                && let Ok(text) = std::str::from_utf8(&msg.data)
            {
                receive(text.to_owned());
            }
            Box::pin(async {})
        }));
    }
    pub async fn set_control(&self, enabled: bool) -> Result<()> {
        // Serialize changes with the initial notice if ICE connects before SCTP opens.
        let mut value = self.enabled.lock().await;
        *value = enabled;
        if self.control.ready_state() == RTCDataChannelState::Open {
            send(&self.control, Notice::Control { enabled }).await?;
        }
        Ok(())
    }
    pub async fn resync(&self, epoch: u32) -> Result<()> {
        send(&self.control, Notice::Resync { epoch }).await
    }
    pub async fn menu_open(&self, menu: input::injector::MenuOpen) -> Result<()> {
        send(&self.control, Notice::MenuOpen(menu)).await
    }
    pub async fn input_feedback(&self, notice: Notice) -> Result<()> {
        send(&self.control, notice).await
    }
    pub async fn input_blocked(&self, reason: Reason) -> Result<()> {
        send(&self.control, Notice::Blocked { reason }).await
    }

    pub async fn close(&self) {
        if self.control.ready_state() == RTCDataChannelState::Open {
            let _ = self.control.send_text(r#"{"t":"bye"}"#).await;
        }
        let _ = self.pc.close().await;
    }
}
