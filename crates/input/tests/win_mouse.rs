#![cfg(windows)]
mod platform;
use input::protocol::Input;
use platform::*;
use std::time::Instant;
use windows::Win32::UI::WindowsAndMessaging::*;

#[test]
fn click_drag_and_wheel_without_activation() {
    Fixture::run(false, check);
}

fn check(mut f: Fixture) {
    let before = snapshot();
    assert_eq!(f.button(120, 130, true), None);
    let (x, y) = f.at(60, 200);
    f.injector.inject(Input::Move { x, y }, Instant::now());
    f.button(60, 200, false);
    let (x, y) = f.at(120, 130);
    f.injector.inject(
        Input::Wheel {
            x,
            y,
            dx: 120,
            dy: -120,
        },
        Instant::now(),
    );
    let received = pump();
    assert_eq!(snapshot(), before);
    assert!(
        received.windows(5).any(|m| m
            == [
                (WM_LBUTTONDOWN, 1, 20, 30),
                (WM_MOUSEMOVE, 1, -40, 100),
                (WM_LBUTTONUP, 0, -40, 100),
                (WM_MOUSEWHEEL, (-120i16 as u16 as usize) << 16, 120, 130),
                (WM_MOUSEHWHEEL, 120 << 16, 120, 130)
            ]),
        "{received:?}"
    );
}
