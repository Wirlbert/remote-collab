use axum::{
    Router,
    extract::{
        ConnectInfo, State, WebSocketUpgrade,
        ws::{Message as Wire, WebSocket},
    },
    response::Response,
    routing::get,
};
use collab_core::protocol::{Departure, ErrorCode, Message, Rejection};
use rand::Rng;
use std::{
    collections::{HashMap, VecDeque},
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use subtle::ConstantTimeEq;
use tokio::{net::TcpListener, sync::mpsc, time};
use uuid::Uuid;

type Id = Uuid;
type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;
type Shared = Arc<Mutex<Lobby>>;
const CODE_LIFETIME: i64 = 600_000;

struct Request {
    host: Id,
    guest: Id,
    code: String,
    sent: i64,
}

struct Registration {
    failures: u8,
    name: String,
    host: Id,
    expires_at: i64,
}

pub const DEFAULT_GRACE_SECS: u64 = 60;

struct Member {
    id: Id,
    token: String,
    offline_until: Option<i64>,
}

impl Member {
    fn new(id: Id) -> Self {
        Self {
            id,
            token: format!("{:032x}", rand::random::<u128>()),
            offline_until: None,
        }
    }
}

#[derive(Default)]
struct Lobby {
    attempts: HashMap<IpAddr, VecDeque<i64>>,
    requests: HashMap<Id, Request>,
    sessions: HashMap<Id, [Member; 2]>,
    grace_ms: i64,
    peers: HashMap<Id, mpsc::Sender<Message>>,
    codes: HashMap<String, Registration>,
}

impl Lobby {
    fn send(&self, id: Id, msg: Message) {
        if let Some(tx) = self.peers.get(&id) {
            let _ = tx.try_send(msg);
        }
    }

    fn error(&self, id: Id, code: ErrorCode) {
        self.send(id, error(code));
    }

    fn failed_attempt(&mut self, code: &str) {
        if let Some(reg) = self.codes.get_mut(code) {
            reg.failures += 1;
            if reg.failures >= 5 {
                let host = reg.host;
                self.codes.remove(code);
                self.error(host, ErrorCode::CodeLocked);
                self.cancel_requests(host);
            }
        }
    }

    fn expire(&mut self, now: i64) {
        let expired: Vec<_> = self
            .sessions
            .extract_if(|_, pair| {
                pair.iter()
                    .any(|m| m.offline_until.is_some_and(|until| until <= now))
            })
            .collect();
        for (session_id, pair) in expired {
            for member in pair {
                if member.offline_until.is_none() {
                    self.send(
                        member.id,
                        Message::PeerLeft {
                            session_id,
                            reason: Departure::Disconnected,
                        },
                    );
                }
            }
        }
        self.attempts.retain(|_, times| {
            while times.front().is_some_and(|t| now - t >= 60_000) {
                times.pop_front();
            }
            !times.is_empty()
        });
        let expired: Vec<_> = self
            .codes
            .extract_if(|_, r| r.expires_at <= now)
            .map(|(_, r)| r.host)
            .collect();
        for host in expired {
            self.error(host, ErrorCode::CodeExpired);
            self.cancel_requests(host);
        }
        let timeouts: Vec<_> = self
            .requests
            .extract_if(|_, r| now - r.sent >= 35_000)
            .map(|(_, r)| r)
            .collect();
        for r in timeouts {
            self.failed_attempt(&r.code);
            self.send(
                r.guest,
                Message::Rejected {
                    reason: Rejection::Timeout,
                },
            );
        }
    }

    fn register(&mut self, id: Id, name: String, now: i64) {
        if self.codes.values().any(|r| r.host == id) || self.codes.len() >= 1_000_000 {
            return self.error(id, ErrorCode::BadRequest);
        }
        let mut rng = rand::rng();
        let code = loop {
            let code = format!("{:06}", rng.random_range(0..1_000_000));
            if !self.codes.contains_key(&code) {
                break code;
            }
        };
        let expires_at = now + CODE_LIFETIME;
        self.codes.insert(
            code.clone(),
            Registration {
                failures: 0,
                host: id,
                name,
                expires_at,
            },
        );
        self.send(id, Message::Registered { code, expires_at });
    }

    fn receive(&mut self, id: Id, msg: Message, now: i64, ip: IpAddr) {
        self.expire(now);
        match msg {
            Message::Register { device_name } if !self.busy(id) => {
                self.register(id, device_name, now)
            }
            Message::Join { code, device_name } if !self.busy(id) => {
                self.join(id, code, device_name, now, ip)
            }
            Message::Decision { request_id, accept } => self.decide(id, request_id, accept, now),
            Message::Resume {
                session_id,
                resume_token,
            } => self.resume(id, session_id, &resume_token, now),
            Message::Signal {
                session_id,
                payload,
            } => {
                if let Some(other) = self.other(id, session_id) {
                    if other.offline_until.is_none() {
                        self.send(
                            other.id,
                            Message::Signal {
                                session_id,
                                payload,
                            },
                        );
                    }
                } else {
                    self.error(id, ErrorCode::BadRequest);
                }
            }
            Message::Leave { session_id } => {
                if let Some(other) = self.other(id, session_id) {
                    self.send(
                        other.id,
                        Message::PeerLeft {
                            session_id,
                            reason: Departure::Left,
                        },
                    );
                    self.sessions.remove(&session_id);
                } else {
                    self.error(id, ErrorCode::BadRequest);
                }
            }
            _ => self.error(id, ErrorCode::BadRequest),
        }
    }

    fn busy(&self, id: Id) -> bool {
        self.sessions.values().flatten().any(|m| m.id == id)
            || self.codes.values().any(|r| r.host == id)
            || self.requests.values().any(|r| r.guest == id)
    }

    fn join(&mut self, guest: Id, code: String, guest_name: String, now: i64, ip: IpAddr) {
        let Some(reg) = self.codes.get(&code) else {
            let times = self.attempts.entry(ip).or_default();
            if times.len() >= 10 {
                return self.send(
                    guest,
                    Message::Error {
                        code: ErrorCode::InvalidCode,
                        message: "rate_limited".into(),
                    },
                );
            }
            times.push_back(now);
            return self.error(guest, ErrorCode::InvalidCode);
        };
        let host = reg.host;
        if self.requests.values().any(|r| r.host == host) {
            self.failed_attempt(&code);
            return self.error(guest, ErrorCode::InvalidCode);
        }
        let request_id = Id::new_v4();
        self.requests.insert(
            request_id,
            Request {
                host,
                guest,
                code,
                sent: now,
            },
        );
        self.send(guest, Message::Pending);
        self.send(
            host,
            Message::Request {
                request_id,
                guest_name,
            },
        );
    }

    fn decide(&mut self, host: Id, request_id: Id, accept: bool, now: i64) {
        let Some(request) = self.requests.get(&request_id) else {
            // A decision can cross a cancellation on the wire.
            if self.codes.values().any(|r| r.host == host) {
                return;
            }
            return self.error(host, ErrorCode::BadRequest);
        };
        if request.host != host {
            return self.error(host, ErrorCode::BadRequest);
        }
        let Request {
            guest, code, sent, ..
        } = self.requests.remove(&request_id).unwrap();
        if !self.peers.contains_key(&guest) {
            return self.send(host, Message::Cancelled { request_id });
        }
        if !accept {
            self.failed_attempt(&code);
            let reason = if now - sent >= 30_000 {
                Rejection::Timeout
            } else {
                Rejection::Rejected
            };
            return self.send(guest, Message::Rejected { reason });
        }
        let Some(reg) = self.codes.remove(&code) else {
            return self.error(host, ErrorCode::CodeExpired);
        };
        let session_id = Id::new_v4();
        let pair = [Member::new(host), Member::new(guest)];
        self.send(
            guest,
            Message::Accepted {
                session_id,
                host_name: reg.name,
                resume_token: Some(pair[1].token.clone()),
            },
        );
        self.send(
            host,
            Message::Started {
                session_id,
                resume_token: Some(pair[0].token.clone()),
            },
        );
        self.sessions.insert(session_id, pair);
    }

    fn cancel_requests(&mut self, host: Id) {
        let pending: Vec<_> = self
            .requests
            .extract_if(|_, r| r.host == host)
            .map(|(_, r)| r.guest)
            .collect();
        for guest in pending {
            self.error(guest, ErrorCode::InvalidCode);
        }
    }

    fn other(&self, id: Id, session_id: Id) -> Option<&Member> {
        let [host, guest] = self.sessions.get(&session_id)?;
        if id == host.id {
            Some(guest)
        } else if id == guest.id {
            Some(host)
        } else {
            None
        }
    }

    fn resume(&mut self, id: Id, session_id: Id, token: &str, now: i64) {
        if !self.busy(id)
            && let Some(pair) = self.sessions.get_mut(&session_id)
        {
            let matches = pair
                .each_ref()
                .map(|m| bool::from(m.token.as_bytes().ct_eq(token.as_bytes())));
            for (member, valid) in pair.iter_mut().zip(matches) {
                if valid && member.offline_until.is_some_and(|until| until > now) {
                    member.id = id;
                    member.offline_until = None;
                    return self.send(id, Message::Resumed { session_id });
                }
            }
        }
        self.error(id, ErrorCode::ResumeFailed);
    }

    fn disconnect(&mut self, id: Id, now: i64) {
        if let Some(member) = self.sessions.values_mut().flatten().find(|m| m.id == id) {
            member.offline_until = Some(now.saturating_add(self.grace_ms));
        }
        self.cancel_requests(id);
        let cancelled: Vec<_> = self.requests.extract_if(|_, r| r.guest == id).collect();
        for (request_id, request) in cancelled {
            self.send(request.host, Message::Cancelled { request_id });
        }
        self.peers.remove(&id);
        self.codes.retain(|_, r| r.host != id);
    }
}

fn error(code: ErrorCode) -> Message {
    Message::Error {
        code,
        message: format!("{code:?}"),
    }
}

async fn upgrade(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    ws: WebSocketUpgrade,
    State((lobby, clock)): State<(Shared, Clock)>,
) -> Response {
    ws.max_message_size(256 * 1024)
        .on_upgrade(move |socket| connection(socket, lobby, clock, addr.ip().to_canonical()))
}

async fn connection(mut socket: WebSocket, lobby: Shared, clock: Clock, ip: IpAddr) {
    let id = Uuid::new_v4();
    let (tx, mut rx) = mpsc::channel(128);
    lobby.lock().unwrap().peers.insert(id, tx);
    loop {
        tokio::select! {
            packet=socket.recv()=>match packet {
                Some(Ok(Wire::Text(s)))=>match Message::decode(&s) {
                    Ok(Message::Ping)=>{
                        if socket.send(Wire::Text(Message::Pong.encode().into())).await.is_err(){break;}
                    }
                    Ok(msg)=>lobby.lock().unwrap().receive(id,msg,clock(),ip),
                    Err(code)=>{
                        let _=socket.send(Wire::Text(error(code).encode().into())).await;
                        if code==ErrorCode::UnsupportedVersion {
                            let _=socket.send(Wire::Close(None)).await;
                            break;
                        }
                    }
                },
                Some(Ok(Wire::Ping(_) | Wire::Pong(_)))=>continue,
                _=>break,
            },
            msg=rx.recv()=>{
                let Some(msg)=msg else { break; };
                if socket.send(Wire::Text(msg.encode().into())).await.is_err(){break;}
            }
        }
    }
    lobby.lock().unwrap().disconnect(id, clock());
}

pub async fn serve(listener: TcpListener) -> std::io::Result<()> {
    serve_with_grace(listener, DEFAULT_GRACE_SECS).await
}

pub async fn serve_with_grace(listener: TcpListener, secs: u64) -> std::io::Result<()> {
    serve_configured(listener, secs, || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64
    })
    .await
}

pub async fn serve_with_clock(
    listener: TcpListener,
    now: impl Fn() -> i64 + Send + Sync + 'static,
) -> std::io::Result<()> {
    serve_configured(listener, DEFAULT_GRACE_SECS, now).await
}

async fn serve_configured(
    listener: TcpListener,
    secs: u64,
    now: impl Fn() -> i64 + Send + Sync + 'static,
) -> std::io::Result<()> {
    let grace_ms = i64::try_from(Duration::from_secs(secs).as_millis())
        .map_err(|_| std::io::Error::other("resume grace too large"))?;
    let lobby = Arc::new(Mutex::new(Lobby {
        grace_ms,
        ..Default::default()
    }));
    let clock: Clock = Arc::new(now);
    let app = Router::new()
        .route("/ws", get(upgrade))
        .with_state((lobby.clone(), clock.clone()));
    let mut tick = time::interval(Duration::from_millis(100));
    let server = std::future::IntoFuture::into_future(axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    ));
    tokio::pin!(server);
    loop {
        tokio::select! {
            result=&mut server=>return result,
            _=tick.tick()=>lobby.lock().unwrap().expire(clock()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use collab_core::protocol::Payload;

    fn peer(lobby: &mut Lobby) -> (Id, mpsc::Receiver<Message>) {
        let id = Id::new_v4();
        let (tx, rx) = mpsc::channel(16);
        lobby.peers.insert(id, tx);
        (id, rx)
    }
    #[test]
    fn wrong_token_preserves_offline_role_and_relay_resumes() {
        let mut lobby = Lobby {
            grace_ms: 1000,
            ..Default::default()
        };
        let (host, mut host_rx) = peer(&mut lobby);
        let (guest, _) = peer(&mut lobby);
        let (new, mut rx) = peer(&mut lobby);
        let session_id = Id::new_v4();
        let pair = [Member::new(host), Member::new(guest)];
        let token = pair[1].token.clone();
        assert_ne!(pair[0].token, token);
        assert_eq!(token.len(), 32);
        lobby.sessions.insert(session_id, pair);
        lobby.resume(new, session_id, &token, 0);
        assert_eq!(rx.try_recv().unwrap(), error(ErrorCode::ResumeFailed));
        lobby.disconnect(guest, 1);
        lobby.resume(new, session_id, &"z".repeat(32), 2);
        assert_eq!(rx.try_recv().unwrap(), error(ErrorCode::ResumeFailed));
        assert_eq!(lobby.sessions[&session_id][1].offline_until, Some(1001));
        let signal = Message::Signal {
            session_id,
            payload: Payload::Offer { sdp: "s".into() },
        };
        let ip = IpAddr::from([127, 0, 0, 1]);
        lobby.receive(host, signal.clone(), 3, ip);
        assert!(host_rx.try_recv().is_err());
        lobby.resume(new, session_id, &token, 4);
        assert_eq!(rx.try_recv().unwrap(), Message::Resumed { session_id });
        lobby.receive(host, signal.clone(), 1002, ip);
        assert_eq!(rx.try_recv().unwrap(), signal);
        assert!(rx.try_recv().is_err());
    }
    #[test]
    fn expiry_notifies_once_and_removes_session() {
        let mut lobby = Lobby {
            grace_ms: 60000,
            ..Default::default()
        };
        let (host, _) = peer(&mut lobby);
        let (guest, mut rx) = peer(&mut lobby);
        let session_id = Id::new_v4();
        lobby
            .sessions
            .insert(session_id, [Member::new(host), Member::new(guest)]);
        lobby.disconnect(host, 10);
        lobby.expire(60009);
        assert!(rx.try_recv().is_err());
        lobby.expire(60010);
        assert_eq!(
            rx.try_recv().unwrap(),
            Message::PeerLeft {
                session_id,
                reason: Departure::Disconnected
            }
        );
        assert!(lobby.sessions.is_empty());
    }
}
