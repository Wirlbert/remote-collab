use super::*;

pub(super) struct FramePress {
    pub(super) button: Button,
    window: Win,
    root: Win,
    hit: Hit,
    start: Point,
    initial: Option<Rect>,
    last: Option<Instant>,
    reported: bool,
}

impl Rect {
    fn dragged(mut self, hit: Hit, (dx, dy): Point) -> Self {
        use Edge::*;
        if hit == Hit::Caption {
            self.origin.0 += dx;
            self.origin.1 += dy;
        } else if let Hit::Edge(edge) = hit {
            if matches!(edge, Left | TopLeft | BottomLeft) {
                self.origin.0 += dx;
                self.width -= dx;
            } else if matches!(edge, Right | TopRight | BottomRight) {
                self.width += dx;
            }
            if matches!(edge, Top | TopLeft | TopRight) {
                self.origin.1 += dy;
                self.height -= dy;
            } else if matches!(edge, Bottom | BottomLeft | BottomRight) {
                self.height += dy;
            }
            self.width = self.width.max(1);
            self.height = self.height.max(1);
        }
        self
    }
    // Reapplying a resize beyond a tracking limit leaves the rectangle unchanged.
    // Each requested dimension must have reached its target or moved toward it.
    fn constrained_resize(self, initial: Rect, target: Rect) -> bool {
        let constrained = |start, actual, requested| {
            actual == requested
                || (start < actual && actual < requested)
                || (requested < actual && actual < start)
        };
        constrained(initial.width, self.width, target.width)
            && constrained(initial.height, self.height, target.height)
            && (self.width, self.height) != (target.width, target.height)
    }
    fn keep_visible(&mut self, screen: Rect, caption: i32) {
        let (x, y) = screen.origin;
        let visible = 40.min(self.width).min(screen.width);
        self.origin.0 = self
            .origin
            .0
            .clamp(x + visible - self.width, x + screen.width - visible);
        self.origin.1 = self
            .origin
            .1
            .clamp(y, y + screen.height - caption.clamp(1, screen.height));
    }
}
impl<D: Desktop> Injector<D> {
    fn toggle(&mut self, root: Win) -> Posted {
        let command = if self.desktop.is_zoomed(root) {
            SystemCommand::Restore
        } else {
            SystemCommand::Maximize
        };
        self.desktop.system_command(root, command)
    }
    pub(super) fn begin_frame(
        &mut self,
        window: Win,
        button: Button,
        hit: Hit,
        start: Point,
        now: Instant,
    ) -> Posted {
        self.last_click = None;
        let previous = self.last_caption.take();
        let root = self.desktop.root(window);
        let mut press = FramePress {
            button,
            window,
            root,
            hit,
            start,
            initial: None,
            last: None,
            reported: false,
        };
        if button == Button::Left && self.allowed() {
            if matches!(hit, Hit::VScroll | Hit::HScroll) {
                return self.begin_scroll(window, hit == Hit::VScroll, start, now);
            }
            if hit == Hit::Caption {
                if let Some((w, p, at)) = previous
                    && w == root
                    && let Some((delay, (dx, dy))) = self.desktop.double_click_policy(root)
                    && now.duration_since(at) <= delay
                    && start.0.abs_diff(p.0) <= dx as u32
                    && start.1.abs_diff(p.1) <= dy as u32
                {
                    press.hit = Hit::Ignore;
                    self.frame_press = Some(press);
                    return self.toggle(root);
                }
                self.last_caption = Some((root, start, now));
            }
            if matches!(hit, Hit::Caption | Hit::Edge(_)) && !self.desktop.is_zoomed(root) {
                press.initial = Some(self.desktop.window_rect(root).ok_or(Reason::Nonclient)?);
            }
        }
        self.frame_press = Some(press);
        if matches!(hit, Hit::Unsupported) {
            return Err(Reason::Nonclient);
        }
        Ok(())
    }
    pub(super) fn update_frame(
        &mut self,
        press: &mut FramePress,
        p: Point,
        now: Instant,
        up: bool,
    ) -> Posted {
        if press.button != Button::Left {
            return Ok(());
        }
        let root = press.root;
        self.check(press.window)?;
        if !self.allowed() || self.desktop.root(press.window) != root {
            return Ok(());
        }
        if press.hit == Hit::Caption && p != press.start {
            self.last_caption = None;
        }
        if let Some(initial) = press.initial {
            if p == press.start && press.last.is_none() {
                return Ok(());
            }
            if self.desktop.is_zoomed(root)
                || (!up
                    && press
                        .last
                        .is_some_and(|t| now.duration_since(t) < Duration::from_millis(16)))
            {
                return Ok(());
            }
            press.last = Some(now);
            let target = initial.dragged(press.hit, (p.0 - press.start.0, p.1 - press.start.1));
            let result = self.apply_drag(root, press.hit, initial, target, up);
            if result == Err(Reason::Nonclient) && std::mem::replace(&mut press.reported, true) {
                return Ok(());
            }
            return result;
        }
        if up
            && matches!(
                press.hit,
                Hit::Close | Hit::Minimize | Hit::Maximize | Hit::Menu | Hit::SysMenu
            )
            && self.desktop.window_at(p) == Some(press.window)
            && self.desktop.hit_test(press.window, p) == press.hit
            && self.allowed()
        {
            match press.hit {
                Hit::Menu | Hit::SysMenu => {
                    return self.open_menu(root, press.hit == Hit::SysMenu, press.start);
                }
                Hit::Maximize => return self.toggle(root),
                Hit::Close => return self.desktop.system_command(root, SystemCommand::Close),
                Hit::Minimize => return self.desktop.system_command(root, SystemCommand::Minimize),
                _ => unreachable!(),
            }
        }
        Ok(())
    }
    fn apply_drag(&mut self, root: Win, hit: Hit, initial: Rect, target: Rect, up: bool) -> Posted {
        let before = self.desktop.window_rect(root).ok_or(Reason::NoTarget)?;
        let mut actual = before;
        if before != target && self.allowed() {
            self.desktop
                .set_window_rect(root, target, hit == Hit::Caption)?;
            actual = self.desktop.window_rect(root).ok_or(Reason::NoTarget)?;
        }
        // DefWindowProc may constrain the size. Keep the opposite edges fixed.
        let mut corrected = actual;
        if let Hit::Edge(edge) = hit {
            use Edge::*;
            if matches!(edge, Left | TopLeft | BottomLeft) {
                corrected.origin.0 = initial.origin.0 + initial.width - actual.width;
            }
            if matches!(edge, Top | TopLeft | TopRight) {
                corrected.origin.1 = initial.origin.1 + initial.height - actual.height;
            }
        }
        if up {
            corrected.keep_visible(
                self.desktop.monitor_rect().ok_or(Reason::NoTarget)?,
                self.desktop.caption_height(),
            );
        }
        if corrected != actual && self.allowed() {
            self.desktop.set_window_rect(root, corrected, true)?;
            if self.desktop.window_rect(root) == Some(actual) {
                return Err(Reason::Nonclient);
            }
        } else if before != target
            && before == actual
            && !(matches!(hit, Hit::Edge(_)) && actual.constrained_resize(initial, target))
        {
            return Err(Reason::Nonclient);
        }
        Ok(())
    }
}
