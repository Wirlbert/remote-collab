use axum::{
    Router,
    extract::{
        State, WebSocketUpgrade,
        ws::{Message as Wire, WebSocket},
    },
    response::Response,
    routing::get,
};
use collab_core::protocol::{ErrorCode, Message};
use rand::Rng;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{net::TcpListener, sync::mpsc, time};
use uuid::Uuid;

type Id = Uuid;
type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;
type Shared = Arc<Mutex<Lobby>>;
const CODE_LIFETIME: i64 = 600_000;

struct Registration {
    host: Id,
    expires_at: i64,
}

#[derive(Default)]
struct Lobby {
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

    fn expire(&mut self, now: i64) {
        let expired: Vec<_> = self
            .codes
            .extract_if(|_, r| r.expires_at <= now)
            .map(|(_, r)| r.host)
            .collect();
        for host in expired {
            self.error(host, ErrorCode::CodeExpired);
        }
    }

    fn register(&mut self, id: Id, now: i64) {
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
                host: id,
                expires_at,
            },
        );
        self.send(id, Message::Registered { code, expires_at });
    }

    fn receive(&mut self, id: Id, msg: Message, now: i64) {
        self.expire(now);
        match msg {
            Message::Register { .. } => self.register(id, now),
            Message::Join { code, .. } if !self.codes.contains_key(&code) => {
                self.error(id, ErrorCode::InvalidCode)
            }
            _ => self.error(id, ErrorCode::BadRequest),
        }
    }

    fn disconnect(&mut self, id: Id) {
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

async fn upgrade(ws: WebSocketUpgrade, State((lobby, clock)): State<(Shared, Clock)>) -> Response {
    ws.max_message_size(256 * 1024)
        .on_upgrade(move |socket| connection(socket, lobby, clock))
}

async fn connection(mut socket: WebSocket, lobby: Shared, clock: Clock) {
    let id = Uuid::new_v4();
    let (tx, mut rx) = mpsc::channel(128);
    lobby.lock().unwrap().peers.insert(id, tx);
    loop {
        tokio::select! {
            packet=socket.recv()=>match packet {
                Some(Ok(Wire::Text(s)))=>match Message::decode(&s) {
                    Ok(msg)=>lobby.lock().unwrap().receive(id,msg,clock()),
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
    let server = std::future::IntoFuture::into_future(axum::serve(listener, app));
    tokio::pin!(server);
    loop {
        tokio::select! {
            result=&mut server=>return result,
            _=tick.tick()=>lobby.lock().unwrap().expire(clock()),
        }
    }
}
