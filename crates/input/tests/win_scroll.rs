#![cfg(windows)]
mod platform;
use input::{injector::Desktop, platform::WindowsDesktop, protocol::Input};
use platform::*;
use std::time::Instant;
use windows::{
    Win32::UI::{Controls::EM_GETFIRSTVISIBLELINE, WindowsAndMessaging::*},
    core::{HSTRING, w},
};

#[test]
fn scrollbar_moves_background_edit() {
    Fixture::run(false, check);
}

fn check(mut f: Fixture) {
    let desktop = WindowsDesktop::on_injection_thread();
    let before = snapshot();
    let text = HSTRING::from(
        (0..200)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join("\r\n"),
    );
    // SAFETY: The fixture owns this child and the text is copied during creation.
    let edit = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("EDIT"),
            &text,
            WS_CHILD
                | WS_VISIBLE
                | WS_VSCROLL
                | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL) as u32),
            0,
            0,
            230,
            155,
            Some(f.window),
            None,
            None,
            None,
        )
        .unwrap()
    };
    pump();
    // SAFETY: The edit is live and this read-only query takes no pointer arguments.
    let first = || unsafe { SendMessageW(edit, EM_GETFIRSTVISIBLELINE, None, None) }.0;
    let bar = || desktop.scroll_bar(edit.0 as usize, true).unwrap();
    let b = bar();
    let x = b.rect.origin.0 + b.rect.width / 2;
    let y = b.rect.origin.1 + b.rect.height - b.arrow / 2;
    assert_eq!(first(), 0);
    for down in [true, false] {
        assert_eq!(f.button(x, y, down), None);
    }
    pump();
    assert_eq!(first(), 1);
    assert_eq!(snapshot(), before);
    let b = bar();
    let start = b.rect.origin.1 + (b.thumb.0 + b.thumb.1) / 2;
    let middle = b.rect.origin.1 + b.rect.height / 2;
    assert_eq!(f.button(x, start, true), None);
    let (mx, my) = f.at(x, middle);
    assert_eq!(
        f.injector
            .inject(Input::Move { x: mx, y: my }, Instant::now()),
        None
    );
    pump();
    assert_eq!(f.button(x, middle, false), None);
    pump();
    assert!((85..=110).contains(&first()), "first line {}", first());
    assert_eq!(snapshot(), before);
}
