use super::*;
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(untagged)]
pub enum MenuItem {
    Separator {
        separator: bool,
    },
    Command {
        label: String,
        id: u32,
        enabled: bool,
        checked: bool,
    },
    Submenu {
        label: String,
        enabled: bool,
        items: Vec<MenuItem>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Menu {
    pub handle: usize,
    pub anchor: Point,
    pub items: Vec<MenuItem>,
}
#[derive(Clone, Debug, serde::Serialize)]
pub struct MenuOpen {
    pub token: u32,
    pub x: f64,
    pub y: f64,
    pub items: Vec<MenuItem>,
}
pub(super) struct Snapshot {
    root: Win,
    system: bool,
    point: Point,
    menu: Menu,
    ids: HashSet<u32>,
}

fn collect(items: &[MenuItem], ids: &mut HashSet<u32>) {
    for item in items {
        match item {
            MenuItem::Command {
                id, enabled: true, ..
            } => {
                ids.insert(*id);
            }
            MenuItem::Submenu {
                items,
                enabled: true,
                ..
            } => collect(items, ids),
            _ => {}
        }
    }
}
impl<D: Desktop> Injector<D> {
    pub(super) fn open_menu(&mut self, root: Win, system: bool, point: Point) -> Posted {
        self.menu = None;
        self.pending_menu = None;
        let menu = self
            .desktop
            .read_menu(root, system, point)
            .ok_or(Reason::Menu)?;
        if menu
            .items
            .iter()
            .all(|item| matches!(item, MenuItem::Separator { .. }))
        {
            return Err(Reason::Menu);
        }
        if !self.allowed() {
            return Ok(());
        }
        let screen = self.desktop.monitor_rect().ok_or(Reason::NoTarget)?;
        let fraction = |n: i32, origin: i32, length: i32| {
            (f64::from(n - origin) / f64::from((length - 1).max(1))).clamp(0., 1.)
        };
        self.menu_token = self.menu_token.wrapping_add(1);
        self.pending_menu = Some(MenuOpen {
            token: self.menu_token,
            x: fraction(menu.anchor.0, screen.origin.0, screen.width),
            y: fraction(menu.anchor.1, screen.origin.1, screen.height),
            items: menu.items.clone(),
        });
        let mut ids = HashSet::new();
        collect(&menu.items, &mut ids);
        self.menu = Some(Snapshot {
            root,
            system,
            point,
            menu,
            ids,
        });
        Ok(())
    }
    pub fn take_menu(&mut self) -> Option<MenuOpen> {
        self.pending_menu.take()
    }

    pub fn select_menu(&mut self, token: u32, id: u32) -> Posted {
        if token != self.menu_token || !self.allowed() || self.sync != SyncState::Active {
            return Err(Reason::NoTarget);
        }
        let snapshot = self.menu.take().ok_or(Reason::NoTarget)?;
        self.pending_menu = None;
        let w = snapshot.root;
        if !snapshot.ids.contains(&id)
            || self.check(w).is_err()
            || self
                .desktop
                .read_menu(w, snapshot.system, snapshot.point)
                .as_ref()
                != Some(&snapshot.menu)
            || self.check(w).is_err()
            || !self.allowed()
        {
            return Err(Reason::NoTarget);
        }
        self.desktop.menu_command(w, snapshot.system, id)
    }
}
