#![cfg(windows)]
#[path = "platform/mouse/mod.rs"]
mod mouse;
mod platform;
use input::protocol::Input;
use input::{
    injector::{Desktop, Injector, Policy},
    platform::{WindowsDesktop, spawn_peer_cursor},
    protocol::{Button, Cursor},
};
use platform::*;
use std::{
    io::{BufRead, BufReader},
    process::{Command, Stdio},
    sync::{Arc, Mutex, atomic::AtomicBool, mpsc},
    time::{Duration, Instant},
};
static DESKTOP: Mutex<()> = Mutex::new(());
use windows::Win32::UI::WindowsAndMessaging::*;

#[test]
fn click_drag_and_wheel_without_activation() {
    let _lock = DESKTOP.lock().unwrap();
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

#[test]
fn external_editor() {
    if std::env::var_os("REMOTE_COLLAB_TEST_EDITOR").is_none() {
        return;
    }
    Fixture::run(false, |f| {
        let editor = edit::edit(&f);
        pump();
        println!("editor={}", editor.0 as usize);
        mouse::wait_for_click(editor);
    });
}

#[test]
fn guest_can_click_through_own_overlay() {
    let _lock = DESKTOP.lock().unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "external_editor", "--nocapture"])
        .env("REMOTE_COLLAB_TEST_EDITOR", "1")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let editor: usize = lines
        .by_ref()
        .find_map(|line| line.unwrap().split_once("editor=")?.1.parse().ok())
        .unwrap();
    let desktop = WindowsDesktop::on_injection_thread();
    let r = desktop.monitor_rect().unwrap();
    let x = 120. / f64::from(r.width - 1);
    let y = 130. / f64::from(r.height - 1);
    let (tx, rx) = mpsc::channel();
    let overlay = spawn_peer_cursor("Guest".into(), rx);
    tx.send(Cursor::Position { x, y }).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !mouse::overlay_at(120, 130) {
        assert!(Instant::now() < deadline, "overlay not visible");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(desktop.window_at((120, 130)), Some(editor));
    let mut injector = Injector::new(
        desktop,
        Policy {
            block_own_process: true,
        },
        Arc::new(AtomicBool::new(true)),
    );
    for down in [true, false] {
        assert_eq!(
            injector.inject(
                Input::Button {
                    x,
                    y,
                    button: Button::Left,
                    down
                },
                Instant::now()
            ),
            None
        );
    }
    assert!(child.wait().unwrap().success());
    drop(tx);
    overlay.join().unwrap();
}
