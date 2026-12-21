use crate::protocol::{Button, Input, Key, Reason, Shortcut};
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

mod combo;
pub use combo::Combo;
mod frame;
mod menu;
use menu::Snapshot;
pub use menu::{Menu, MenuItem, MenuOpen};
mod scroll;
mod windows;
use frame::FramePress;
use scroll::ScrollPress;
pub use scroll::{ScrollBar, ScrollCommand};
pub type Win = usize;
pub type Point = (i32, i32);
pub type Posted = Result<(), Reason>;

pub struct Policy {
    pub block_own_process: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Client,
    Close,
    Minimize,
    Caption,
    Maximize,
    Edge(Edge),
    VScroll,
    HScroll,
    Menu,
    SysMenu,
    Unsupported,
    Ignore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemCommand {
    Close,
    Minimize,
    Maximize,
    Restore,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mouse {
    Move,
    Down(Button),
    Double(Button),
    Up(Button),
    Wheel(i32, i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub origin: Point,
    pub width: i32,
    pub height: i32,
}
impl Rect {
    pub(crate) fn point(&self, x: f64, y: f64) -> Point {
        (
            self.origin.0 + (x * f64::from(self.width - 1)).round() as i32,
            self.origin.1 + (y * f64::from(self.height - 1)).round() as i32,
        )
    }
}

pub trait Desktop {
    fn windows(&self) -> Vec<(Win, String)>;
    fn minimized(&self, w: Win) -> bool;
    fn raise(&mut self, w: Win) -> Posted;
    fn monitor_rect(&self) -> Option<Rect>;
    fn window_rect(&self, w: Win) -> Option<Rect>;
    /// Apply without activating or changing z-order.
    fn set_window_rect(&mut self, w: Win, rect: Rect, move_only: bool) -> Posted;
    fn is_zoomed(&self, w: Win) -> bool;
    fn caption_height(&self) -> i32;
    fn scroll_bar(&self, w: Win, vertical: bool) -> Option<ScrollBar>;
    fn scroll_percent(&self, w: Win, vertical: bool, percent: f64) -> bool;
    fn post_scroll(&mut self, w: Win, vertical: bool, cmd: ScrollCommand) -> Posted;
    fn read_menu(&self, w: Win, system: bool, point: Point) -> Option<Menu>;
    fn menu_command(&mut self, w: Win, system: bool, id: u32) -> Posted;
    fn window_at(&self, p: Point) -> Option<Win>;
    fn root(&self, w: Win) -> Win;
    fn is_window(&self, w: Win) -> bool;
    fn classify(&mut self, w: Win, policy: &Policy) -> Posted;
    fn hit_test(&self, w: Win, p: Point) -> Hit;
    fn double_click_policy(&self, w: Win) -> Option<(Duration, Point)>;
    fn post_mouse(&mut self, w: Win, p: Point, event: Mouse, held: &[Button]) -> Posted;
    fn system_command(&mut self, w: Win, command: SystemCommand) -> Posted;
    fn post_char(&mut self, w: Win, c: char) -> Posted;
    fn post_key(&mut self, w: Win, key: Key, down: bool) -> Posted;
    fn accelerators(&self, root: Win) -> Vec<MenuItem>;
    fn post_combo(&mut self, w: Win, combo: &Combo) -> Posted;
    fn edit_command(&mut self, w: Win, command: Shortcut) -> Posted;
}

#[derive(PartialEq)]
enum SyncState {
    Active,
    Suspended,
    Awaiting(u32),
}

pub struct Injector<D> {
    sync: SyncState,
    desktop: D,
    policy: Policy,
    enabled: Arc<AtomicBool>,
    capture: Option<Win>,
    keyboard: Option<Win>,
    buttons: Vec<Button>,
    keys: Vec<Key>,
    last_click: Option<(Win, Button, Point, Instant)>,
    last_caption: Option<(Win, Point, Instant)>,
    menu: Option<Snapshot>,
    menu_token: u32,
    window_token: u32,
    windows: Vec<Win>,
    pending_menu: Option<MenuOpen>,
    scroll: Option<ScrollPress>,
    frame_press: Option<FramePress>,
    position: Option<Point>,
    accelerators: combo::Cache,
    feedback: Option<crate::protocol::Notice>,
    reports: HashMap<Reason, Instant>,
}

impl<D: Desktop> Injector<D> {
    pub fn new(desktop: D, policy: Policy, enabled: Arc<AtomicBool>) -> Self {
        Self {
            sync: SyncState::Active,
            desktop,
            policy,
            enabled,
            capture: None,
            keyboard: None,
            buttons: vec![],
            keys: vec![],
            last_click: None,
            last_caption: None,
            menu: None,
            menu_token: 0,
            window_token: 0,
            windows: vec![],
            pending_menu: None,
            scroll: None,
            frame_press: None,
            position: None,
            accelerators: Default::default(),
            feedback: None,
            reports: HashMap::new(),
        }
    }
    fn allowed(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }
    fn check(&mut self, w: Win) -> Posted {
        if !self.desktop.is_window(w) {
            return Err(Reason::NoTarget);
        }
        self.desktop.classify(w, &self.policy)
    }
    pub fn suspend(&mut self) {
        self.sync = SyncState::Suspended;
        self.release();
    }

    pub fn await_resync(&mut self, epoch: u32) {
        self.sync = SyncState::Awaiting(epoch);
    }

    pub fn inject(&mut self, input: Input, now: Instant) -> Option<Reason> {
        // Process the barrier even for viewers, so a later grant can take effect.
        if let Input::Resync { epoch } = input {
            if self.sync == SyncState::Awaiting(epoch) {
                self.sync = SyncState::Active;
            }
            return None;
        }
        if self.sync != SyncState::Active || !self.allowed() {
            return None;
        }
        let result = self.dispatch(input, now);
        self.report(result, now)
    }
    fn report(&mut self, result: Posted, now: Instant) -> Option<Reason> {
        let reason = result.err()?;
        if self
            .reports
            .get(&reason)
            .is_some_and(|then| now.duration_since(*then) < Duration::from_secs(3))
        {
            return None;
        }
        self.reports.insert(reason, now);
        Some(reason)
    }
    fn dispatch(&mut self, input: Input, now: Instant) -> Posted {
        match input {
            Input::Presence(_) => Ok(()),
            Input::Windows => self.list_windows(),
            Input::WindowRaise { token, id } => self.raise_window(token, id),
            Input::Menu { token, id } => self.select_menu(token, id),
            Input::Release => {
                self.release();
                Ok(())
            }
            Input::Move { x, y } => self.mouse(x, y, Mouse::Move, now),
            Input::Button { x, y, button, down } => self.mouse(
                x,
                y,
                if down {
                    Mouse::Down(button)
                } else {
                    Mouse::Up(button)
                },
                now,
            ),
            Input::Wheel { x, y, dx, dy } => self.mouse(x, y, Mouse::Wheel(dx, dy), now),
            other => {
                let w = self.keyboard.ok_or(Reason::NoTarget)?;
                self.check(w)?;
                if !self.allowed() {
                    return Ok(());
                }
                match other {
                    Input::Key { code, down } => {
                        self.desktop.post_key(w, code, down)?;
                        self.keys.retain(|k| *k != code);
                        if down {
                            self.keys.push(code)
                        }
                        Ok(())
                    }
                    Input::Text { text } => {
                        for c in text.chars() {
                            if !self.allowed() {
                                break;
                            }
                            self.desktop.post_char(w, c)?;
                        }
                        Ok(())
                    }
                    Input::Combo {
                        code,
                        ctrl,
                        alt,
                        shift,
                    } => self.combo(
                        w,
                        Combo {
                            code,
                            ctrl,
                            alt,
                            shift,
                        },
                        now,
                    ),
                    Input::Shortcut { name } => self.desktop.edit_command(w, name),
                    _ => unreachable!(),
                }
            }
        }
    }
    fn mouse(&mut self, x: f64, y: f64, mut event: Mouse, now: Instant) -> Posted {
        let p = self
            .desktop
            .monitor_rect()
            .ok_or(Reason::NoTarget)?
            .point(x, y);
        if self.position.replace(p) == Some(p) && event == Mouse::Move {
            return Ok(());
        }
        // Wheel messages use screen coordinates even over non-client areas.
        let wheel = matches!(event, Mouse::Wheel(..));
        if !wheel && let Some(mut scroll) = self.scroll.take() {
            let up = event == Mouse::Up(Button::Left);
            let result = if up || event == Mouse::Move {
                self.update_scroll(&mut scroll, p, now, up)
            } else {
                Ok(())
            };
            if !up {
                self.scroll = Some(scroll);
            }
            return result;
        }
        if !wheel && let Some(mut press) = self.frame_press.take() {
            let up = event == Mouse::Up(press.button);
            let result = if up || event == Mouse::Move {
                self.update_frame(&mut press, p, now, up)
            } else {
                Ok(())
            };
            if !up {
                self.frame_press = Some(press);
            }
            return result;
        }
        let w = self
            .capture
            .or_else(|| self.desktop.window_at(p))
            .ok_or(Reason::NoTarget)?;
        self.check(w)?;
        if !wheel && self.capture.is_none() {
            let hit = self.desktop.hit_test(w, p);
            if hit != Hit::Client {
                if let Mouse::Down(b) = event {
                    return self.begin_frame(w, b, hit, p, now);
                }
                return Ok(());
            }
        }
        if !self.allowed() {
            return Ok(());
        }
        match event {
            Mouse::Down(b) => {
                self.last_caption = None;
                if self.buttons.contains(&b) {
                    return Ok(());
                }
                if self.keyboard != Some(w) {
                    self.release_keys();
                    self.keyboard = None;
                }
                let double = self.last_click.is_some_and(|(last, button, pos, at)| {
                    last == w
                        && button == b
                        && self
                            .desktop
                            .double_click_policy(w)
                            .is_some_and(|(delay, (dx, dy))| {
                                now.duration_since(at) <= delay
                                    && p.0.abs_diff(pos.0) <= dx as u32
                                    && p.1.abs_diff(pos.1) <= dy as u32
                            })
                });
                if double {
                    event = Mouse::Double(b)
                }
                self.buttons.push(b);
                if let Err(reason) = self.desktop.post_mouse(w, p, event, &self.buttons) {
                    self.buttons.pop();
                    return Err(reason);
                }
                self.last_click = (!double).then_some((w, b, p, now));
                self.capture = Some(w);
                self.keyboard = Some(w);
                return Ok(());
            }
            Mouse::Up(b) => {
                if !self.buttons.contains(&b) {
                    return Ok(());
                }
                self.buttons.retain(|held| *held != b);
                if self.buttons.is_empty() {
                    self.capture = None
                }
            }
            _ => {}
        }
        self.desktop.post_mouse(w, p, event, &self.buttons)
    }
    fn release_keys(&mut self) {
        if let Some(w) = self.keyboard
            && self.check(w).is_ok()
        {
            for k in self.keys.drain(..) {
                let _ = self.desktop.post_key(w, k, false);
            }
        }
        self.keys.clear();
    }
    pub fn take_feedback(&mut self) -> Option<crate::protocol::Notice> {
        self.feedback.take()
    }
    fn release(&mut self) {
        self.feedback = None;
        self.accelerators.clear();
        self.windows.clear();
        if let (Some(w), Some(p)) = (self.capture.take(), self.position.take())
            && self.check(w).is_ok()
        {
            while let Some(b) = self.buttons.pop() {
                let _ = self.desktop.post_mouse(w, p, Mouse::Up(b), &self.buttons);
            }
        }
        self.buttons.clear();
        self.last_click = None;
        self.menu = None;
        self.pending_menu = None;
        self.end_scroll();
        self.frame_press = None;
        self.last_caption = None;
        self.release_keys();
    }
    /// Cleanup runs even after the authorization flag has been cleared.
    pub fn revoke(&mut self) {
        self.release();
        self.keyboard = None;
    }
}
#[cfg(test)]
mod tests;
