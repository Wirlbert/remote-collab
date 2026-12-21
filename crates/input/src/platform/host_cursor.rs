use super::*;
use crate::protocol::{Cursor, Notice};
use std::time::Instant;

#[derive(Default)]
pub struct HostCursor {
    sent: Option<(Instant, Cursor)>,
}

fn sample() -> Option<(Rect, Point, bool)> {
    let mut info = CURSORINFO {
        cbSize: size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: The initialized output buffer lives through the call. The cursor
    // handle is borrowed from Windows and is never modified or destroyed.
    unsafe { GetCursorInfo(&mut info) }.ok()?;
    Some((
        primary_rect()?,
        (info.ptScreenPos.x, info.ptScreenPos.y),
        info.flags.0 & CURSOR_SHOWING.0 != 0,
    ))
}

fn position((screen, (x, y), showing): (Rect, Point, bool)) -> Option<Cursor> {
    let (x, y) = (x - screen.origin.0, y - screen.origin.1);
    if !showing || !(0..screen.width).contains(&x) || !(0..screen.height).contains(&y) {
        return None;
    }
    Some(Cursor::Position {
        x: f64::from(x) / f64::from((screen.width - 1).max(1)),
        y: f64::from(y) / f64::from((screen.height - 1).max(1)),
    })
}

fn changed(previous: Cursor, current: Cursor) -> bool {
    match (previous, current) {
        (Cursor::Position { x, y }, Cursor::Position { x: nx, y: ny }) => {
            (x - nx).abs().max((y - ny).abs()) > 1. / 4000.
        }
        _ => previous != current,
    }
}

impl HostCursor {
    pub const INTERVAL: Duration = Duration::from_millis(16);

    pub fn poll(&mut self, suspended: bool) -> Option<Notice> {
        self.poll_with(Instant::now(), suspended, sample)
    }

    fn poll_with(
        &mut self,
        now: Instant,
        suspended: bool,
        read: impl FnOnce() -> Option<(Rect, Point, bool)>,
    ) -> Option<Notice> {
        if suspended {
            self.sent = None;
            return None;
        }
        let current = read().and_then(position).unwrap_or(Cursor::HIDDEN);
        if let Some((at, last)) = self.sent
            && now.duration_since(at) < Duration::from_secs(2)
            && !changed(last, current)
        {
            return None;
        }
        self.sent = Some((now, current));
        Some(Notice::Cursor(current))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect {
        origin: (0, 0),
        width: 8001,
        height: 1081,
    };

    #[test]
    fn only_changes_and_two_second_refreshes() {
        let mut cursor = HostCursor::default();
        let start = Instant::now();
        let mut poll = |ms, x| {
            cursor.poll_with(start + Duration::from_millis(ms), false, || {
                Some((SCREEN, (x, 540), true))
            })
        };
        assert!(matches!(
            poll(0, 0),
            Some(Notice::Cursor(Cursor::Position { x: 0., y: 0.5 }))
        ));
        assert!(poll(16, 1).is_none());
        assert!(poll(32, 2).is_none());
        assert!(poll(48, 3).is_some());
        assert!(poll(2047, 3).is_none());
        assert!(poll(2048, 3).is_some());
        assert!(poll(2064, 3).is_none());
    }

    #[test]
    fn hide_outside_primary_or_when_not_showing_and_pause_during_outage() {
        let mut cursor = HostCursor::default();
        let now = Instant::now();
        let visible = || Some((SCREEN, (8000, 1080), true));
        for hidden in [
            ((8001, 0), true),
            ((-1, 0), true),
            ((0, 1081), true),
            ((100, 100), false),
        ] {
            assert!(matches!(
                cursor.poll_with(now, false, visible),
                Some(Notice::Cursor(Cursor::Position { x: 1., y: 1. }))
            ));
            assert!(matches!(
                cursor.poll_with(now, false, || Some((SCREEN, hidden.0, hidden.1))),
                Some(Notice::Cursor(Cursor::HIDDEN))
            ));
        }
        assert!(cursor.poll_with(now, false, visible).is_some());
        assert!(
            cursor
                .poll_with(now, true, || panic!("sampled during outage"))
                .is_none()
        );
        assert!(cursor.poll_with(now, false, visible).is_some());
    }
}
