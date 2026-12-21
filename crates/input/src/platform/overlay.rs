use super::*;
use crate::protocol::Cursor;
use std::{
    sync::mpsc::{Receiver, RecvTimeoutError},
    thread,
    time::Instant,
};
use windows::{
    Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
    core::{Result, w},
};

mod paint;

const INTERVAL: Duration = Duration::from_millis(8);
const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Motion {
    pending: Option<(f64, f64)>,
    last_move: Option<Instant>,
    expires: Option<Instant>,
}

impl Motion {
    fn update(&mut self, cursor: Cursor, now: Instant) {
        match cursor {
            Cursor::Position { x, y } => {
                self.pending = Some((x, y));
                self.expires = Some(now + TIMEOUT);
            }
            Cursor::Hidden { .. } => {
                self.pending = None;
                self.expires = Some(now);
            }
        }
    }

    fn due(&mut self, now: Instant) -> Option<Cursor> {
        if self.expires.is_some_and(|at| now >= at) {
            self.expires = None;
            self.pending = None;
            return Some(Cursor::HIDDEN);
        }
        if self
            .last_move
            .is_some_and(|at| now.duration_since(at) < INTERVAL)
        {
            return None;
        }
        let (x, y) = self.pending.take()?;
        self.last_move = Some(now);
        Some(Cursor::Position { x, y })
    }
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    // SAFETY: Forward the original arguments provided by Windows.
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

struct Window {
    hwnd: HWND,
    dpi: u32,
    name: String,
}

impl Window {
    fn new(name: String) -> Result<Self> {
        let class = w!("RemoteCollabPeerCursor");
        // SAFETY: This thread owns the window. Class name and default procedure
        // are static, and the popup is created hidden with no owned children.
        unsafe {
            let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = RegisterClassW(&WNDCLASSW {
                lpszClassName: class,
                lpfnWndProc: Some(procedure),
                ..Default::default()
            });
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOPMOST,
                class,
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )?;
            let window = Self {
                hwnd,
                dpi: 0,
                name: paint::label(&name),
            };
            // Fail closed: dropping the still-hidden window is the only fallback.
            SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)?;
            let mut affinity = 0;
            GetWindowDisplayAffinity(hwnd, &mut affinity)?;
            if affinity != WDA_EXCLUDEFROMCAPTURE.0 {
                return Err(windows::Win32::Foundation::E_FAIL.into());
            }
            Ok(window)
        }
    }

    fn hide(&self) {
        // SAFETY: Called on the owning thread before destruction.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    fn show(&mut self, x: f64, y: f64) -> Result<()> {
        let Some(screen) = primary_rect() else {
            self.hide();
            return Ok(());
        };
        let (x, y) = screen.point(x, y);
        // SAFETY: The monitor handle is only queried, both output slots are live.
        let dpi = unsafe {
            let primary = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
            let (mut dx, mut dy) = (0, 0);
            GetDpiForMonitor(primary, MDT_EFFECTIVE_DPI, &mut dx, &mut dy)?;
            dx
        };
        if dpi != self.dpi {
            paint::draw(self.hwnd, &self.name, dpi)?;
            self.dpi = dpi;
        }
        // SAFETY: The owned popup is already excluded from capture. No activation or resize.
        unsafe {
            SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        }
    }

    fn run(&mut self, rx: Receiver<Cursor>) -> Result<()> {
        let mut motion = Motion::default();
        loop {
            // SAFETY: Dispatch only messages removed from this thread's queue.
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT || msg.message == WM_CLOSE {
                        return Ok(());
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            let now = Instant::now();
            let mut wait = Duration::from_millis(50);
            if let Some(expiry) = motion.expires {
                wait = wait.min(expiry.saturating_duration_since(now));
            }
            if motion.pending.is_some()
                && let Some(last) = motion.last_move
            {
                wait = wait.min((last + INTERVAL).saturating_duration_since(now));
            }
            match rx.recv_timeout(wait) {
                Ok(cursor) => motion.update(cursor, Instant::now()),
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
                Err(RecvTimeoutError::Timeout) => {}
            }
            match motion.due(Instant::now()) {
                Some(Cursor::Position { x, y }) => self.show(x, y)?,
                Some(Cursor::Hidden { .. }) => self.hide(),
                None => {}
            }
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.hide();
        // SAFETY: The window never leaves its creating thread and has a single owner.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// Dropping the sender stops the message pump and destroys its window.
pub fn spawn_peer_cursor(name: String, rx: Receiver<Cursor>) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        if let Err(e) = Window::new(name).and_then(|mut w| w.run(rx)) {
            eprintln!("Guest cursor disabled: {e}");
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movement_coalesces_and_hidden_cancels_queued_positions() {
        let now = Instant::now();
        let screen = Rect {
            origin: (0, 0),
            width: 1920,
            height: 1080,
        };
        assert_eq!(screen.point(1., 1.), (1919, 1079));
        assert_eq!(screen.point(0.5, 0.5), (960, 540));
        let mut motion = Motion::default();
        let p = Cursor::Position { x: 0., y: 1. };
        let next = Cursor::Position { x: 1., y: 0. };
        motion.update(p, now);
        assert_eq!(motion.due(now), Some(p));
        motion.update(p, now);
        motion.update(next, now);
        assert_eq!(motion.due(now + INTERVAL - Duration::from_millis(1)), None);
        assert_eq!(motion.due(now + INTERVAL), Some(next));
        motion.update(p, now + INTERVAL);
        motion.update(Cursor::HIDDEN, now + INTERVAL);
        assert_eq!(motion.due(now + INTERVAL), Some(Cursor::HIDDEN));
        assert_eq!(motion.due(now + INTERVAL * 2), None);
        motion.update(p, now + TIMEOUT);
        assert_eq!(motion.due(now + TIMEOUT), Some(p));
        assert_eq!(motion.due(now + TIMEOUT * 2), Some(Cursor::HIDDEN));
    }

    #[test]
    fn overlay_is_excluded_and_does_not_activate() {
        // SAFETY: Read-only foreground query, no ownership transfer.
        let before = unsafe { GetForegroundWindow() };
        let mut window = Window::new("測試".into()).unwrap();
        window.show(0.25, 0.5).unwrap();
        // SAFETY: The window is live on this thread and the output slots are writable.
        unsafe {
            let style = WINDOW_EX_STYLE(GetWindowLongPtrW(window.hwnd, GWL_EXSTYLE) as u32);
            assert!(style.contains(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST
            ));
            let mut affinity = 0;
            GetWindowDisplayAffinity(window.hwnd, &mut affinity).unwrap();
            assert_eq!(affinity, WDA_EXCLUDEFROMCAPTURE.0);
            assert!(IsWindowVisible(window.hwnd).as_bool());
            assert_eq!(before, GetForegroundWindow());
            window.hide();
            assert!(!IsWindowVisible(window.hwnd).as_bool());
        }
    }
}
