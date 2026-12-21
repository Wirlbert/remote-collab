use std::time::Instant;
use windows::Win32::{
    Foundation::{HWND, RECT},
    UI::WindowsAndMessaging::*,
};
use windows::core::w;

pub fn wait_for_click(edit: HWND) {
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    let mut pressed = false;
    loop {
        let mut msg = MSG::default();
        // SAFETY: Inspect the test edit control's own queue before dispatch.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.hwnd == edit {
                    if msg.message == WM_LBUTTONDOWN {
                        pressed = true;
                    }
                    if msg.message == WM_LBUTTONUP && pressed {
                        return;
                    }
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        assert!(Instant::now() < deadline, "no click in test editor");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

pub fn overlay_at(x: i32, y: i32) -> bool {
    // SAFETY: Only query window metadata, and check that it belongs to this process.
    unsafe {
        let Ok(window) = FindWindowW(w!("RemoteCollabPeerCursor"), None) else {
            return false;
        };
        let mut pid = 0;
        let mut r = RECT::default();
        GetWindowThreadProcessId(window, Some(&mut pid));
        pid == std::process::id()
            && IsWindowVisible(window).as_bool()
            && GetWindowRect(window, &mut r).is_ok()
            && (r.left, r.top) == (x, y)
    }
}
