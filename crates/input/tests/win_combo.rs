#![cfg(windows)]
mod platform;
use input::protocol::{Input, Notice};
use platform::*;
use std::time::Instant;
use windows::{
    Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    core::w,
};

#[test]
fn background_menu_close_and_paired_keys() {
    Fixture::run_with_style(false, WS_OVERLAPPEDWINDOW, |mut f| {
        let before = snapshot();
        assert_ne!(before.1, f.window);
        // SAFETY: The fixture owns the window and takes ownership of the attached menus.
        unsafe {
            let bar = CreateMenu().unwrap();
            let file = CreatePopupMenu().unwrap();
            AppendMenuW(file, MF_STRING, 100, w!("儲存\tCtrl+S")).unwrap();
            AppendMenuW(bar, MF_POPUP, file.0 as usize, w!("檔案")).unwrap();
            SetMenu(f.window, Some(bar)).unwrap();
            DrawMenuBar(f.window).unwrap();
        }
        for down in [true, false] {
            assert_eq!(f.button(200, 260, down), None);
        }
        pump();
        let mut send = |code: &str, alt: bool, unverified: bool| {
            assert_eq!(
                f.injector.inject(
                    Input::Combo {
                        code: code.into(),
                        ctrl: !alt,
                        alt,
                        shift: false
                    },
                    Instant::now()
                ),
                None
            );
            assert_eq!(
                matches!(f.injector.take_feedback(), Some(Notice::ComboUnverified)),
                unverified
            );
            let messages = pump();
            assert_eq!(snapshot(), before);
            assert!(!messages.iter().any(|m| m.0 == WM_ACTIVATE));
            messages
        };
        assert!(send("KeyS", false, false).contains(&(WM_COMMAND, 100, 0, 0)));
        assert!(send("F4", true, false).contains(&(WM_SYSCOMMAND, SC_CLOSE as usize, 0, 0)));
        for (alt, modifier, down, up) in [
            (false, VK_CONTROL, WM_KEYDOWN, WM_KEYUP),
            (true, VK_MENU, WM_SYSKEYDOWN, WM_SYSKEYUP),
        ] {
            let keys: Vec<_> = send("KeyK", alt, true)
                .into_iter()
                .filter(|m| m.0 == down || m.0 == up)
                .map(|(msg, vk, _, hi)| {
                    assert_eq!(hi & (1 << 13) != 0, alt);
                    (msg, VIRTUAL_KEY(vk as u16))
                })
                .collect();
            assert_eq!(
                keys,
                [(down, modifier), (down, VK_K), (up, VK_K), (up, modifier)]
            );
        }
    })
}
