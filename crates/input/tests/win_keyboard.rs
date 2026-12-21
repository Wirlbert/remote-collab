#![cfg(windows)]
mod platform;
use input::protocol::{Input, Key, Shortcut};
use platform::*;
use std::time::Instant;

#[test]
fn background_edit() {
    Fixture::run(false, check);
}

fn check(mut f: Fixture) {
    let edit = platform::edit::edit(&f);
    let before = snapshot();
    assert_ne!(before.1, edit);
    for down in [true, false] {
        assert_eq!(f.button(120, 130, down), None)
    }
    pump();
    let mut send = |event| {
        assert_eq!(f.injector.inject(event, Instant::now()), None);
        pump();
        assert_eq!(snapshot(), before);
    };
    send(Input::Text {
        text: "你好abc".into(),
    });
    assert_eq!(platform::edit::text(edit), "你好abc");
    for down in [true, false] {
        send(Input::Key {
            code: Key::Backspace,
            down,
        })
    }
    assert_eq!(platform::edit::text(edit), "你好ab");
    send(Input::Shortcut {
        name: Shortcut::SelectAll,
    });
    send(Input::Text { text: "x".into() });
    assert_eq!(platform::edit::text(edit), "x");
}
