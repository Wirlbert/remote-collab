#![cfg(windows)]
mod platform;
use input::{
    injector::{Desktop, Hit, MenuItem},
    platform::WindowsDesktop,
};
use platform::*;
use windows::{
    Win32::{Foundation::RECT, UI::WindowsAndMessaging::*},
    core::{PCWSTR, w},
};

#[test]
fn menu_snapshot_and_command_without_native_popup() {
    Fixture::run_with_style(false, WS_OVERLAPPEDWINDOW, check);
}

fn check(mut f: Fixture) {
    let desktop = WindowsDesktop::on_injection_thread();
    let before = snapshot();
    let mut r = RECT::default();
    // SAFETY: All menus are created here, transferred to the fixture window, and use static strings.
    unsafe {
        let bar = CreateMenu().unwrap();
        let file = CreatePopupMenu().unwrap();
        let sub = CreatePopupMenu().unwrap();
        AppendMenuW(sub, MF_STRING | MF_CHECKED, 102, w!("文件")).unwrap();
        AppendMenuW(file, MF_STRING, 100, w!("儲存\tCtrl+S")).unwrap();
        AppendMenuW(file, MF_STRING | MF_GRAYED, 101, w!("停用")).unwrap();
        AppendMenuW(file, MF_SEPARATOR, 0, PCWSTR::null()).unwrap();
        AppendMenuW(file, MF_POPUP, sub.0 as usize, w!("最近")).unwrap();
        AppendMenuW(bar, MF_POPUP, file.0 as usize, w!("檔案")).unwrap();
        SetMenu(f.window, Some(bar)).unwrap();
        DrawMenuBar(f.window).unwrap();
        GetMenuItemRect(Some(f.window), bar, 0, &mut r).unwrap();
    }
    pump();
    for down in [true, false] {
        assert_eq!(f.button(r.left + 4, r.top + 4, down), None);
    }
    let menu = f.injector.take_menu().unwrap();
    assert_eq!((menu.x, menu.y), f.at(r.left, r.bottom));
    assert!(matches!(&menu.items[..],[
 MenuItem::Command{label,id:100,enabled:true,checked:false},
 MenuItem::Command{id:101,enabled:false,..}, MenuItem::Separator{separator:true},
 MenuItem::Submenu{items,..}] if label=="儲存\tCtrl+S" && matches!(items[..],[MenuItem::Command{id:102,checked:true,..}])));
    assert_eq!(snapshot(), before);
    f.injector.select_menu(menu.token, 100).unwrap();
    assert!(pump().contains(&(WM_COMMAND, 100, 0, 0)));
    let w = f.window.0 as usize;
    let (x, y) = (100..160)
        .find_map(|y| {
            (100..160)
                .find(|&x| desktop.hit_test(w, (x, y)) == Hit::SysMenu)
                .map(|x| (x, y))
        })
        .unwrap();
    for down in [true, false] {
        assert_eq!(f.button(x, y, down), None);
    }
    let system = f.injector.take_menu().unwrap();
    assert_eq!((system.x, system.y), f.at(x, y));
    assert!(
        system
            .items
            .iter()
            .any(|i| matches!(i, MenuItem::Command { id: SC_CLOSE, .. }))
    );
    assert!(!system.items.iter().any(|i| matches!(
        i,
        MenuItem::Command {
            id: SC_MOVE | SC_SIZE,
            ..
        }
    )));
    assert_eq!(snapshot(), before);
}
