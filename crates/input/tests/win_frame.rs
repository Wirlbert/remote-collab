#![cfg(windows)]
mod platform;
use input::{
    injector::{Desktop, Hit},
    platform::WindowsDesktop,
    protocol::Input,
};
use platform::*;
use std::time::Instant;
use windows::Win32::UI::WindowsAndMessaging::*;

#[test]
fn drag_resize_zoom_without_activation() {
    Fixture::run_with_style(false, WS_OVERLAPPEDWINDOW, check);
}

fn check(mut f: Fixture) {
    let mut desktop = WindowsDesktop::on_injection_thread();
    let before = snapshot();
    let w = f.window.0 as usize;
    let rect = || desktop.window_rect(w).unwrap();
    let initial = rect();
    let mut drag = |start: (i32, i32), end: (i32, i32)| {
        assert_eq!(f.button(start.0, start.1, true), None);
        let (x, y) = f.at(end.0, end.1);
        assert_eq!(
            f.injector.inject(Input::Move { x, y }, Instant::now()),
            None
        );
        assert_eq!(snapshot(), before);
        assert_eq!(f.button(end.0, end.1, false), None);
        let messages = pump();
        assert_eq!(snapshot(), before, "drag {start:?} -> {end:?}");
        assert!(
            !messages.iter().any(|m| m.0 == WM_ACTIVATE),
            "target activated during {start:?} -> {end:?}"
        );
    };
    let caption_y = (100..180)
        .find(|&y| desktop.hit_test(w, (230, y)) == Hit::Caption)
        .unwrap();
    drag((230, caption_y), (280, caption_y + 50));
    assert_eq!(rect().origin, (150, 150));
    assert_eq!(rect().width, initial.width);
    let corner = (150 + initial.width - 2, 150 + initial.height - 2);
    drag(corner, (corner.0 + 20, corner.1 + 20));
    assert_eq!(
        (rect().width, rect().height),
        (initial.width + 20, initial.height + 20)
    );
    drag((corner.0 + 20, corner.1 + 20), (225, 210));
    assert_eq!((rect().width, rect().height), (220, 150));
    // Grow again to leave ample room for caption buttons at high DPI.
    drag((368, 298), corner);
    let normal = rect();
    let button = |w| {
        let r = rect();
        (r.origin.1.max(0)..r.origin.1 + 80)
            .step_by(3)
            .find_map(|y| {
                (r.origin.0 + r.width - 220..r.origin.0 + r.width)
                    .step_by(3)
                    .find(|&x| desktop.hit_test(w, (x, y)) == Hit::Maximize)
                    .map(|x| (x, y))
            })
            .unwrap()
    };
    for zoomed in [true, false] {
        let p = button(w);
        drag(p, p);
        assert_eq!(desktop.is_zoomed(w), zoomed);
    }
    assert_eq!(rect(), normal);
    assert_eq!(normal.origin, (150, 150));
    for (cmd, zoomed) in [(SC_MAXIMIZE, true), (SC_RESTORE, false)] {
        desktop.menu_command(w, true, cmd).unwrap();
        assert!(!pump().iter().any(|m| m.0 == WM_ACTIVATE));
        assert_eq!(snapshot(), before);
        assert_eq!(desktop.is_zoomed(w), zoomed);
        let actual = desktop.window_rect(w).unwrap();
        if zoomed {
            assert!(actual.width > normal.width && actual.height > normal.height);
        } else {
            assert_eq!(actual, normal);
        }
    }
}
