mod common;
use collab_core::protocol::{Departure, Payload};
use collab_core::protocol::{ErrorCode, Message as M, Rejection};
use common::{open, recv, request, send};
use futures_util::{SinkExt, StreamExt};
use tokio::{
    net::TcpListener,
    time::{Duration, Instant, sleep, timeout},
};
use tokio_tungstenite::tungstenite::Message as Wire;

async fn server() -> String {
    server_with_grace(60).await
}
async fn server_with_grace(grace: u64) -> String {
    collab_core::install_tls_provider();
    match std::env::var("SIGNALING_URL") {
        Ok(url) => return url,
        Err(std::env::VarError::NotPresent) => {}
        Err(err) => panic!("invalid SIGNALING_URL: {err}"),
    }
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/ws", listener.local_addr().unwrap());
    tokio::spawn(signaling::serve_with_grace(listener, grace));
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
async fn legacy_pair_relay_leave() {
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
    send(&mut guest, M::Leave { session_id }).await;
    assert_eq!(
        recv(&mut host).await,
        M::PeerLeft {
            session_id,
            reason: Departure::Left
        }
    );
}

async fn pair(url: &str) -> (common::Client, common::Client, uuid::Uuid, String) {
    let mut host = open(url).await;
    let mut guest = open(url).await;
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
    let M::Started {
        session_id,
        resume_token: Some(host_token),
    } = recv(&mut host).await
    else {
        panic!("missing host token")
    };
    let M::Accepted {
        session_id: id,
        resume_token: Some(token),
        ..
    } = recv(&mut guest).await
    else {
        panic!("missing guest token")
    };
    assert_eq!(session_id, id);
    assert!(host_token != token);
    for key in [&host_token, &token] {
        assert!(
            key.len() == 32
                && key
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
    }
    (host, guest, session_id, token)
}

#[tokio::test]
async fn ping_pong() {
    let mut ws = open(&server().await).await;
    send(&mut ws, M::Ping).await;
    assert_eq!(recv(&mut ws).await, M::Pong);
}

#[tokio::test]
async fn resume_after_two_seconds_preserves_bidirectional_relay() {
    let url = server().await;
    let (mut host, guest, session_id, resume_token) = pair(&url).await;
    drop(guest);
    sleep(Duration::from_secs(2)).await;
    let mut guest = open(&url).await;
    send(
        &mut guest,
        M::Resume {
            session_id,
            resume_token,
        },
    )
    .await;
    assert_eq!(recv(&mut guest).await, M::Resumed { session_id });
    let offer = M::Signal {
        session_id,
        payload: Payload::Offer { sdp: "new".into() },
    };
    send(&mut host, offer.clone()).await;
    assert_eq!(recv(&mut guest).await, offer);
    let answer = M::Signal {
        session_id,
        payload: Payload::Answer { sdp: "ok".into() },
    };
    send(&mut guest, answer.clone()).await;
    assert_eq!(recv(&mut host).await, answer);
}

async fn rejected(ws: &mut common::Client, session_id: uuid::Uuid, resume_token: String) {
    send(
        ws,
        M::Resume {
            session_id,
            resume_token,
        },
    )
    .await;
    assert!(matches!(
        recv(ws).await,
        M::Error {
            code: ErrorCode::ResumeFailed,
            ..
        }
    ));
}
#[tokio::test]
async fn wrong_token_does_not_consume_resume() {
    let url = server().await;
    let (_host, guest, session_id, resume_token) = pair(&url).await;
    drop(guest);
    let mut replacement = open(&url).await;
    let mut wrong = resume_token.clone();
    wrong.replace_range(0..1, if wrong.starts_with('0') { "1" } else { "0" });
    rejected(&mut replacement, session_id, wrong).await;
    send(
        &mut replacement,
        M::Resume {
            session_id,
            resume_token,
        },
    )
    .await;
    assert_eq!(recv(&mut replacement).await, M::Resumed { session_id });
}

#[tokio::test]
async fn expiry_notifies_then_refuses_resume() {
    let grace = if std::env::var_os("SIGNALING_URL").is_some() {
        std::env::var("SIGNALING_RESUME_GRACE_SECS").map_or(60, |s| s.parse().unwrap())
    } else {
        2
    };
    let url = server_with_grace(grace).await;
    let (mut host, guest, session_id, resume_token) = pair(&url).await;
    let start = Instant::now();
    drop(guest);
    let wire = timeout(Duration::from_secs(grace + 5), host.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(start.elapsed() + Duration::from_millis(50) >= Duration::from_secs(grace));
    assert_eq!(
        M::decode(wire.to_text().unwrap()).unwrap(),
        M::PeerLeft {
            session_id,
            reason: Departure::Disconnected
        }
    );
    rejected(&mut open(&url).await, session_id, resume_token).await;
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
