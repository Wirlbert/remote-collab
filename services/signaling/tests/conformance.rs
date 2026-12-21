mod common;
use collab_core::protocol::{Departure, Payload};
use collab_core::protocol::{ErrorCode, Message as M, Rejection};
use common::{open, recv, request, send};
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message as Wire;

async fn server() -> String {
    collab_core::install_tls_provider();
    match std::env::var("SIGNALING_URL") {
        Ok(url) => return url,
        Err(std::env::VarError::NotPresent) => {}
        Err(err) => panic!("invalid SIGNALING_URL: {err}"),
    }
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/ws", listener.local_addr().unwrap());
    tokio::spawn(signaling::serve_with_grace(listener, 2));
    url
}

async fn register(host: &mut common::Client) -> String {
    common::register(host).await.0
}

#[tokio::test]
async fn unsupported_version_closes() {
    let url = server().await;
    let mut client = open(&url).await;
    client.send(Wire::text(r#"{"v":99}"#)).await.unwrap();
    assert!(matches!(
        recv(&mut client).await,
        M::Error {
            code: ErrorCode::UnsupportedVersion,
            ..
        }
    ));
    assert!(matches!(
        tokio::time::timeout(std::time::Duration::from_secs(3), client.next())
            .await
            .unwrap(),
        Some(Ok(Wire::Close(_)))
    ));
}

#[tokio::test]
async fn pair_relay_leave_and_disconnect() {
    for reason in [Departure::Left, Departure::Disconnected] {
        let url = server().await;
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
        let M::Started { session_id, .. } = recv(&mut host).await else {
            panic!()
        };
        assert!(
            matches!(recv(&mut guest).await, M::Accepted { session_id: id, host_name, .. } if id == session_id && host_name == "Host")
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
        for payload in [
            Payload::Answer {
                sdp: "opaque answer".into(),
            },
            Payload::Candidate {
                candidate: "ice".into(),
                sdp_mid: None,
                sdp_m_line_index: Some(0),
            },
        ] {
            let reply = M::Signal {
                session_id,
                payload,
            };
            send(&mut guest, reply.clone()).await;
            assert_eq!(recv(&mut host).await, reply);
        }
        if reason == Departure::Left {
            send(&mut guest, M::Leave { session_id }).await;
        } else {
            drop(guest);
        }
        assert_eq!(recv(&mut host).await, M::PeerLeft { session_id, reason });
    }
}

#[tokio::test]
async fn code_locked_after_five_failed_joins() {
    let url = server().await;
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
async fn eleven_valid_joins_from_one_ip_do_not_use_invalid_code_quota() {
    let url = server().await;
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
    let url = server().await;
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
