use super::*;
use windows::{
    Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
    core::BOOL,
};

unsafe extern "system" fn collect(window: HWND, data: LPARAM) -> BOOL {
    // SAFETY: EnumWindows calls this synchronously with the unique Vec pointer from enumerate.
    unsafe { &mut *(data.0 as *mut Vec<Win>) }.push(window.0 as Win);
    true.into()
}

pub(super) fn enumerate(desktop: &WindowsDesktop) -> Vec<(Win, String)> {
    let Some(screen) = desktop.monitor_rect() else {
        return vec![];
    };
    let mut handles: Vec<Win> = vec![];
    // SAFETY: The vector outlives enumeration and only the callback accesses it during the call.
    if unsafe {
        EnumWindows(
            Some(collect),
            LPARAM((&mut handles as *mut Vec<Win>) as isize),
        )
    }
    .is_err()
    {
        return vec![];
    }
    handles
        .into_iter()
        .filter_map(|w| title(desktop, w, screen).map(|title| (w, title)))
        .collect()
}

fn title(desktop: &WindowsDesktop, w: Win, screen: Rect) -> Option<String> {
    let window = hwnd(w);
    let mut cloaked = 0u32;
    let mut text = [0u16; 257];
    // SAFETY: The handle is borrowed. The cloak flag and UTF-16 buffer are writable for the calls.
    let len = unsafe {
        if !IsWindowVisible(window).as_bool()
            || GetWindow(window, GW_OWNER).is_ok()
            || GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0
        {
            return None;
        }
        DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            size_of::<u32>() as u32,
        )
        .ok()?;
        if cloaked != 0 {
            return None;
        }
        let r = if desktop.minimized(w) {
            let mut p = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            GetWindowPlacement(window, &mut p).ok()?;
            p.rcNormalPosition
        } else {
            let mut r = RECT::default();
            GetWindowRect(window, &mut r).ok()?;
            r
        };
        let (x, y) = screen.origin;
        if r.right <= x || r.bottom <= y || r.left >= x + screen.width || r.top >= y + screen.height
        {
            return None;
        }
        GetWindowTextW(window, &mut text)
    };
    let title = String::from_utf16_lossy(&text[..len as usize]);
    (!title.trim().is_empty()).then_some(title)
}
