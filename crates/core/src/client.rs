use crate::{
    protocol::{Message, Payload},
    session::{self, Effect, Event, Peer, State, Timer},
};
use futures_util::{SinkExt, StreamExt};
use tokio::{
    sync::mpsc::{UnboundedReceiver, UnboundedSender},
    time::{Duration, Instant, sleep_until, timeout},
};
use tokio_tungstenite::{connect_async, tungstenite::Message as Wire};

#[derive(Debug, PartialEq, Eq)]
pub enum Notice {
    State(State),
    Connect(Peer),
    Deliver(Payload),
    StartCapture,
    Close,
}

pub async fn run(
    url: &str,
    start: Event,
    mut commands: UnboundedReceiver<Event>,
    notices: UnboundedSender<Notice>,
) {
    crate::install_tls_provider();
    let (mut state, mut effects) = session::step(State::Idle, start);
    if notices.send(Notice::State(state.clone())).is_err() {
        return;
    }
    let connection = tokio::select! {
        result=timeout(Duration::from_secs(10),connect_async(url)) => result,
        _=commands.recv() => {
            let _=notices.send(Notice::State(session::step(state,Event::Leave).0));
            return;
        }
    };
    let Ok(Ok((mut socket, _))) = connection else {
        let _ = notices.send(Notice::State(session::step(state, Event::Unreachable).0));
        return;
    };
    // Consent, handshake and interrupted ICE are mutually exclusive.
    let mut timer: Option<(Timer, Instant)> = None;
    loop {
        let mut failed = false;
        for effect in effects {
            let notice = match effect {
                Effect::Send(msg) => {
                    if !matches!(
                        timeout(
                            Duration::from_secs(2),
                            socket.send(Wire::text(msg.encode()))
                        )
                        .await,
                        Ok(Ok(()))
                    ) {
                        failed = true;
                    }
                    continue;
                }
                Effect::Arm(t) => {
                    timer = Some((t, Instant::now() + Duration::from_secs(t.seconds())));
                    continue;
                }
                Effect::Cancel(t) => {
                    if timer.is_some_and(|(k, _)| k == t) {
                        timer = None;
                    }
                    continue;
                }
                Effect::Connect(peer) => Notice::Connect(peer),
                Effect::Deliver(payload) => Notice::Deliver(payload),
                Effect::StartCapture => Notice::StartCapture,
                Effect::Close => Notice::Close,
                Effect::Reconnect
                | Effect::FlushQueued
                | Effect::RestartIce
                | Effect::InputSuspend
                | Effect::InputResume
                | Effect::ArmAfter(..) => continue,
            };
            if notices.send(notice).is_err() {
                return;
            }
        }
        if matches!(state, State::Ended { .. }) {
            break;
        }
        let event = if failed {
            Event::Unreachable
        } else {
            tokio::select! {
                biased;
                _=async { if let Some((_,at))=timer {sleep_until(at).await} }, if timer.is_some()=>{
                    Event::Elapsed(timer.take().unwrap().0)
                }
                command=commands.recv()=>command.unwrap_or(Event::Leave),
                packet=socket.next()=>match packet {
                    Some(Ok(Wire::Text(text)))=>Message::decode(&text).map(Event::Remote).unwrap_or(Event::Unreachable),
                    Some(Ok(Wire::Ping(_) | Wire::Pong(_)))=> { effects=vec![]; continue; }
                    _=>Event::Unreachable,
                },
            }
        };
        let old = state.clone();
        (state, effects) = session::step(state, event);
        if state != old && notices.send(Notice::State(state.clone())).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::EndReason;
    use tokio::{net::TcpListener, sync::mpsc::unbounded_channel};

    #[tokio::test]
    async fn register() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/ws", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let mut socket = tokio_tungstenite::accept_async(listener.accept().await.unwrap().0)
                .await
                .unwrap();
            let packet = socket.next().await.unwrap().unwrap();
            assert_eq!(
                Message::decode(packet.to_text().unwrap()).unwrap(),
                Message::Register {
                    device_name: "A".into()
                }
            );
            socket
                .send(Wire::text(
                    Message::Registered {
                        code: "012345".into(),
                        expires_at: 42,
                    }
                    .encode(),
                ))
                .await
                .unwrap();
        });
        let (_tx, rx) = unbounded_channel();
        let (out, mut notices) = unbounded_channel();
        run(&url, Event::Share("A".into()), rx, out).await;
        server.await.unwrap();
        assert_eq!(
            notices.recv().await,
            Some(Notice::State(State::Registering))
        );
        assert_eq!(
            notices.recv().await,
            Some(Notice::State(State::WaitingForGuest {
                code: "012345".into(),
                expires_at: 42
            }))
        );
    }

    #[tokio::test]
    async fn unreachable() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/ws", listener.local_addr().unwrap());
        drop(listener);
        let (_tx, rx) = unbounded_channel();
        let (out, mut notices) = unbounded_channel();
        run(&url, Event::Share("A".into()), rx, out).await;
        notices.recv().await;
        assert_eq!(
            notices.recv().await,
            Some(Notice::State(State::Ended {
                reason: EndReason::SignalingUnreachable
            }))
        );
    }
}

#[tokio::test]
async fn ice_deadline_without_candidates() {
    use tokio::{net::TcpListener, sync::mpsc::unbounded_channel};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/ws", listener.local_addr().unwrap());
    let (_tx, rx) = unbounded_channel();
    let (out, mut notices) = unbounded_channel();
    tokio::spawn(async move {
        run(&url, Event::Join("123456".into(), "B".into()), rx, out).await;
    });
    let mut ws = tokio_tungstenite::accept_async(listener.accept().await.unwrap().0)
        .await
        .unwrap();
    ws.next().await.unwrap().unwrap();
    for msg in [
        Message::Pending,
        Message::Accepted {
            session_id: uuid::Uuid::nil(),
            host_name: "A".into(),
            resume_token: None,
        },
    ] {
        ws.send(Wire::text(msg.encode())).await.unwrap();
    }
    while !matches!(notices.recv().await.unwrap(), Notice::Connect(_)) {}
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(19)).await;
    assert!(notices.try_recv().is_err());
    tokio::time::advance(Duration::from_secs(1)).await;
    assert_eq!(
        notices.recv().await,
        Some(Notice::State(State::Ended {
            reason: session::EndReason::IceFailed
        }))
    );
}
