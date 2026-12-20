use super::*;
use tokio::time::{Duration, sleep};
use webrtc::{
    data_channel::data_channel_state::RTCDataChannelState,
    ice_transport::ice_connection_state::RTCIceConnectionState as Ice,
};

pub fn install(
    pc: &RTCPeerConnection,
    channel: &Arc<RTCDataChannel>,
    events: UnboundedSender<Event>,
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

impl Host {
    pub async fn close(&self) {
        if self.control.ready_state() == RTCDataChannelState::Open {
            let _ = self.control.send_text(r#"{"t":"bye"}"#).await;
        }
        let _ = self.pc.close().await;
    }
}
