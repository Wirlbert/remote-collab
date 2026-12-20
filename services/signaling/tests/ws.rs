use collab_core::protocol::{ErrorCode, Message as M};
use futures_util::{SinkExt, StreamExt};
use std::{
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
    time::Duration,
};
use tokio::{
    net::{TcpListener, TcpStream},
    time::timeout,
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message as Wire,
};

type Client = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn server() -> (String, Arc<AtomicI64>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/ws", listener.local_addr().unwrap());
    let clock = Arc::new(AtomicI64::new(100));
    let now = clock.clone();
    tokio::spawn(signaling::serve_with_clock(listener, move || {
        now.load(Ordering::SeqCst)
    }));
    (url, clock)
}

async fn open(url: &str) -> Client {
    connect_async(url).await.unwrap().0
}
async fn send(c: &mut Client, m: M) {
    c.send(Wire::text(m.encode())).await.unwrap();
}
async fn recv(c: &mut Client) -> M {
    let wire = timeout(Duration::from_secs(3), c.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    M::decode(wire.to_text().unwrap()).unwrap()
}

async fn register(host: &mut Client) -> String {
    send(
        host,
        M::Register {
            device_name: "Host".into(),
        },
    )
    .await;
    let M::Registered { code, expires_at } = recv(host).await else {
        panic!()
    };
    assert_eq!(expires_at, 600_100);
    assert_eq!(code.len(), 6);
    assert!(code.bytes().all(|b| b.is_ascii_digit()));
    code
}

#[tokio::test]
async fn unique_and_expired() {
    let (url, clock) = server().await;
    let mut a = open(&url).await;
    let mut b = open(&url).await;
    let code = register(&mut a).await;
    assert_ne!(code, register(&mut b).await);
    clock.store(600_100, Ordering::SeqCst);
    assert!(matches!(
        recv(&mut a).await,
        M::Error {
            code: ErrorCode::CodeExpired,
            ..
        }
    ));
    let mut guest = open(&url).await;
    send(
        &mut guest,
        M::Join {
            code,
            device_name: "B".into(),
        },
    )
    .await;
    assert!(matches!(
        recv(&mut guest).await,
        M::Error {
            code: ErrorCode::InvalidCode,
            ..
        }
    ));
}

#[tokio::test]
async fn unsupported_version_closes() {
    let (url, _) = server().await;
    let mut client = open(&url).await;
    client.send(Wire::text(r#"{"v":99}"#)).await.unwrap();
    assert!(matches!(
        recv(&mut client).await,
        M::Error {
            code: ErrorCode::UnsupportedVersion,
            ..
        }
    ));
    assert!(matches!(client.next().await, Some(Ok(Wire::Close(_)))));
}
