use crate::{
    injector::*,
    protocol::{Button, Key, Reason, Shortcut},
};
use std::time::Duration;
use windows::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
    Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
        MonitorFromPoint, MonitorFromWindow, ScreenToClient,
    },
    System::SystemServices::{MK_LBUTTON, MK_MBUTTON, MK_RBUTTON},
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, GetSystemMetricsForDpi,
            SetThreadDpiAwarenessContext,
        },
        Input::KeyboardAndMouse::GetDoubleClickTime,
        WindowsAndMessaging::*,
    },
};

mod classify;
mod host_cursor;
mod keyboard;
mod menu;
mod overlay;
mod scroll;
mod window_list;
pub use host_cursor::HostCursor;
pub use overlay::spawn_peer_cursor;

fn primary_rect() -> Option<Rect> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: info is initialized with the documented size and writable for the call.
    unsafe {
        let screen = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        if !GetMonitorInfoW(screen, &mut info).as_bool() {
            return None;
        }
    }
    let r = info.rcMonitor;
    Some(Rect {
        origin: (r.left, r.top),
        width: r.right - r.left,
        height: r.bottom - r.top,
    })
}

pub struct WindowsDesktop {
    targets: classify::Targets,
    automation: Option<scroll::Automation>,
}

fn hwnd(w: Win) -> HWND {
    HWND(w as *mut _)
}
fn packed((x, y): Point) -> isize {
    (x as u16 as isize) | ((y as u16 as isize) << 16)
}

fn below_overlay(mut window: HWND, point: POINT) -> Option<HWND> {
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    // Bound both walks in case another thread rearranges or destroys windows.
    // SAFETY: Handles are borrowed. All output buffers are local, and each
    // child search gets a fresh copy of the original screen point.
    unsafe {
        for _ in 0..4096 {
            window = GetWindow(window, GW_HWNDNEXT).ok()?;
            let style = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32);
            let mut r = RECT::default();
            let mut cloaked = 0u32;
            if !IsWindowVisible(window).as_bool()
                || style.contains(WS_EX_TRANSPARENT | WS_EX_LAYERED)
                || GetWindowRect(window, &mut r).is_err()
                || !(r.left..r.right).contains(&point.x)
                || !(r.top..r.bottom).contains(&point.y)
                || DwmGetWindowAttribute(
                    window,
                    DWMWA_CLOAKED,
                    (&mut cloaked as *mut u32).cast(),
                    size_of::<u32>() as u32,
                )
                .is_err()
                || cloaked != 0
            {
                continue;
            }
            for _ in 0..128 {
                let mut client = point;
                ScreenToClient(window, &mut client).ok().ok()?;
                let child = ChildWindowFromPointEx(
                    window,
                    client,
                    CWP_SKIPINVISIBLE | CWP_SKIPDISABLED | CWP_SKIPTRANSPARENT,
                );
                if child.is_invalid() || child == window {
                    return Some(window);
                }
                window = child;
            }
            return None;
        }
    }
    None
}

fn decode_hit(hit: u32) -> Hit {
    match hit {
        HTCLIENT => Hit::Client,
        HTCLOSE => Hit::Close,
        HTMINBUTTON => Hit::Minimize,
        HTCAPTION => Hit::Caption,
        HTLEFT => Hit::Edge(Edge::Left),
        HTRIGHT => Hit::Edge(Edge::Right),
        HTTOP => Hit::Edge(Edge::Top),
        HTBOTTOM => Hit::Edge(Edge::Bottom),
        HTTOPLEFT => Hit::Edge(Edge::TopLeft),
        HTTOPRIGHT => Hit::Edge(Edge::TopRight),
        HTBOTTOMLEFT => Hit::Edge(Edge::BottomLeft),
        HTBOTTOMRIGHT => Hit::Edge(Edge::BottomRight),
        HTMAXBUTTON => Hit::Maximize,
        HTVSCROLL => Hit::VScroll,
        HTHSCROLL => Hit::HScroll,
        HTMENU => Hit::Menu,
        HTSYSMENU => Hit::SysMenu,
        HTNOWHERE | 0xffff_ffff | 0xffff_fffe => Hit::Ignore,
        _ => Hit::Unsupported,
    }
}

#[test]
fn frame_hits() {
    for (code, hit) in [
        (HTVSCROLL, Hit::VScroll),
        (HTHSCROLL, Hit::HScroll),
        (HTMENU, Hit::Menu),
        (HTSYSMENU, Hit::SysMenu),
        (HTHELP, Hit::Unsupported),
        (HTBORDER, Hit::Unsupported),
    ] {
        assert_eq!(decode_hit(code), hit);
    }
    assert_eq!(decode_hit(HTNOWHERE), Hit::Ignore);
}

fn post(w: Win, msg: u32, wp: usize, lp: isize) -> Posted {
    if w == 0 {
        return Err(Reason::NoTarget);
    }
    // SAFETY: Only scalar message payloads are queued. No borrowed pointers cross threads.
    unsafe { PostMessageW(Some(hwnd(w)), msg, WPARAM(wp), LPARAM(lp)) }.map_err(|err| {
        if err.code() == windows::Win32::Foundation::E_ACCESSDENIED {
            Reason::Elevated
        } else {
            Reason::NoTarget
        }
    })
}

// SC_MAXIMIZE activates the target. Preserve Windows' normal placement before
// setting WS_MAXIMIZE so a native restore can recover the original rectangle.
fn maximize_without_activation(window: HWND) -> Posted {
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    // SAFETY: Both output buffers are initialized and live through the synchronous queries.
    unsafe {
        GetWindowPlacement(window, &mut placement).map_err(|_| Reason::NoTarget)?;
        if placement.showCmd == SW_SHOWMAXIMIZED.0 as u32 {
            return Ok(());
        }
        let screen = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        if !GetMonitorInfoW(screen, &mut monitor).as_bool() {
            return Err(Reason::Nonclient);
        }
    }
    let r = monitor.rcWork;
    // SAFETY: Only scalar style bits, metrics and coordinates are passed. NOZORDER
    // ignores the insert-after handle and NOACTIVATE keeps the host's focus.
    unsafe {
        let style = WINDOW_STYLE(GetWindowLongW(window, GWL_STYLE) as u32);
        if !style.contains(WS_MAXIMIZEBOX) || style.0 & (WS_MINIMIZE | WS_CHILD).0 != 0 {
            return Err(Reason::Nonclient);
        }
        // A maximized resizable frame extends beyond the work area on each side.
        let (dx, dy) = if style.contains(WS_THICKFRAME) {
            let dpi = GetDpiForWindow(window);
            let pad = GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
            (
                GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + pad,
                GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + pad,
            )
        } else {
            (0, 0)
        };
        if SetWindowLongW(window, GWL_STYLE, (style | WS_MAXIMIZE).0 as i32) == 0 {
            return Err(Reason::Nonclient);
        }
        if SetWindowPos(
            window,
            None,
            r.left - dx,
            r.top - dy,
            r.right - r.left + 2 * dx,
            r.bottom - r.top + 2 * dy,
            SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
        )
        .is_err()
            || !IsZoomed(window).as_bool()
        {
            let current = GetWindowLongW(window, GWL_STYLE);
            SetWindowLongW(window, GWL_STYLE, current & !(WS_MAXIMIZE.0 as i32));
            return Err(Reason::Nonclient);
        }
    }
    Ok(())
}
impl WindowsDesktop {
    pub fn on_injection_thread() -> Self {
        // SAFETY: This sets the DPI context only on the calling injection thread.
        if unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }
            .0
            .is_null()
        {
            eprintln!("Unable to set per-monitor DPI context on input thread");
        }
        Self {
            targets: classify::Targets::default(),
            automation: scroll::Automation::new(),
        }
    }
}
impl Desktop for WindowsDesktop {
    fn windows(&self) -> Vec<(Win, String)> {
        window_list::enumerate(self)
    }
    fn minimized(&self, w: Win) -> bool {
        // SAFETY: This read-only query accepts an opaque window handle.
        unsafe { IsIconic(hwnd(w)) }.as_bool()
    }
    fn raise(&mut self, w: Win) -> Posted {
        // SAFETY: Only change stacking order. Neither the window nor its owner is activated.
        unsafe {
            SetWindowPos(
                hwnd(w),
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            )
        }
        .map_err(|_| Reason::NoTarget)
    }
    fn monitor_rect(&self) -> Option<Rect> {
        primary_rect()
    }
    fn window_rect(&self, w: Win) -> Option<Rect> {
        let mut r = RECT::default();
        // SAFETY: The output rectangle remains writable for this synchronous query.
        unsafe { GetWindowRect(hwnd(w), &mut r) }.ok()?;
        Some(Rect {
            origin: (r.left, r.top),
            width: r.right - r.left,
            height: r.bottom - r.top,
        })
    }
    fn set_window_rect(&mut self, w: Win, r: Rect, move_only: bool) -> Posted {
        let mut flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER;
        if move_only {
            flags |= SWP_NOSIZE;
        }
        // SAFETY: Only scalar coordinates are passed. NOZORDER ignores the insert-after handle.
        unsafe {
            SetWindowPos(
                hwnd(w),
                None,
                r.origin.0,
                r.origin.1,
                r.width,
                r.height,
                flags,
            )
        }
        .map_err(|_| Reason::Nonclient)
    }
    fn is_zoomed(&self, w: Win) -> bool {
        // SAFETY: This read-only query validates the opaque window handle.
        unsafe { IsZoomed(hwnd(w)) }.as_bool()
    }
    fn caption_height(&self) -> i32 {
        // SAFETY: This metric is returned by value.
        unsafe { GetSystemMetrics(SM_CYCAPTION) }
    }
    fn scroll_bar(&self, w: Win, vertical: bool) -> Option<ScrollBar> {
        scroll::bar(w, vertical)
    }
    fn scroll_percent(&self, w: Win, vertical: bool, percent: f64) -> bool {
        self.automation
            .as_ref()
            .is_some_and(|a| a.set(w, vertical, percent).is_ok())
    }
    fn post_scroll(&mut self, w: Win, vertical: bool, cmd: ScrollCommand) -> Posted {
        scroll::send(w, vertical, cmd)
    }
    fn read_menu(&self, w: Win, system: bool, point: Point) -> Option<Menu> {
        menu::read(w, system, point)
    }
    fn menu_command(&mut self, w: Win, system: bool, id: u32) -> Posted {
        if system {
            match id & 0xfff0 {
                SC_MAXIMIZE => self.system_command(w, SystemCommand::Maximize),
                SC_RESTORE => self.system_command(w, SystemCommand::Restore),
                _ => post(w, WM_SYSCOMMAND, id as usize, 0),
            }
        } else {
            post(w, WM_COMMAND, id as u16 as usize, 0)
        }
    }
    fn window_at(&self, (x, y): Point) -> Option<Win> {
        // SAFETY: The point is passed by value. A null result is not a valid target.
        let w = unsafe { WindowFromPoint(POINT { x, y }) };
        if w.is_invalid() {
            return None;
        }
        if keyboard::class_name(w.0 as Win) == "RemoteCollabPeerCursor" {
            return below_overlay(w, POINT { x, y }).map(|target| target.0 as Win);
        }
        Some(w.0 as Win)
    }
    fn root(&self, w: Win) -> Win {
        // SAFETY: Win32 validates this opaque window handle.
        unsafe { GetAncestor(hwnd(w), GA_ROOT) }.0 as Win
    }
    fn is_window(&self, w: Win) -> bool {
        // SAFETY: This query accepts stale window handles.
        unsafe { IsWindow(Some(hwnd(w))) }.as_bool()
    }
    fn classify(&mut self, w: Win, policy: &Policy) -> Posted {
        self.targets.check(self.root(w), w, policy)
    }
    fn hit_test(&self, w: Win, p: Point) -> Hit {
        let mut hit = 0;
        // SAFETY: WM_NCHITTEST takes packed coordinates; hit lives until this synchronous call returns.
        let result = unsafe {
            SendMessageTimeoutW(
                hwnd(w),
                WM_NCHITTEST,
                WPARAM(0),
                LPARAM(packed(p)),
                SMTO_ABORTIFHUNG,
                100,
                Some(&mut hit),
            )
        };
        if result.0 == 0 {
            return Hit::Client;
        }
        decode_hit(hit as u32)
    }
    fn double_click_policy(&self, w: Win) -> Option<(Duration, Point)> {
        // SAFETY: Class style and system metric queries return values, not borrowed memory.
        unsafe {
            if GetClassLongPtrW(hwnd(w), GCL_STYLE) & CS_DBLCLKS.0 as usize == 0 {
                return None;
            }
            Some((
                Duration::from_millis(GetDoubleClickTime().into()),
                (
                    GetSystemMetrics(SM_CXDOUBLECLK),
                    GetSystemMetrics(SM_CYDOUBLECLK),
                ),
            ))
        }
    }
    fn post_mouse(&mut self, w: Win, p: Point, event: Mouse, held: &[Button]) -> Posted {
        use Button::*;
        let flags = held.iter().fold(0, |flags, b| {
            flags
                | match b {
                    Left => MK_LBUTTON,
                    Middle => MK_MBUTTON,
                    Right => MK_RBUTTON,
                }
                .0 as usize
        });
        let msg = match event {
            Mouse::Wheel(dx, dy) => {
                for (msg, delta) in [(WM_MOUSEWHEEL, dy), (WM_MOUSEHWHEEL, dx)] {
                    if delta != 0 {
                        post(w, msg, flags | ((delta as u16 as usize) << 16), packed(p))?
                    }
                }
                return Ok(());
            }
            Mouse::Move => WM_MOUSEMOVE,
            Mouse::Down(Left) => WM_LBUTTONDOWN,
            Mouse::Down(Middle) => WM_MBUTTONDOWN,
            Mouse::Down(Right) => WM_RBUTTONDOWN,
            Mouse::Double(Left) => WM_LBUTTONDBLCLK,
            Mouse::Double(Middle) => WM_MBUTTONDBLCLK,
            Mouse::Double(Right) => WM_RBUTTONDBLCLK,
            Mouse::Up(Left) => WM_LBUTTONUP,
            Mouse::Up(Middle) => WM_MBUTTONUP,
            Mouse::Up(Right) => WM_RBUTTONUP,
        };
        let mut client = POINT { x: p.0, y: p.1 };
        // SAFETY: client is a writable stack point containing physical screen coordinates.
        if !unsafe { ScreenToClient(hwnd(w), &mut client) }.as_bool() {
            return Err(Reason::NoTarget);
        }
        post(w, msg, flags, packed((client.x, client.y)))
    }
    fn system_command(&mut self, w: Win, command: SystemCommand) -> Posted {
        let command = match command {
            SystemCommand::Close => SC_CLOSE,
            SystemCommand::Minimize => SC_MINIMIZE,
            SystemCommand::Maximize => return maximize_without_activation(hwnd(w)),
            SystemCommand::Restore => {
                if !self.is_window(w) {
                    return Err(Reason::NoTarget);
                }
                // SAFETY: The handle is validated by Windows. ShowWindow returns previous visibility.
                unsafe {
                    let _ = ShowWindow(hwnd(w), SW_SHOWNOACTIVATE);
                }
                return if self.is_zoomed(w) {
                    Err(Reason::Nonclient)
                } else {
                    Ok(())
                };
            }
        };
        post(w, WM_SYSCOMMAND, command as usize, 0)
    }
    fn post_char(&mut self, w: Win, c: char) -> Posted {
        let c = if c == '\n' { '\r' } else { c };
        for unit in c.encode_utf16(&mut [0; 2]) {
            post(w, WM_CHAR, usize::from(*unit), 1)?;
        }
        Ok(())
    }
    fn post_key(&mut self, w: Win, key: Key, down: bool) -> Posted {
        keyboard::key(w, key, down)
    }
    fn accelerators(&self, root: Win) -> Vec<MenuItem> {
        menu::accelerators(root)
    }
    fn post_combo(&mut self, w: Win, combo: &Combo) -> Posted {
        keyboard::combo(w, combo)
    }
    fn edit_command(&mut self, w: Win, cmd: Shortcut) -> Posted {
        keyboard::edit(w, cmd)
    }
}
