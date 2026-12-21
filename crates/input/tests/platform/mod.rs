use input::{
    injector::{Desktop, Injector, Policy},
    platform::WindowsDesktop,
    protocol::{Button, Input},
};
use std::{
    cell::RefCell,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};
use windows::{
    Win32::{Foundation::*, UI::WindowsAndMessaging::*},
    core::w,
};

pub type Message = (u32, usize, i32, i32);
thread_local! {static SEEN:RefCell<Vec<Message>>=const{RefCell::new(Vec::new())};}
unsafe extern "system" fn procedure(w: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_GETMINMAXINFO {
        // SAFETY: Windows supplies a writable MINMAXINFO for the duration of this message.
        unsafe {
            (*(lp.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: 220, y: 150 };
        }
        return LRESULT(0);
    }
    if matches!(
        msg,
        WM_COMMAND | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE | WM_MOUSEWHEEL | WM_MOUSEHWHEEL
    ) {
        SEEN.with_borrow_mut(|v| {
            v.push((msg, wp.0, lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32))
        });
        return LRESULT(0);
    }
    // SAFETY: Forward the unmodified arguments supplied by the system window procedure.
    unsafe { DefWindowProcW(w, msg, wp, lp) }
}

pub struct Fixture {
    pub injector: Injector<WindowsDesktop>,
    pub window: HWND,
    width: f64,
    height: f64,
}
impl Fixture {
    #[allow(dead_code)] // Each integration test compiles this shared fixture separately.
    pub fn new(block_own_process: bool) -> Self {
        Self::with_style(block_own_process, WS_POPUP)
    }
    pub fn with_style(block_own_process: bool, style: WINDOW_STYLE) -> Self {
        let desktop = WindowsDesktop::on_injection_thread();
        let r = desktop.monitor_rect().unwrap();
        let class = w!("RemoteCollabInputTest");
        // SAFETY: Static class name and callback remain valid throughout the test.
        let window = unsafe {
            let atom = RegisterClassW(&WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: Some(procedure),
                lpszClassName: class,
                ..Default::default()
            });
            assert_ne!(atom, 0);
            let w = CreateWindowExW(
                WS_EX_TOPMOST
                    | if style == WS_POPUP {
                        WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW
                    } else {
                        WINDOW_EX_STYLE::default()
                    },
                class,
                w!(""),
                style,
                100,
                100,
                if style == WS_POPUP { 240 } else { 480 },
                if style == WS_POPUP { 160 } else { 320 },
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let _ = ShowWindow(w, SW_SHOWNOACTIVATE);
            w
        };
        pump();
        // A non-activating show can leave the fixture behind another topmost window.
        // Only adjust the test window during setup, before injecting any input.
        let expected = Some(window.0 as usize);
        let probe = (120, 130);
        if desktop.window_at(probe) != expected {
            // SAFETY: The fixture owns this live window. Preserve geometry and activation.
            unsafe {
                SetWindowPos(
                    window,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                )
                .unwrap();
            }
            let deadline = Instant::now() + Duration::from_secs(1);
            loop {
                pump();
                let hit = desktop.window_at(probe);
                if hit == expected {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "fixture {expected:?} obscured at {probe:?} by {hit:?}"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        Self {
            injector: Injector::new(
                desktop,
                Policy { block_own_process },
                Arc::new(AtomicBool::new(true)),
            ),
            window,
            width: f64::from(r.width - 1),
            height: f64::from(r.height - 1),
        }
    }
    pub fn at(&self, x: i32, y: i32) -> (f64, f64) {
        (f64::from(x) / self.width, f64::from(y) / self.height)
    }
    pub fn button(&mut self, x: i32, y: i32, down: bool) -> Option<input::protocol::Reason> {
        let (x, y) = self.at(x, y);
        self.injector.inject(
            Input::Button {
                x,
                y,
                button: Button::Left,
                down,
            },
            Instant::now(),
        )
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        // SAFETY: This is the creating thread and the fixture owns this window.
        unsafe { DestroyWindow(self.window).unwrap() }
    }
}
pub fn pump() -> Vec<Message> {
    let mut msg = MSG::default();
    // SAFETY: Only dispatch initialized messages retrieved on this test thread.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    SEEN.with_borrow_mut(std::mem::take)
}
pub fn snapshot() -> (Option<(i32, i32)>, HWND) {
    let mut p = POINT::default();
    // SAFETY: p is writable and the foreground handle is only compared.
    unsafe {
        let cursor = match GetCursorPos(&mut p) {
            Ok(()) => Some((p.x, p.y)),
            Err(err) if err.code() == E_ACCESSDENIED => {
                eprintln!(
                    "GetCursorPos denied on isolated desktop; physical cursor check requires interactive desktop"
                );
                None
            }
            Err(err) => panic!("GetCursorPos: {err}"),
        };
        (cursor, GetForegroundWindow())
    }
}
#[allow(dead_code)]
pub mod edit;
