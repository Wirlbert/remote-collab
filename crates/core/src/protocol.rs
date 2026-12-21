use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
pub enum Message {
    #[serde(rename = "ping")]
    Ping,
    #[serde(rename = "pong")]
    Pong,
    #[serde(rename = "session.resume")]
    Resume {
        session_id: Uuid,
        resume_token: String,
    },
    #[serde(rename = "session.resumed")]
    Resumed { session_id: Uuid },
    #[serde(rename = "host.register")]
    Register { device_name: String },
    #[serde(rename = "host.registered")]
    Registered { code: String, expires_at: i64 },
    #[serde(rename = "guest.join")]
    Join { code: String, device_name: String },
    #[serde(rename = "join.pending")]
    Pending,
    #[serde(rename = "join.request")]
    Request {
        request_id: Uuid,
        guest_name: String,
    },
    #[serde(rename = "join.cancelled")]
    Cancelled { request_id: Uuid },
    #[serde(rename = "host.decision")]
    Decision { request_id: Uuid, accept: bool },
    #[serde(rename = "join.accepted")]
    Accepted {
        session_id: Uuid,
        host_name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resume_token: Option<String>,
    },
    #[serde(rename = "session.started")]
    Started {
        session_id: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resume_token: Option<String>,
    },
    #[serde(rename = "join.rejected")]
    Rejected { reason: Rejection },
    #[serde(rename = "signal")]
    Signal { session_id: Uuid, payload: Payload },
    #[serde(rename = "session.leave")]
    Leave { session_id: Uuid },
    #[serde(rename = "peer.left")]
    PeerLeft { session_id: Uuid, reason: Departure },
    #[serde(rename = "error")]
    Error { code: ErrorCode, message: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub enum Payload {
    Offer {
        sdp: String,
    },
    Answer {
        sdp: String,
    },
    Candidate {
        candidate: String,
        sdp_mid: Option<String>,
        sdp_m_line_index: Option<u16>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rejection {
    Rejected,
    Timeout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Departure {
    Left,
    Disconnected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidCode,
    CodeExpired,
    CodeLocked,
    UnsupportedVersion,
    BadRequest,
    ResumeFailed,
}

impl Message {
    pub fn encode(&self) -> String {
        #[derive(Serialize)]
        struct Envelope<'a> {
            v: u8,
            #[serde(flatten)]
            body: &'a Message,
        }
        serde_json::to_string(&Envelope { v: 1, body: self })
            .expect("JSON-compatible protocol fields")
    }

    pub fn decode(text: &str) -> Result<Self, ErrorCode> {
        let json: serde_json::Value =
            serde_json::from_str(text).map_err(|_| ErrorCode::BadRequest)?;
        match json.get("v") {
            None => Err(ErrorCode::BadRequest),
            Some(v) if v != 1 => Err(ErrorCode::UnsupportedVersion),
            _ => serde_json::from_value(json).map_err(|_| ErrorCode::BadRequest),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keepalive_and_legacy_accept() {
        assert_eq!(Message::Ping.encode(), r#"{"v":1,"type":"ping"}"#);
        assert_eq!(Message::Pong.encode(), r#"{"v":1,"type":"pong"}"#);
        let wire = json!({"v":1,"type":"join.accepted","sessionId":Uuid::nil(),"hostName":"A"});
        assert!(matches!(
            Message::decode(&wire.to_string()),
            Ok(Message::Accepted {
                resume_token: None,
                ..
            })
        ));
    }
    #[test]
    fn round_trip_v1() {
        let id = Uuid::new_v4();
        for body in [
            json!({"type":"ping"}),
            json!({"type":"pong"}),
            json!({"type":"session.resume","sessionId":id,"resumeToken":"abc"}),
            json!({"type":"session.resumed","sessionId":id}),
            json!({"type":"join.accepted","sessionId":id,"hostName":"A","resumeToken":"abc"}),
            json!({"type":"session.started","sessionId":id,"resumeToken":"def"}),
            json!({"type":"error","code":"resume_failed","message":"failed"}),
            json!({"type":"host.register","deviceName":"A"}),
            json!({"type":"host.registered","code":"001234","expiresAt":1800000000000_i64}),
            json!({"type":"guest.join","code":"001234","deviceName":"B"}),
            json!({"type":"join.pending"}),
            json!({"type":"join.request","requestId":id,"guestName":"B"}),
            json!({"type":"join.cancelled","requestId":id}),
            json!({"type":"host.decision","requestId":id,"accept":true}),
            json!({"type":"join.accepted","sessionId":id,"hostName":"A"}),
            json!({"type":"session.started","sessionId":id}),
            json!({"type":"join.rejected","reason":"timeout"}),
            json!({"type":"signal","sessionId":id,"payload":{"kind":"offer","sdp":"s"}}),
            json!({"type":"signal","sessionId":id,"payload":{"kind":"answer","sdp":"s"}}),
            json!({"type":"signal","sessionId":id,"payload":{"kind":"candidate","candidate":"c","sdpMid":"0","sdpMLineIndex":0}}),
            json!({"type":"session.leave","sessionId":id}),
            json!({"type":"peer.left","sessionId":id,"reason":"disconnected"}),
            json!({"type":"error","code":"unsupported_version","message":"v"}),
        ] {
            let mut wire = body;
            wire["v"] = json!(1);
            let msg = Message::decode(&wire.to_string()).unwrap();
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&msg.encode()).unwrap(),
                wire
            );
        }
    }

    #[test]
    fn unsupported_version() {
        assert_eq!(
            Message::decode(r#"{"v":2,"type":"future"}"#),
            Err(ErrorCode::UnsupportedVersion)
        );
        assert_eq!(Message::decode("{}"), Err(ErrorCode::BadRequest));
    }
}
