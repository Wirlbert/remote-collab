use crate::control::Control;
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

const REVOKE: &str = "Ctrl+Alt+F12";

pub struct Registration(AppHandle);
impl Registration {
    pub fn register(app: &AppHandle, control: Control) -> Option<Self> {
        let result = app
            .global_shortcut()
            .on_shortcut(REVOKE, move |_, _, event| {
                handle(event.state, || {
                    let _ = control.set(false);
                });
            });
        if let Err(err) = result {
            eprintln!("Cannot register {REVOKE}: {err}");
            return None;
        }
        Some(Self(app.clone()))
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        if let Err(err) = self.0.global_shortcut().unregister(REVOKE) {
            eprintln!("Cannot unregister {REVOKE}: {err}")
        }
    }
}
fn handle(state: ShortcutState, revoke: impl FnOnce()) {
    if state == ShortcutState::Pressed {
        revoke()
    }
}
#[test]
fn only_press_revokes() {
    let _: tauri_plugin_global_shortcut::Shortcut = REVOKE.parse().unwrap();
    let mut calls = 0;
    handle(ShortcutState::Pressed, || calls += 1);
    assert_eq!(calls, 1);
    handle(ShortcutState::Released, || calls += 1);
    assert_eq!(calls, 1);
}
