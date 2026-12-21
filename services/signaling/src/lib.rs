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

#[derive(Default)]
struct Lobby {
    attempts: HashMap<IpAddr, VecDeque<i64>>,
    requests: HashMap<Id, Request>,
    sessions: HashMap<Id, (Id, Id)>,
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
            Message::Signal {
                session_id,
                payload,
            } => {
                if let Some(&(sid, peer)) = self.sessions.get(&id)
                    && sid == session_id
                {
                    self.send(
                        peer,
                        Message::Signal {
                            session_id,
                            payload,
                        },
                    );
                } else {
                    self.error(id, ErrorCode::BadRequest);
                }
            }
            Message::Leave { session_id }
                if self
                    .sessions
                    .get(&id)
                    .is_some_and(|(sid, _)| *sid == session_id) =>
            {
                self.leave(id, Departure::Left)
            }
            _ => self.error(id, ErrorCode::BadRequest),
        }
    }

    fn busy(&self, id: Id) -> bool {
        self.sessions.contains_key(&id)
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
        self.sessions.insert(host, (session_id, guest));
        self.sessions.insert(guest, (session_id, host));
        self.send(
            guest,
            Message::Accepted {
                session_id,
                host_name: reg.name,
                resume_token: None,
            },
        );
        self.send(
            host,
            Message::Started {
                session_id,
                resume_token: None,
            },
        );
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

    fn leave(&mut self, id: Id, reason: Departure) {
        if let Some((session_id, peer)) = self.sessions.remove(&id) {
            self.sessions.remove(&peer);
            self.send(peer, Message::PeerLeft { session_id, reason });
        }
    }

    fn disconnect(&mut self, id: Id) {
        self.leave(id, Departure::Disconnected);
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
    lobby.lock().unwrap().disconnect(id);
}

pub async fn serve(listener: TcpListener) -> std::io::Result<()> {
    serve_with_clock(listener, || {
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
    let lobby = Shared::default();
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
