#![cfg(windows)]
mod platform;
use input::protocol::Reason;
use platform::*;
#[test]
fn protects_own_root_including_child() {
    Fixture::run(true, check);
}

fn check(mut f: Fixture) {
    let before = snapshot();
    assert_eq!(f.button(120, 130, true), Some(Reason::OwnWindow));
    assert!(
        pump()
            .iter()
            .all(|m| m.0 != windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONDOWN)
    );
    let child = edit::edit(&f);
    let reason = f.injector.inject(
        input::protocol::Input::Button {
            x: f.at(120, 130).0,
            y: f.at(120, 130).1,
            button: input::protocol::Button::Left,
            down: true,
        },
        std::time::Instant::now() + std::time::Duration::from_secs(3),
    );
    assert_eq!(reason, Some(Reason::OwnWindow));
    pump();
    assert_eq!(edit::text(child), "");
    assert_eq!(snapshot(), before);
}
