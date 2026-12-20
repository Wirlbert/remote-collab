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

use collab_core::protocol::{Departure, Payload, Rejection};
use uuid::Uuid;

async fn request(host: &mut Client, guest: &mut Client, code: &str) -> Uuid {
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

#[tokio::test]
async fn pair_relay_leave_and_disconnect() {
    for reason in [Departure::Left, Departure::Disconnected] {
        let (url, _) = server().await;
        let mut host = open(&url).await;
        let mut guest = open(&url).await;
        let mut other = open(&url).await;
        let code = register(&mut host).await;
        let request_id = request(&mut host, &mut guest, &code).await;
        send(
            &mut host,
            M::Decision {
                request_id,
                accept: true,
            },
        )
        .await;
        let M::Started { session_id } = recv(&mut host).await else {
            panic!()
        };
        assert_eq!(
            recv(&mut guest).await,
            M::Accepted {
                session_id,
                host_name: "Host".into()
            }
        );
        send(
            &mut other,
            M::Join {
                code,
                device_name: "C".into(),
            },
        )
        .await;
        assert!(matches!(
            recv(&mut other).await,
            M::Error {
                code: ErrorCode::InvalidCode,
                ..
            }
        ));
        let signal = M::Signal {
            session_id,
            payload: Payload::Offer {
                sdp: "opaque".into(),
            },
        };
        send(&mut other, signal.clone()).await;
        assert!(matches!(
            recv(&mut other).await,
            M::Error {
                code: ErrorCode::BadRequest,
                ..
            }
        ));
        send(&mut host, signal.clone()).await;
        assert_eq!(recv(&mut guest).await, signal);
        if reason == Departure::Left {
            send(&mut guest, M::Leave { session_id }).await;
        } else {
            drop(guest);
        }
        assert_eq!(recv(&mut host).await, M::PeerLeft { session_id, reason });
    }
}

#[tokio::test]
async fn reject_and_timeouts() {
    let (url, clock) = server().await;
    let mut host = open(&url).await;
    let mut guest = open(&url).await;
    let code = register(&mut host).await;
    for elapsed in [0, 30_000, 35_000] {
        let request_id = request(&mut host, &mut guest, &code).await;
        clock.fetch_add(elapsed, Ordering::SeqCst);
        if elapsed < 35_000 {
            send(
                &mut host,
                M::Decision {
                    request_id,
                    accept: false,
                },
            )
            .await;
        }
        assert_eq!(
            recv(&mut guest).await,
            M::Rejected {
                reason: if elapsed == 0 {
                    Rejection::Rejected
                } else {
                    Rejection::Timeout
                }
            }
        );
    }
}

#[tokio::test]
async fn code_locked_after_five_failed_joins() {
    let (url, _) = server().await;
    let mut host = open(&url).await;
    let mut guest = open(&url).await;
    let code = register(&mut host).await;
    for _ in 0..5 {
        let request_id = request(&mut host, &mut guest, &code).await;
        send(
            &mut host,
            M::Decision {
                request_id,
                accept: false,
            },
        )
        .await;
        assert_eq!(
            recv(&mut guest).await,
            M::Rejected {
                reason: Rejection::Rejected
            }
        );
    }
    assert!(matches!(
        recv(&mut host).await,
        M::Error {
            code: ErrorCode::CodeLocked,
            ..
        }
    ));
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
async fn invalid_code_per_ip_rolling_window() {
    let (url, clock) = server().await;
    let mut host = open(&url).await;
    let code = register(&mut host).await;
    let mut guest = open(&url).await;
    // A second, well-formed code that cannot match the only registration.
    let unknown = if code == "000000" { "000001" } else { "000000" };
    let invalid = M::Join {
        code: unknown.into(),
        device_name: "B".into(),
    };
    let error = |message: &str| M::Error {
        code: ErrorCode::InvalidCode,
        message: message.into(),
    };
    for _ in 0..10 {
        send(&mut guest, invalid.clone()).await;
        assert_eq!(recv(&mut guest).await, error("InvalidCode"));
    }
    let mut next = open(&url).await;
    clock.fetch_add(59_999, Ordering::SeqCst);
    send(&mut next, invalid.clone()).await;
    assert_eq!(recv(&mut next).await, error("rate_limited"));
    request(&mut host, &mut next, &code).await;
    clock.fetch_add(1, Ordering::SeqCst);
    send(&mut guest, invalid).await;
    assert_eq!(recv(&mut guest).await, error("InvalidCode"));
}

#[tokio::test]
async fn eleven_valid_joins_from_one_ip_do_not_use_invalid_code_quota() {
    let (url, _) = server().await;
    let mut host = open(&url).await;
    let code = register(&mut host).await;
    for _ in 0..11 {
        let mut guest = open(&url).await;
        let request_id = request(&mut host, &mut guest, &code).await;
        drop(guest);
        assert_eq!(recv(&mut host).await, M::Cancelled { request_id });
    }
    let mut guest = open(&url).await;
    send(
        &mut guest,
        M::Join {
            code: "invalid".into(),
            device_name: "B".into(),
        },
    )
    .await;
    assert_eq!(
        recv(&mut guest).await,
        M::Error {
            code: ErrorCode::InvalidCode,
            message: "InvalidCode".into(),
        }
    );
}

#[tokio::test]
async fn guest_disconnect_cancels_consent_without_counting_a_failure() {
    let (url, _) = server().await;
    let mut host = open(&url).await;
    let code = register(&mut host).await;
    // Five cancellations would lock the code if they counted as failures.
    for _ in 0..5 {
        let mut guest = open(&url).await;
        let request_id = request(&mut host, &mut guest, &code).await;
        drop(guest);
        assert_eq!(recv(&mut host).await, M::Cancelled { request_id });
        // A late approval must not consume the code or end the host's session.
        send(
            &mut host,
            M::Decision {
                request_id,
                accept: true,
            },
        )
        .await;
    }
    let mut next = open(&url).await;
    let request_id = request(&mut host, &mut next, &code).await;
    send(
        &mut host,
        M::Decision {
            request_id,
            accept: true,
        },
    )
    .await;
    assert!(matches!(recv(&mut host).await, M::Started { .. }));
    assert!(matches!(recv(&mut next).await, M::Accepted { .. }));
}
