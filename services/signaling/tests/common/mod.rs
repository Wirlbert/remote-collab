use collab_core::protocol::Message as M;
use futures_util::{SinkExt, StreamExt};
use std::time::Duration;
use tokio::{net::TcpStream, time::timeout};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message as Wire,
};
use uuid::Uuid;

pub type Client = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub async fn open(url: &str) -> Client {
    timeout(Duration::from_secs(10), connect_async(url))
        .await
        .unwrap()
        .unwrap()
        .0
}
pub async fn send(c: &mut Client, m: M) {
    c.send(Wire::text(m.encode())).await.unwrap();
}
pub async fn recv(c: &mut Client) -> M {
    let wire = timeout(Duration::from_secs(3), c.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    M::decode(wire.to_text().unwrap()).unwrap()
}

pub async fn register(host: &mut Client) -> (String, i64) {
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
    assert_eq!(code.len(), 6);
    assert!(code.bytes().all(|b| b.is_ascii_digit()));
    (code, expires_at)
}

pub async fn request(host: &mut Client, guest: &mut Client, code: &str) -> Uuid {
    send(
        guest,
        M::Join {
            code: code.into(),
            device_name: "B".into(),
        },
    )
    .await;
    assert_eq!(recv(guest).await, M::Pending);
    let M::Request {
        request_id,
        guest_name,
    } = recv(host).await
    else {
        panic!()
    };
    assert_eq!(guest_name, "B");
    request_id
}
