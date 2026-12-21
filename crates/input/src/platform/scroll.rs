use super::*;
use windows::Win32::{System::Com::*, UI::Accessibility::*};

pub(super) fn bar(w: Win, vertical: bool) -> Option<ScrollBar> {
    let mut bar = SCROLLBARINFO {
        cbSize: size_of::<SCROLLBARINFO>() as u32,
        ..Default::default()
    };
    let mut info = SCROLLINFO {
        cbSize: size_of::<SCROLLINFO>() as u32,
        fMask: SIF_RANGE | SIF_PAGE,
        ..Default::default()
    };
    // SAFETY: Both outputs have their documented size and remain writable for the calls.
    unsafe {
        GetScrollBarInfo(
            hwnd(w),
            if vertical {
                OBJID_VSCROLL
            } else {
                OBJID_HSCROLL
            },
            &mut bar,
        )
        .ok()?;
        GetScrollInfo(hwnd(w), if vertical { SB_VERT } else { SB_HORZ }, &mut info).ok()?;
    }
    let r = bar.rcScrollBar;
    Some(ScrollBar {
        rect: Rect {
            origin: (r.left, r.top),
            width: r.right - r.left,
            height: r.bottom - r.top,
        },
        arrow: bar.dxyLineButton,
        thumb: (bar.xyThumbTop, bar.xyThumbBottom),
        range: (info.nMin, info.nMax),
        page: info.nPage,
    })
}
pub(super) fn send(w: Win, v: bool, cmd: ScrollCommand) -> Posted {
    // Horizontal and vertical line/page codes have the same numeric values.
    let (code, pos) = match cmd {
        ScrollCommand::LineUp => (SB_LINEUP, 0),
        ScrollCommand::LineDown => (SB_LINEDOWN, 0),
        ScrollCommand::PageUp => (SB_PAGEUP, 0),
        ScrollCommand::PageDown => (SB_PAGEDOWN, 0),
        ScrollCommand::Thumb(pos) => (SB_THUMBPOSITION, pos),
        ScrollCommand::End => (SB_ENDSCROLL, 0),
    };
    post(
        w,
        if v { WM_VSCROLL } else { WM_HSCROLL },
        code.0 as usize | (usize::from(pos) << 16),
        0,
    )
}

pub(super) struct Automation(Option<IUIAutomation2>);
impl Automation {
    pub(super) fn new() -> Option<Self> {
        // SAFETY: Initialize on this injection thread, balancing even S_FALSE in Drop.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .ok()?;
        let mut guard = Self(None);
        // SAFETY: COM is initialized and the interface is retained only on this thread.
        unsafe {
            let client: IUIAutomation2 =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
            client.SetConnectionTimeout(200).ok()?;
            client.SetTransactionTimeout(200).ok()?;
            guard.0 = Some(client);
        }
        Some(guard)
    }
    pub(super) fn set(&self, w: Win, v: bool, percent: f64) -> windows::core::Result<()> {
        // SAFETY: Live COM client on its initializing thread. -1 leaves the other axis alone.
        unsafe {
            let element = self.0.as_ref().unwrap().ElementFromHandle(hwnd(w))?;
            let pattern: IUIAutomationScrollPattern =
                element.GetCurrentPatternAs(UIA_ScrollPatternId)?;
            if v {
                pattern.SetScrollPercent(-1., percent)
            } else {
                pattern.SetScrollPercent(percent, -1.)
            }
        }
    }
}
impl Drop for Automation {
    fn drop(&mut self) {
        self.0.take();
        // SAFETY: Drop the interface before balancing this thread's successful initialization.
        unsafe { CoUninitialize() }
    }
}
