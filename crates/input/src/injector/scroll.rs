use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollCommand {
    LineUp,
    LineDown,
    PageUp,
    PageDown,
    Thumb(u16),
    End,
}

#[derive(Clone, Copy)]
pub struct ScrollBar {
    pub rect: Rect,
    pub arrow: i32,
    /// Offsets along the bar, relative to its top or left.
    pub thumb: (i32, i32),
    pub range: (i32, i32),
    pub page: u32,
}

fn axis(vertical: bool, p: Point) -> i32 {
    if vertical { p.1 } else { p.0 }
}

impl ScrollBar {
    fn length(&self, v: bool) -> i32 {
        if v { self.rect.height } else { self.rect.width }
    }
    fn part(&self, v: bool, p: Point) -> Option<ScrollCommand> {
        let r = self.rect;
        if !(r.origin.0..r.origin.0 + r.width).contains(&p.0)
            || !(r.origin.1..r.origin.1 + r.height).contains(&p.1)
        {
            return None;
        }
        let offset = axis(v, p) - axis(v, r.origin);
        Some(if offset < self.arrow {
            ScrollCommand::LineUp
        } else if offset >= self.length(v) - self.arrow {
            ScrollCommand::LineDown
        } else if offset < self.thumb.0 {
            ScrollCommand::PageUp
        } else if offset >= self.thumb.1 {
            ScrollCommand::PageDown
        } else {
            ScrollCommand::Thumb(0)
        })
    }
    fn position(&self, ratio: f64) -> u16 {
        let min = f64::from(self.range.0);
        let max = f64::from(self.range.1) - f64::from(self.page.saturating_sub(1));
        (min + ratio * (max - min).max(0.)).round() as u16
    }
}

pub(super) struct ScrollPress {
    w: Win,
    vertical: bool,
    part: ScrollCommand,
    point: Point,
    grab: i32,
    repeat: Option<Instant>,
    last: Option<Instant>,
}
impl<D: Desktop> Injector<D> {
    pub(super) fn begin_scroll(
        &mut self,
        w: Win,
        vertical: bool,
        p: Point,
        now: Instant,
    ) -> Posted {
        let bar = self
            .desktop
            .scroll_bar(w, vertical)
            .ok_or(Reason::Nonclient)?;
        let part = bar.part(vertical, p).ok_or(Reason::Nonclient)?;
        let grab = axis(vertical, p) - axis(vertical, bar.rect.origin) - bar.thumb.0;
        let repeat = if matches!(part, ScrollCommand::Thumb(_)) {
            None
        } else {
            if !self.allowed() {
                return Ok(());
            }
            self.desktop.post_scroll(w, vertical, part)?;
            Some(now + Duration::from_millis(400))
        };
        self.scroll = Some(ScrollPress {
            w,
            vertical,
            part,
            point: p,
            grab,
            repeat,
            last: None,
        });
        Ok(())
    }
    pub fn next_repeat(&self) -> Option<Instant> {
        self.scroll.as_ref()?.repeat
    }
    pub fn tick(&mut self, now: Instant) -> Option<Reason> {
        if !self.allowed() || self.sync != SyncState::Active || now < self.next_repeat()? {
            return None;
        }
        let mut s = self.scroll.take()?;
        let result = self.check(s.w).and_then(|_| {
            s.repeat = None;
            if self
                .desktop
                .scroll_bar(s.w, s.vertical)
                .and_then(|b| b.part(s.vertical, s.point))
                == Some(s.part)
                && self.allowed()
            {
                self.desktop.post_scroll(s.w, s.vertical, s.part)?;
                s.repeat = Some(now + Duration::from_millis(50));
            }
            Ok(())
        });
        if result.is_ok() {
            self.scroll = Some(s);
        }
        self.report(result, now)
    }
    pub(super) fn update_scroll(
        &mut self,
        s: &mut ScrollPress,
        p: Point,
        now: Instant,
        up: bool,
    ) -> Posted {
        self.check(s.w)?;
        s.point = p;
        let v = s.vertical;
        let result = if matches!(s.part, ScrollCommand::Thumb(_)) {
            if !up
                && s.last
                    .is_some_and(|t| now.duration_since(t) < Duration::from_millis(33))
            {
                return Ok(());
            }
            s.last = Some(now);
            self.drag_thumb(s)
        } else {
            if !up && self.desktop.scroll_bar(s.w, v).and_then(|b| b.part(v, p)) != Some(s.part) {
                s.repeat = None;
            }
            Ok(())
        };
        if up && self.allowed() {
            self.desktop.post_scroll(s.w, v, ScrollCommand::End)?;
        }
        result
    }
    fn drag_thumb(&mut self, s: &ScrollPress) -> Posted {
        let v = s.vertical;
        let bar = self.desktop.scroll_bar(s.w, v).ok_or(Reason::Nonclient)?;
        let travel = bar.length(v) - 2 * bar.arrow - (bar.thumb.1 - bar.thumb.0);
        if travel <= 0 {
            return Ok(());
        }
        let offset = axis(v, s.point) - axis(v, bar.rect.origin) - bar.arrow - s.grab;
        let ratio = (f64::from(offset) / f64::from(travel)).clamp(0., 1.);
        if self.allowed() && !self.desktop.scroll_percent(s.w, v, ratio * 100.) && self.allowed() {
            self.desktop
                .post_scroll(s.w, v, ScrollCommand::Thumb(bar.position(ratio)))?;
        }
        Ok(())
    }
    pub(super) fn end_scroll(&mut self) {
        if let Some(s) = self.scroll.take()
            && self.check(s.w).is_ok()
        {
            let _ = self
                .desktop
                .post_scroll(s.w, s.vertical, ScrollCommand::End);
        }
    }
}
