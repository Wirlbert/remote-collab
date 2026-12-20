use super::*;
pub fn edit(f: &Fixture) -> HWND {
    // SAFETY: The parent is a live window owned by this thread and owns the EDIT child.
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("EDIT"),
            w!(""),
            WS_VISIBLE | WS_CHILD,
            0,
            0,
            220,
            100,
            Some(f.window),
            None,
            None,
            None,
        )
        .unwrap()
    }
}
pub fn text(w: HWND) -> String {
    let mut buf = [0; 128];
    // SAFETY: The child is local and the API receives the writable slice capacity.
    let n = unsafe { GetWindowTextW(w, &mut buf) };
    String::from_utf16_lossy(&buf[..n as usize])
}
