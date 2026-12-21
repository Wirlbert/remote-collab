use super::*;
use windows::core::PWSTR;

fn info(menu: HMENU, index: u32) -> Option<(MENUITEMINFOW, String)> {
    let mut text = [0u16; 129];
    let mut data = MENUITEMINFOW {
        cbSize: size_of::<MENUITEMINFOW>() as u32,
        fMask: MIIM_STRING | MIIM_ID | MIIM_STATE | MIIM_SUBMENU | MIIM_FTYPE,
        dwTypeData: PWSTR(text.as_mut_ptr()),
        cch: text.len() as u32,
        ..Default::default()
    };
    // SAFETY: The buffer holds cch UTF-16 units including the terminator for this call.
    unsafe { GetMenuItemInfoW(menu, index, true, &mut data) }.ok()?;
    data.dwTypeData = PWSTR::null();
    Some((
        data,
        String::from_utf16_lossy(&text[..(data.cch as usize).min(128)]),
    ))
}

struct Reader {
    window: HWND,
    system: bool,
    remaining: u32,
}
impl Reader {
    fn popup(&mut self, menu: HMENU, index: u32, depth: u8) -> Vec<MenuItem> {
        let mut items = Vec::new();
        if depth > 4 || self.remaining == 0 || menu.0.is_null() {
            return items;
        }
        // SAFETY: The popup handle and packed index/flag are scalar values. No pointers are sent.
        let count = unsafe {
            if depth != 0 {
                SendMessageTimeoutW(
                    self.window,
                    WM_INITMENUPOPUP,
                    WPARAM(menu.0 as usize),
                    LPARAM(index as isize | ((self.system as isize) << 16)),
                    SMTO_ABORTIFHUNG,
                    200,
                    None,
                );
            }
            GetMenuItemCount(Some(menu)).max(0) as u32
        };
        for n in 0..count {
            if self.remaining == 0 {
                break;
            }
            self.remaining -= 1;
            let Some((data, label)) = info(menu, n) else {
                continue;
            };
            if data.fType.contains(MFT_SEPARATOR) {
                items.push(MenuItem::Separator { separator: true });
                continue;
            }
            if label.trim().is_empty() {
                continue;
            }
            let enabled = data.fState.0 & MFS_DISABLED.0 == 0;
            if !data.hSubMenu.0.is_null() {
                let children = self.popup(data.hSubMenu, n, depth + 1);
                if children
                    .iter()
                    .any(|i| !matches!(i, MenuItem::Separator { .. }))
                {
                    items.push(MenuItem::Submenu {
                        label,
                        enabled,
                        items: children,
                    });
                }
            } else if !(self.system && matches!(data.wID & 0xfff0, SC_MOVE | SC_SIZE)) {
                items.push(MenuItem::Command {
                    label,
                    enabled,
                    checked: data.fState.contains(MFS_CHECKED),
                    id: data.wID,
                });
            }
        }
        items
    }
}

pub(super) fn accelerators(root: Win) -> Vec<MenuItem> {
    let window = hwnd(root);
    // SAFETY: The menu bar is borrowed from the window. The reader rejects null handles.
    let bar = unsafe { GetMenu(window) };
    Reader {
        window,
        system: false,
        remaining: 300,
    }
    .popup(bar, 0, 0)
}

pub(super) fn read(w: Win, system: bool, p: Point) -> Option<Menu> {
    let window = hwnd(w);
    let mut reader = Reader {
        window,
        system,
        remaining: 300,
    };
    let (menu, index, anchor) = if system {
        // SAFETY: FALSE obtains the borrowed system menu without resetting it.
        (unsafe { GetSystemMenu(window, false) }, 0, p)
    } else {
        // SAFETY: The window owns the borrowed menu. Null handles are rejected.
        let bar = unsafe { GetMenu(window) };
        if bar.0.is_null() {
            return None;
        }
        // SAFETY: GetMenuItemCount accepts this borrowed menu handle.
        let count = unsafe { GetMenuItemCount(Some(bar)) }.clamp(0, 300) as u32;
        (0..count).find_map(|index| {
            let mut r = RECT::default();
            // SAFETY: r is a writable screen rectangle valid for this synchronous call.
            unsafe { GetMenuItemRect(Some(window), bar, index, &mut r) }.ok()?;
            if !(r.left..r.right).contains(&p.0) || !(r.top..r.bottom).contains(&p.1) {
                return None;
            }
            let (item, _) = info(bar, index)?;
            (item.fState.0 & MFS_DISABLED.0 == 0).then_some((
                item.hSubMenu,
                index,
                (r.left, r.bottom),
            ))
        })?
    };
    Some(Menu {
        handle: menu.0 as usize,
        anchor,
        items: reader.popup(menu, index, 1),
    })
}
