use super::*;
use crate::protocol::{Notice, WindowItem};

impl<D: Desktop> Injector<D> {
    pub(super) fn list_windows(&mut self) -> Posted {
        self.windows.clear();
        self.window_token = self.window_token.wrapping_add(1);
        let mut items = Vec::new();
        for (w, title) in self.desktop.windows() {
            if !self.allowed() {
                return Ok(());
            }
            if self.check(w).is_err() {
                continue;
            }
            items.push(WindowItem {
                id: items.len() as u32,
                title: title.chars().take(128).collect(),
            });
            self.windows.push(w);
            if items.len() == 50 {
                break;
            }
        }
        self.feedback = Some(Notice::Windows {
            token: self.window_token,
            items,
        });
        Ok(())
    }

    pub(super) fn raise_window(&mut self, token: u32, id: u32) -> Posted {
        if token != self.window_token {
            return Err(Reason::NoTarget);
        }
        let w = *self.windows.get(id as usize).ok_or(Reason::NoTarget)?;
        self.check(w).map_err(|_| Reason::NoTarget)?;
        if self.desktop.minimized(w) {
            self.desktop
                .system_command(w, SystemCommand::Restore)
                .map_err(|_| Reason::NoTarget)?;
            if self.desktop.minimized(w) {
                return Err(Reason::NoTarget);
            }
        }
        if !self.allowed() {
            return Ok(());
        }
        self.desktop.raise(w)?;
        self.release_keys();
        self.keyboard = Some(w);
        self.windows.clear();
        Ok(())
    }
}
