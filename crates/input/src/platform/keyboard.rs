use super::*;
use windows::Win32::UI::{Controls::EM_SETSEL, Input::KeyboardAndMouse::*};

pub(super) fn class_name(w: Win) -> String {
    let mut buf = [0; 256];
    // SAFETY: The slice supplies the exact capacity of the class name buffer.
    let len = unsafe { GetClassNameW(hwnd(w), &mut buf) };
    String::from_utf16_lossy(&buf[..len as usize])
}
fn send_key(w: Win, vk: VIRTUAL_KEY, extended: bool, down: bool) -> Posted {
    // SAFETY: Both inputs are documented numeric key mapping values.
    let scan = unsafe { MapVirtualKeyW(vk.0.into(), MAPVK_VK_TO_VSC) };
    let bits =
        1 | ((scan & 255) << 16) | (u32::from(extended) << 24) | if down { 0 } else { 3 << 30 };
    post(
        w,
        if down { WM_KEYDOWN } else { WM_KEYUP },
        vk.0.into(),
        bits as isize,
    )
}
pub(super) fn key(w: Win, key: Key, down: bool) -> Posted {
    use Key::*;
    let (vk, ext) = match key {
        ArrowUp => (VK_UP, true),
        ArrowDown => (VK_DOWN, true),
        ArrowLeft => (VK_LEFT, true),
        ArrowRight => (VK_RIGHT, true),
        Enter => (VK_RETURN, false),
        NumpadEnter => (VK_RETURN, true),
        Backspace => (VK_BACK, false),
        Delete => (VK_DELETE, true),
        Tab => (VK_TAB, false),
        Escape => (VK_ESCAPE, false),
        Home => (VK_HOME, true),
        End => (VK_END, true),
        PageUp => (VK_PRIOR, true),
        PageDown => (VK_NEXT, true),
        Insert => (VK_INSERT, true),
        F1 => (VK_F1, false),
        F2 => (VK_F2, false),
        F3 => (VK_F3, false),
        F4 => (VK_F4, false),
        F5 => (VK_F5, false),
        F6 => (VK_F6, false),
        F7 => (VK_F7, false),
        F8 => (VK_F8, false),
        F9 => (VK_F9, false),
        F10 => (VK_F10, false),
        F11 => (VK_F11, false),
        F12 => (VK_F12, false),
    };
    send_key(w, vk, ext, down)
}
pub(super) fn edit(w: Win, command: Shortcut) -> Posted {
    let (msg, letter) = match command {
        Shortcut::Copy => (WM_COPY, VK_C),
        Shortcut::Cut => (WM_CUT, VK_X),
        Shortcut::Paste => (WM_PASTE, VK_V),
        Shortcut::SelectAll => (EM_SETSEL, VK_A),
        Shortcut::Undo => (WM_UNDO, VK_Z),
    };
    let class = class_name(w).to_ascii_lowercase();
    if class == "edit" || class.starts_with("richedit") {
        return post(w, msg, 0, if msg == EM_SETSEL { -1 } else { 0 });
    }
    send_key(w, VK_CONTROL, false, true)?;
    let letter_result =
        send_key(w, letter, false, true).and_then(|_| send_key(w, letter, false, false));
    letter_result.and(send_key(w, VK_CONTROL, false, false))
}
