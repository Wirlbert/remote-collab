use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Button {
    Left,
    Middle,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Key {
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    Enter,
    NumpadEnter,
    Backspace,
    Delete,
    Tab,
    Escape,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Shortcut {
    Copy,
    Cut,
    Paste,
    SelectAll,
    Undo,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Input {
    Move {
        x: f64,
        y: f64,
    },
    Button {
        x: f64,
        y: f64,
        button: Button,
        down: bool,
    },
    Wheel {
        x: f64,
        y: f64,
        dx: i32,
        dy: i32,
    },
    Key {
        code: Key,
        down: bool,
    },
    Text {
        text: String,
    },
    Shortcut {
        name: Shortcut,
    },
    Menu {
        token: u32,
        id: u32,
    },
    Release,
    Resync {
        epoch: u32,
    },
}

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    Elevated,
    Uwp,
    Nonclient,
    Menu,
    OwnWindow,
    NoTarget,
}

#[derive(Debug, Serialize)]
#[serde(tag = "t")]
pub enum Notice {
    #[serde(rename = "menu.open")]
    MenuOpen(crate::injector::MenuOpen),
    #[serde(rename = "resync")]
    Resync { epoch: u32 },
    #[serde(rename = "control")]
    Control { enabled: bool },
    #[serde(rename = "input.blocked")]
    Blocked { reason: Reason },
}

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub enum Reject {
    Invalid,
    Version,
    Kind,
    Coordinates,
    TextLength,
    Code,
    Delta,
    Rate,
}

pub fn parse(message: &str) -> Result<Input, Reject> {
    let value: serde_json::Value = serde_json::from_str(message).map_err(|_| Reject::Invalid)?;
    // The synchronization marker shares its wire format with the control channel.
    let marker = value["t"] == "resync" && value.get("v").is_none();
    if !marker && value["v"].as_u64() != Some(1) {
        return Err(Reject::Version);
    }
    match value["t"].as_str() {
        Some("key") => {
            serde_json::from_value::<Key>(value["code"].clone()).map_err(|_| Reject::Code)?;
        }
        Some("move" | "button" | "wheel" | "shortcut" | "release" | "text" | "resync" | "menu") => {
        }
        _ => return Err(Reject::Kind),
    }
    let input: Input = serde_json::from_value(value).map_err(|_| Reject::Invalid)?;
    match &input {
        Input::Move { x, y } | Input::Button { x, y, .. } | Input::Wheel { x, y, .. }
            if !(0.0..=1.0).contains(x) || !(0.0..=1.0).contains(y) =>
        {
            Err(Reject::Coordinates)
        }
        Input::Wheel { dx, dy, .. }
            if !(-1200..=1200).contains(dx) || !(-1200..=1200).contains(dy) =>
        {
            Err(Reject::Delta)
        }
        Input::Text { text } if !(1..=256).contains(&text.chars().count()) => {
            Err(Reject::TextLength)
        }
        _ => Ok(input),
    }
}

/// Per connection, including malformed packets in the rolling one-second budget.
#[derive(Default)]
pub struct Receiver {
    arrivals: VecDeque<Instant>,
    logged: HashMap<Reject, Instant>,
}

impl Receiver {
    pub fn accept(&mut self, message: &str, now: Instant) -> Option<Input> {
        while self
            .arrivals
            .front()
            .is_some_and(|at| now.duration_since(*at) >= Duration::from_secs(1))
        {
            self.arrivals.pop_front();
        }
        let result = if self.arrivals.len() >= 500 {
            Err(Reject::Rate)
        } else {
            self.arrivals.push_back(now);
            parse(message)
        };
        match result {
            Ok(input) => Some(input),
            Err(reason) => {
                if self
                    .logged
                    .get(&reason)
                    .is_none_or(|at| now.duration_since(*at) >= Duration::from_secs(10))
                {
                    eprintln!("Rejected guest input: {reason:?}");
                    self.logged.insert(reason, now);
                }
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn resync_is_a_u32_on_both_channels() {
        for epoch in [0, 1, u32::MAX] {
            let wire = serde_json::to_string(&Notice::Resync { epoch }).unwrap();
            assert_eq!(wire, format!(r#"{{"t":"resync","epoch":{epoch}}}"#));
            assert_eq!(parse(&wire), Ok(Input::Resync { epoch }));
            assert_eq!(
                parse(&json!({"v":1,"t":"resync","epoch":epoch}).to_string()),
                Ok(Input::Resync { epoch })
            );
        }
        for epoch in [
            json!(-1),
            json!(0.5),
            json!(4294967296_u64),
            json!("1"),
            json!(null),
        ] {
            assert_eq!(
                parse(&json!({"t":"resync","epoch":epoch}).to_string()),
                Err(Reject::Invalid)
            );
        }
        assert_eq!(
            parse(r#"{"v":2,"t":"resync","epoch":1}"#),
            Err(Reject::Version)
        );
    }

    #[test]
    fn menu_wire_format() {
        use crate::injector::{MenuItem, MenuOpen};
        let notice = Notice::MenuOpen(MenuOpen {
            token: 7,
            x: 0.12,
            y: 0.08,
            items: vec![
                MenuItem::Command {
                    label: "儲存(&S)\tCtrl+S".into(),
                    id: 3,
                    enabled: true,
                    checked: false,
                },
                MenuItem::Separator { separator: true },
                MenuItem::Submenu {
                    label: "最近".into(),
                    enabled: true,
                    items: vec![MenuItem::Command {
                        label: "test".into(),
                        id: 4,
                        enabled: false,
                        checked: true,
                    }],
                },
            ],
        });
        assert_eq!(
            serde_json::to_value(notice).unwrap(),
            json!({"t":"menu.open","token":7,"x":0.12,"y":0.08,"items":[
                {"label":"儲存(&S)\tCtrl+S","id":3,"enabled":true,"checked":false},
                {"separator":true},{"label":"最近","enabled":true,"items":[{"label":"test","id":4,"enabled":false,"checked":true}]}
            ]})
        );
        assert_eq!(
            serde_json::to_value(Notice::Blocked {
                reason: Reason::Menu
            })
            .unwrap(),
            json!({"t":"input.blocked","reason":"menu"})
        );
    }
    #[test]
    fn menu_only_accepts_unsigned_32_bit_ids_and_tokens() {
        for (token, id) in [(7, 3), (0, u32::MAX), (u32::MAX, 0)] {
            assert_eq!(
                parse(&json!({"v":1,"t":"menu","token":token,"id":id}).to_string()),
                Ok(Input::Menu { token, id })
            );
        }
        for key in ["token", "id"] {
            let mut msg = json!({"v":1,"t":"menu","id":3,"token":1});
            msg.as_object_mut().unwrap().remove(key);
            assert_eq!(parse(&msg.to_string()), Err(Reject::Invalid));
            for bad in [
                json!(-1),
                json!(0.5),
                json!(4294967296_u64),
                json!("2"),
                json!(null),
                json!(false),
            ] {
                msg[key] = bad;
                assert_eq!(parse(&msg.to_string()), Err(Reject::Invalid));
            }
        }
    }
    #[test]
    fn messages() {
        for msg in [
            json!({"v":1,"t":"move","x":0,"y":1}),
            json!({"v":1,"t":"button","x":0.5,"y":1,"button":"middle","down":true}),
            json!({"v":1,"t":"wheel","x":1,"y":0,"dx":1200,"dy":-1200}),
            json!({"v":1,"t":"key","code":"F12","down":false}),
            json!({"v":1,"t":"text","text":"🦀".repeat(256)}),
            json!({"v":1,"t":"shortcut","name":"selectAll"}),
            json!({"v":1,"t":"release"}),
        ] {
            assert!(parse(&msg.to_string()).is_ok(), "{msg}")
        }
        assert_eq!(
            serde_json::to_value(Notice::Control { enabled: true }).unwrap(),
            json!({"t":"control","enabled":true})
        );
        assert_eq!(
            serde_json::to_value(Notice::Blocked {
                reason: Reason::OwnWindow
            })
            .unwrap(),
            json!({"t":"input.blocked","reason":"own-window"})
        );
    }

    #[test]
    fn invalid() {
        use Reject::*;
        assert_eq!(parse("{"), Err(Invalid));
        for (msg, reason) in [
            (json!({"t":"release"}), Version),
            (json!({"v":2,"t":"release"}), Version),
            (json!({"v":1,"t":"other"}), Kind),
            (json!({"v":1,"t":"move","x":0}), Invalid),
            (json!({"v":1,"t":"move","x":-0.1,"y":1}), Coordinates),
            (
                json!({"v":1,"t":"button","x":0,"y":1.1,"button":"left","down":false}),
                Coordinates,
            ),
            (
                json!({"v":1,"t":"wheel","x":0,"y":1,"dx":1201,"dy":0}),
                Delta,
            ),
            (
                json!({"v":1,"t":"wheel","x":0,"y":1,"dx":0,"dy":-1201}),
                Delta,
            ),
            (json!({"v":1,"t":"text","text":""}), TextLength),
            (
                json!({"v":1,"t":"text","text":"字".repeat(257)}),
                TextLength,
            ),
            (json!({"v":1,"t":"key","code":"KeyA","down":true}), Code),
            (json!({"v":1,"t":"shortcut","name":"save"}), Invalid),
        ] {
            assert_eq!(parse(&msg.to_string()), Err(reason), "{msg}")
        }
    }
    #[test]
    fn flood_recovers() {
        let mut receiver = Receiver::default();
        let now = Instant::now();
        let msg = r#"{"v":1,"t":"release"}"#;
        for _ in 0..500 {
            assert_eq!(receiver.accept(msg, now), Some(Input::Release))
        }
        assert_eq!(receiver.accept(msg, now + Duration::from_millis(999)), None);
        assert_eq!(
            receiver.accept(msg, now + Duration::from_secs(1)),
            Some(Input::Release)
        );
    }
}
