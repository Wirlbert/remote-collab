use std::{fs, path::Path};
fn scan(dir: &Path) {
    for file in fs::read_dir(dir).unwrap() {
        let path = file.unwrap().path();
        if path.is_dir() {
            scan(&path)
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let src = fs::read_to_string(&path).unwrap();
            for banned in [
                "SendInput",
                "mouse_event",
                "keybd_event",
                "SetCursorPos",
                "SetForegroundWindow",
                "SetFocus",
                "SetActiveWindow",
                "BringWindowToTop",
                "AttachThreadInput",
                "SwitchToThisWindow",
            ] {
                assert!(
                    !src.contains(banned),
                    "{} contains {banned}",
                    path.display()
                );
            }
        }
    }
}
#[test]
fn forbidden_apis() {
    scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"))
}
