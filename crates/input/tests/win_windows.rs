#![cfg(windows)]
mod platform;
use input::{
    injector::{Injector, Policy},
    platform::WindowsDesktop,
    protocol::{Input, Notice},
};
use std::{
    io::{BufRead, BufReader, Read},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{Foundation::HWND, UI::WindowsAndMessaging::*},
    core::{HSTRING, w},
};

fn create(title: &str) -> HWND {
    // SAFETY: The system class copies the title. The creating thread owns the returned window.
    unsafe {
        let window = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("STATIC"),
            &HSTRING::from(title),
            WS_OVERLAPPEDWINDOW,
            100,
            100,
            320,
            240,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        window
    }
}

#[test]
fn external_windows() {
    let Ok(prefix) = std::env::var("REMOTE_COLLAB_FIXTURE") else {
        return;
    };
    let first = create(&format!("{prefix}-A"));
    let second = create(&format!("{prefix}-B"));
    let done = Arc::new(AtomicBool::new(false));
    let stop = done.clone();
    std::thread::spawn(move || {
        let _ = std::io::stdin().read(&mut [0]);
        stop.store(true, Ordering::Release);
    });
    platform::pump();
    println!("windows ready");
    while !done.load(Ordering::Acquire) {
        platform::pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    // SAFETY: These windows belong to this thread and have not been destroyed.
    unsafe {
        DestroyWindow(second).unwrap();
        DestroyWindow(first).unwrap();
    }
}

#[test]
fn raise_background_window_and_exclude_own_process() {
    let prefix = format!("RemoteCollab-{}", std::process::id());
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "external_windows", "--nocapture"])
        .env("REMOTE_COLLAB_FIXTURE", &prefix)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    while !line.contains("windows ready") {
        assert_ne!(output.read_line(&mut line).unwrap(), 0);
    }
    let own = create(&prefix);
    let mut i = Injector::new(
        WindowsDesktop::on_injection_thread(),
        Policy {
            block_own_process: true,
        },
        Arc::new(AtomicBool::new(true)),
    );
    let list = |i: &mut Injector<WindowsDesktop>| {
        assert_eq!(i.inject(Input::Windows, Instant::now()), None);
        let Some(Notice::Windows { token, items }) = i.take_feedback() else {
            panic!()
        };
        assert!(!items.iter().any(|item| item.title == prefix));
        let pair: Vec<_> = items
            .into_iter()
            .filter(|item| item.title.starts_with(&format!("{prefix}-")))
            .collect();
        assert_eq!(pair.len(), 2);
        (token, pair)
    };
    let before = platform::snapshot();
    let (token, pair) = list(&mut i);
    assert_eq!(
        i.inject(
            Input::WindowRaise {
                token,
                id: pair[1].id
            },
            Instant::now()
        ),
        None
    );
    assert_eq!(list(&mut i).1[0].title, pair[1].title);
    assert_eq!(platform::snapshot(), before);
    // SAFETY: This thread created the excluded fixture window.
    unsafe {
        DestroyWindow(own).unwrap();
    }
    drop(child.stdin.take());
    assert!(child.wait().unwrap().success());
}

#[test]
fn minimized_window_restores_without_activation() {
    platform::Fixture::run_with_style(false, WS_OVERLAPPEDWINDOW, |mut f| {
        for down in [true, false] {
            assert_eq!(f.button(200, 260, down), None);
        }
        let name = format!("Minimized-{}", std::process::id());
        // SAFETY: The fixture owns this window, and the system copies its title.
        unsafe {
            SetWindowTextW(f.window, &HSTRING::from(&name)).unwrap();
            let _ = ShowWindow(f.window, SW_SHOWMINNOACTIVE);
            assert!(IsIconic(f.window).as_bool());
        }
        platform::pump();
        let before = platform::snapshot();
        f.injector.inject(Input::Windows, Instant::now());
        let Some(Notice::Windows { token, items }) = f.injector.take_feedback() else {
            panic!()
        };
        let id = items.iter().find(|i| i.title == name).unwrap().id;
        assert_eq!(
            f.injector
                .inject(Input::WindowRaise { token, id }, Instant::now()),
            None
        );
        assert!(!platform::pump().iter().any(|m| m.0 == WM_ACTIVATE));
        // SAFETY: The fixture window remains live through this query.
        assert!(!unsafe { IsIconic(f.window) }.as_bool());
        assert_eq!(platform::snapshot(), before);
    });
}
