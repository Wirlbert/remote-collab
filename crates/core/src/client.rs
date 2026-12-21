use crate::{
    protocol::{ErrorCode, Message, Payload},
    session::{self, Effect, Event, Peer, Signaling, State, Timer},
};
use futures_util::{SinkExt, StreamExt};
use std::collections::{HashMap, VecDeque};
use tokio::{
    net::TcpStream,
    sync::mpsc::{UnboundedReceiver, UnboundedSender},
    time::{Duration, Instant, sleep, sleep_until, timeout},
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message as Wire,
};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
const CONNECT: Duration = Duration::from_secs(10);
const SEND: Duration = Duration::from_secs(2);
const PING: Duration = Duration::from_secs(20);
const SILENCE: Duration = Duration::from_secs(45);
const RESUME: Duration = Duration::from_secs(60);
const BACKOFF: [u64; 3] = [1, 2, 4];
const MAX_BACKOFF: u64 = 8;
const CAPACITY: usize = 256;

#[derive(Debug, PartialEq, Eq)]
pub enum Notice {
    State(State),
    Connect(Peer),
    Deliver(Payload),
    StartCapture,
    RestartIce,
    InputSuspend,
    InputResume,
    Close,
}

async fn send(socket: &mut Socket, message: &Message) -> bool {
    matches!(
        timeout(SEND, socket.send(Wire::text(message.encode()))).await,
        Ok(Ok(()))
    )
}

// Keep this future in the session loop: leaving drops the connection attempt too.
async fn reconnect(url: &str, request: Message) -> Option<Socket> {
    let Message::Resume { session_id, .. } = request else {
        return None;
    };
    let attempts = async {
        for delay in BACKOFF.into_iter().chain(std::iter::repeat(MAX_BACKOFF)) {
            sleep(Duration::from_secs(delay)).await;
            let Ok(Ok((mut socket, _))) = timeout(CONNECT, connect_async(url)).await else {
                continue;
            };
            if !send(&mut socket, &request).await {
                continue;
            }
            let Ok(Some(Ok(Wire::Text(text)))) = timeout(CONNECT, socket.next()).await else {
                continue;
            };
            match Message::decode(&text) {
                Ok(Message::Resumed { session_id: id }) if id == session_id => return Some(socket),
                Ok(Message::Error {
                    code: ErrorCode::ResumeFailed,
                    ..
                }) => return None,
                _ => continue,
            }
        }
        None
    };
    timeout(RESUME, attempts).await.ok().flatten()
}

fn enqueue(queue: &mut VecDeque<Message>, message: Message) {
    if queue.len() == CAPACITY {
        queue.pop_front();
    }
    queue.push_back(message);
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
        result=timeout(CONNECT,connect_async(url)) => result,
        _=commands.recv() => {
            let _=notices.send(Notice::State(session::step(state,Event::Leave).0));
            return;
        }
    };
    let Ok(Ok((initial, _))) = connection else {
        let _ = notices.send(Notice::State(session::step(state, Event::Unreachable).0));
        return;
    };
    let mut socket = Some(initial);
    let mut retry = None;
    let mut queue = VecDeque::new();
    let mut timers = HashMap::<Timer, Instant>::new();
    let mut ping = Instant::now() + PING;
    let mut deadline = Instant::now() + SILENCE;
    loop {
        let mut failed = false;
        for effect in effects.drain(..) {
            let notice = match effect {
                Effect::Send(msg) => {
                    if let Some(ws) = socket.as_mut() {
                        failed = !send(ws, &msg).await;
                    }
                    if (failed || retry.is_some()) && matches!(msg, Message::Signal { .. }) {
                        enqueue(&mut queue, msg);
                    }
                    continue;
                }
                Effect::Arm(t) => {
                    timers.insert(t, Instant::now() + Duration::from_secs(t.seconds()));
                    continue;
                }
                Effect::ArmAfter(t, secs) => {
                    timers.insert(t, Instant::now() + Duration::from_secs(secs));
                    continue;
                }
                Effect::Cancel(t) => {
                    timers.remove(&t);
                    continue;
                }
                Effect::Reconnect => {
                    if let Some(peer) = state.peer()
                        && let Some(token) = &peer.resume_token
                    {
                        retry = Some(Box::pin(reconnect(
                            url,
                            Message::Resume {
                                session_id: peer.session_id,
                                resume_token: token.clone(),
                            },
                        )));
                    }
                    continue;
                }
                Effect::FlushQueued => {
                    if let Some(ws) = socket.as_mut() {
                        while let Some(msg) = queue.front() {
                            if !send(ws, msg).await {
                                failed = true;
                                break;
                            }
                            queue.pop_front();
                        }
                    }
                    continue;
                }
                Effect::Connect(peer) => Notice::Connect(peer),
                Effect::Deliver(payload) => Notice::Deliver(payload),
                Effect::StartCapture => Notice::StartCapture,
                Effect::RestartIce => Notice::RestartIce,
                Effect::InputSuspend => Notice::InputSuspend,
                Effect::InputResume => Notice::InputResume,
                Effect::Close => Notice::Close,
            };
            if notices.send(notice).is_err() {
                return;
            }
        }
        if matches!(state, State::Ended { .. }) {
            break;
        }
        let online = matches!(
            state,
            State::Connected {
                signaling: Signaling::Online,
                ..
            }
        );
        let next = timers
            .iter()
            .min_by_key(|(_, at)| **at)
            .map(|(&t, &at)| (t, at));
        let event = if failed {
            Event::Unreachable
        } else {
            tokio::select! {
                biased;
                _=async {sleep_until(next.unwrap().1).await}, if next.is_some()=>{
                    let timer=next.unwrap().0;
                    timers.remove(&timer);
                    Event::Elapsed(timer)
                }
                _=sleep_until(deadline), if online=>Event::Unreachable,
                _=sleep_until(ping), if online=>{
                    ping=Instant::now()+PING;
                    effects.push(Effect::Send(Message::Ping));
                    continue;
                }
                result=async {retry.as_mut().unwrap().await}, if retry.is_some()=>{
                    retry=None;
                    socket=result;
                    if socket.is_some(){Event::Resumed} else {queue.clear();Event::ResumeFailed}
                }
                command=commands.recv()=>command.unwrap_or(Event::Leave),
                packet=async {socket.as_mut().unwrap().next().await}, if socket.is_some()=>{
                    deadline=Instant::now()+SILENCE;
                    match packet {
                        Some(Ok(Wire::Text(text)))=>Message::decode(&text).map(Event::Remote).unwrap_or(Event::Unreachable),
                        Some(Ok(Wire::Ping(_) | Wire::Pong(_)))=>continue,
                        _=>Event::Unreachable,
                    }
                }
            }
        };
        if matches!(event, Event::Unreachable) {
            socket = None;
        }
        let old = state.clone();
        (state, effects) = session::step(state, event);
        if matches!(
            state,
            State::Connected {
                signaling: Signaling::Unavailable,
                ..
            }
        ) {
            socket = None;
        }
        if !online
            && matches!(
                state,
                State::Connected {
                    signaling: Signaling::Online,
                    ..
                }
            )
        {
            ping = Instant::now() + PING;
            deadline = Instant::now() + SILENCE;
        }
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

    type Server = WebSocketStream<TcpStream>;
    struct TestSession {
        listener: TcpListener,
        commands: UnboundedSender<Event>,
        notices: UnboundedReceiver<Notice>,
    }
    async fn receive(ws: &mut Server) -> Message {
        Message::decode(ws.next().await.unwrap().unwrap().to_text().unwrap()).unwrap()
    }
    async fn reply(ws: &mut Server, msg: Message) {
        ws.send(Wire::text(msg.encode())).await.unwrap();
    }
    async fn advance(secs: u64) {
        // Tokio rounds deadlines up to the next millisecond.
        tokio::time::advance(Duration::from_secs(secs) + Duration::from_millis(1)).await;
        tokio::task::yield_now().await;
    }
    impl TestSession {
        async fn start() -> (Self, Server) {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("ws://{}/ws", listener.local_addr().unwrap());
            let (commands, rx) = unbounded_channel();
            let (out, notices) = unbounded_channel();
            tokio::spawn(async move {
                run(&url, Event::Join("123456".into(), "B".into()), rx, out).await;
            });
            let mut client = Self {
                listener,
                commands,
                notices,
            };
            let mut ws = client.accept().await;
            assert!(matches!(receive(&mut ws).await, Message::Join { .. }));
            reply(&mut ws, Message::Pending).await;
            reply(
                &mut ws,
                Message::Accepted {
                    session_id: uuid::Uuid::nil(),
                    host_name: "A".into(),
                    resume_token: Some("secret".into()),
                },
            )
            .await;
            while !matches!(client.notices.recv().await.unwrap(), Notice::Connect(_)) {}
            tokio::time::pause();
            // Keep real TCP I/O from causing the paused clock to auto-advance.
            tokio::spawn(async {
                let start = std::time::Instant::now();
                while start.elapsed() < Duration::from_secs(5) {
                    tokio::task::yield_now().await;
                }
                tokio::time::resume();
            });
            client.commands.send(Event::IceConnected).unwrap();
            client.expect(Signaling::Online).await;
            (client, ws)
        }
        async fn expect(&mut self, expected: Signaling) {
            assert!(
                matches!(self.notices.recv().await,Some(Notice::State(State::Connected{signaling,..})) if signaling==expected)
            );
        }
        async fn accept(&self) -> Server {
            let tcp = self.listener.accept().await.unwrap().0;
            tcp.set_nodelay(true).unwrap();
            tokio_tungstenite::accept_async(tcp).await.unwrap()
        }
        async fn retry(&self, delay: u64) -> Server {
            advance(delay - 1).await;
            assert!(futures_util::FutureExt::now_or_never(self.listener.accept()).is_none());
            advance(1).await;
            let mut ws = self.accept().await;
            assert_eq!(
                receive(&mut ws).await,
                Message::Resume {
                    session_id: uuid::Uuid::nil(),
                    resume_token: "secret".into()
                }
            );
            ws
        }
    }

    #[tokio::test]
    async fn ping_every_twenty_and_silent_socket_reconnects_at_45() {
        let (mut client, mut ws) = TestSession::start().await;
        for _ in 0..2 {
            advance(20).await;
            assert_eq!(receive(&mut ws).await, Message::Ping);
        }
        advance(4).await;
        assert!(client.notices.try_recv().is_err());
        advance(1).await;
        client.expect(Signaling::Reconnecting).await;
        client.retry(1).await;
    }

    #[tokio::test]
    async fn backoff_and_flush_in_order() {
        let (mut client, ws) = TestSession::start().await;
        drop(ws);
        client.expect(Signaling::Reconnecting).await;
        let session_id = uuid::Uuid::nil();
        for delay in [1, 2] {
            client
                .commands
                .send(Event::Local(Payload::Answer {
                    sdp: delay.to_string(),
                }))
                .unwrap();
            let mut ws = client.retry(delay).await;
            reply(
                &mut ws,
                Message::Error {
                    code: ErrorCode::BadRequest,
                    message: String::new(),
                },
            )
            .await;
            // Wait for the client to process the failure and drop this socket.
            let _ = ws.next().await;
        }
        let mut ws = client.retry(4).await;
        reply(&mut ws, Message::Resumed { session_id }).await;
        client.expect(Signaling::Online).await;
        for sdp in ["1", "2"] {
            assert_eq!(
                receive(&mut ws).await,
                Message::Signal {
                    session_id,
                    payload: Payload::Answer { sdp: sdp.into() }
                }
            );
        }
    }
    #[tokio::test]
    async fn bad_request_does_not_shorten_or_restart_recovery() {
        let (mut client, mut ws) = TestSession::start().await;
        client.commands.send(Event::IceDisconnected).unwrap();
        client.expect(Signaling::Online).await;
        assert_eq!(client.notices.recv().await, Some(Notice::InputSuspend));
        advance(3).await;
        reply(
            &mut ws,
            Message::Error {
                code: ErrorCode::BadRequest,
                message: String::new(),
            },
        )
        .await;
        client.expect(Signaling::Unavailable).await;
        advance(26).await;
        assert!(client.notices.try_recv().is_err());
        advance(1).await;
        assert_eq!(
            client.notices.recv().await,
            Some(Notice::State(State::Ended {
                reason: EndReason::NetworkLost
            }))
        );
    }
    #[tokio::test]
    async fn rejected_resume_preserves_peer() {
        let (mut client, ws) = TestSession::start().await;
        drop(ws);
        client.expect(Signaling::Reconnecting).await;
        let mut ws = client.retry(1).await;
        reply(
            &mut ws,
            Message::Error {
                code: ErrorCode::ResumeFailed,
                message: String::new(),
            },
        )
        .await;
        client.expect(Signaling::Unavailable).await;
    }
    #[tokio::test]
    async fn resume_budget_and_recovery_run_independently() {
        let (mut client, ws) = TestSession::start().await;
        drop(ws);
        client.expect(Signaling::Reconnecting).await;
        advance(60).await;
        client.expect(Signaling::Unavailable).await;
        client.commands.send(Event::IceDisconnected).unwrap();
        client.expect(Signaling::Unavailable).await;
        assert_eq!(client.notices.recv().await, Some(Notice::InputSuspend));
        advance(30).await;
        assert_eq!(
            client.notices.recv().await,
            Some(Notice::State(State::Ended {
                reason: EndReason::NetworkLost
            }))
        );
    }
    #[tokio::test]
    async fn recovery_deadline_interrupts_pending_reconnect() {
        let (mut client, ws) = TestSession::start().await;
        drop(ws);
        client.expect(Signaling::Reconnecting).await;
        client.commands.send(Event::IceFailed).unwrap();
        client.expect(Signaling::Reconnecting).await;
        assert_eq!(client.notices.recv().await, Some(Notice::InputSuspend));
        advance(30).await;
        assert_eq!(
            client.notices.recv().await,
            Some(Notice::State(State::Ended {
                reason: EndReason::NetworkLost
            }))
        );
    }

    #[test]
    fn queue_evicts_oldest() {
        let mut q = VecDeque::new();
        for i in 0..=CAPACITY {
            enqueue(
                &mut q,
                Message::Signal {
                    session_id: uuid::Uuid::nil(),
                    payload: Payload::Offer { sdp: i.to_string() },
                },
            );
        }
        assert_eq!(q.len(), 256);
        assert!(
            matches!(q.front(),Some(Message::Signal{payload:Payload::Offer{sdp},..}) if sdp=="1")
        );
    }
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
        assert_eq!(
            notices.recv().await,
            Some(Notice::State(State::Ended {
                reason: EndReason::SignalingUnreachable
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
