use input::{
    injector::{Desktop, Injector, Policy},
    platform::WindowsDesktop,
    protocol::{Button, Input},
};
use std::{
    cell::RefCell,
    sync::{Arc, atomic::AtomicBool},
    time::Instant,
};
use windows::{
    Win32::{Foundation::*, System::StationsAndDesktops::*, UI::WindowsAndMessaging::*},
    core::{HSTRING, Owned, PCWSTR, w},
};

pub type Message = (u32, usize, i32, i32);
thread_local! {static SEEN:RefCell<Vec<Message>>=const{RefCell::new(Vec::new())};}
unsafe extern "system" fn procedure(w: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // A background desktop may hide activation from GetForegroundWindow.
    // Observe the target's own notifications without changing default handling.
    if msg == WM_ACTIVATE && wp.0 as u16 != WA_INACTIVE as u16 {
        SEEN.with_borrow_mut(|v| v.push((msg, wp.0, 0, 0)));
    }
    if msg == WM_GETMINMAXINFO {
        // SAFETY: Windows supplies a writable MINMAXINFO for the duration of this message.
        unsafe {
            (*(lp.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: 220, y: 150 };
        }
        return LRESULT(0);
    }
    if matches!(
        msg,
        WM_KEYDOWN
            | WM_KEYUP
            | WM_SYSKEYDOWN
            | WM_SYSKEYUP
            | WM_COMMAND
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_MOUSEMOVE
            | WM_MOUSEWHEEL
            | WM_MOUSEHWHEEL
    ) || (msg == WM_SYSCOMMAND && wp.0 == SC_CLOSE as usize)
    {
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
    pub fn run(block_own_process: bool, test: fn(Self)) {
        Self::run_with_style(block_own_process, WS_POPUP, test)
    }
    pub fn run_with_style(block_own_process: bool, style: WINDOW_STYLE, test: fn(Self)) {
        // SAFETY: Static class name and callback remain valid throughout the test.
        unsafe {
            let atom = RegisterClassW(&WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: Some(procedure),
                lpszClassName: w!("RemoteCollabInputTest"),
                ..Default::default()
            });
            assert_ne!(atom, 0);
        }
        let before = snapshot();
        if let Some(f) = Self::try_new(block_own_process, style) {
            test(f);
        } else {
            // Never inject through a covering window. Run the same Win32 test on
            // a private desktop without switching the user's visible desktop.
            let name = HSTRING::from(format!("RemoteCollabInputTest-{}", std::process::id()));
            let access = DESKTOP_CREATEWINDOW.0
                | DESKTOP_CREATEMENU.0
                | DESKTOP_READOBJECTS.0
                | DESKTOP_WRITEOBJECTS.0;
            // SAFETY: The name lives through creation. The owner outlives the joined thread.
            let private = unsafe {
                Owned::new(
                    CreateDesktopW(
                        &name,
                        PCWSTR::null(),
                        None,
                        DESKTOP_CONTROL_FLAGS::default(),
                        access,
                        None,
                    )
                    .unwrap(),
                )
            };
            let handle = private.0 as usize;
            std::thread::spawn(move || {
                // SAFETY: The desktop is live and this fresh thread owns no windows or hooks.
                unsafe { SetThreadDesktop(HDESK(handle as *mut _)).unwrap() };
                test(
                    Self::try_new(block_own_process, style)
                        .expect("fixture obscured on private desktop"),
                );
            })
            .join()
            .unwrap();
        }
        assert_eq!(snapshot(), before);
    }
    fn try_new(block_own_process: bool, style: WINDOW_STYLE) -> Option<Self> {
        let desktop = WindowsDesktop::on_injection_thread();
        let r = desktop.monitor_rect().unwrap();
        // SAFETY: The registered class and callback remain live until the test exits.
        let window = unsafe {
            let w = CreateWindowExW(
                WS_EX_TOPMOST
                    | if style == WS_POPUP {
                        WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW
                    } else {
                        WINDOW_EX_STYLE::default()
                    },
                w!("RemoteCollabInputTest"),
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
        if desktop.window_at((120, 130)) != Some(window.0 as usize) {
            eprintln!("Fixture obscured at (120, 130)");
            // SAFETY: This thread owns the window and has not passed it to the test.
            unsafe { DestroyWindow(window).unwrap() };
            return None;
        }
        Some(Self {
            injector: Injector::new(
                desktop,
                Policy { block_own_process },
                Arc::new(AtomicBool::new(true)),
            ),
            window,
            width: f64::from(r.width - 1),
            height: f64::from(r.height - 1),
        })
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
