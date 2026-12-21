use super::*;
use Button::Left;
struct Fake {
    hit: Hit,
    hit_tests: std::cell::Cell<usize>,
    blocked: Option<Reason>,
    double: bool,
    mouse: Vec<(Win, Mouse, Vec<Button>)>,
    keys: Vec<(Win, Key, bool)>,
    commands: Vec<(Win, Hit)>,
}
impl Desktop for Fake {
    fn monitor_rect(&self) -> Option<Rect> {
        Some(Rect {
            origin: (0, 0),
            width: 101,
            height: 101,
        })
    }
    fn window_at(&self, p: Point) -> Option<Win> {
        Some(if p.0 < 50 { 1 } else { 2 })
    }
    fn root(&self, _: Win) -> Win {
        3
    }
    fn is_window(&self, _: Win) -> bool {
        true
    }
    fn classify(&mut self, _: Win, _: &Policy) -> Posted {
        self.blocked.map_or(Ok(()), Err)
    }
    fn hit_test(&self, _: Win, _: Point) -> Hit {
        self.hit_tests.set(self.hit_tests.get() + 1);
        self.hit
    }
    fn double_click_policy(&self, _: Win) -> Option<(Duration, Point)> {
        self.double.then_some((Duration::from_millis(500), (4, 4)))
    }
    fn post_mouse(&mut self, w: Win, _: Point, event: Mouse, held: &[Button]) -> Posted {
        self.mouse.push((w, event, held.to_vec()));
        Ok(())
    }
    fn system_command(&mut self, w: Win, h: Hit) -> Posted {
        self.commands.push((w, h));
        Ok(())
    }
    fn post_char(&mut self, _: Win, _: char) -> Posted {
        Ok(())
    }
    fn post_key(&mut self, w: Win, k: Key, down: bool) -> Posted {
        self.keys.push((w, k, down));
        Ok(())
    }
    fn edit_command(&mut self, _: Win, _: Shortcut) -> Posted {
        Ok(())
    }
}
fn fixture() -> Injector<Fake> {
    Injector::new(
        Fake {
            hit: Hit::Client,
            hit_tests: Default::default(),
            blocked: None,
            double: true,
            mouse: vec![],
            keys: vec![],
            commands: vec![],
        },
        Policy {
            block_own_process: true,
        },
        Arc::new(AtomicBool::new(true)),
    )
}
fn button(x: f64, down: bool) -> Input {
    Input::Button {
        x,
        y: 0.,
        button: Left,
        down,
    }
}
fn key() -> Input {
    Input::Key {
        code: Key::Enter,
        down: true,
    }
}
fn wheel() -> Input {
    Input::Wheel {
        x: 1.,
        y: 0.,
        dx: 120,
        dy: -240,
    }
}
#[test]
fn wheel_over_scrollbar_skips_hit_test() {
    let now = Instant::now();
    for hit in [Hit::Ignore, Hit::Unsupported] {
        let mut i = fixture();
        i.desktop.hit = hit;
        assert_eq!(i.inject(wheel(), now), None);
        assert_eq!(i.desktop.hit_tests.get(), 0);
        assert_eq!(i.desktop.mouse, [(2, Mouse::Wheel(120, -240), vec![])]);
    }
}
#[test]
fn wheel_is_blocked_for_elevated_windows() {
    let mut i = fixture();
    i.desktop.blocked = Some(Reason::Elevated);
    assert_eq!(i.inject(wheel(), Instant::now()), Some(Reason::Elevated));
    assert!(i.desktop.mouse.is_empty());
}
#[test]
fn wheel_respects_capture_and_bypasses_pending_frame_press() {
    let mut i = fixture();
    let now = Instant::now();
    i.inject(button(0., true), now);
    i.inject(wheel(), now);
    assert_eq!(i.desktop.mouse[1], (1, Mouse::Wheel(120, -240), vec![Left]));
    i.inject(button(0., false), now);
    i.desktop.hit = Hit::Caption;
    i.inject(button(0., true), now);
    assert_eq!(i.inject(wheel(), now), None);
    assert_eq!(i.desktop.mouse[3], (2, Mouse::Wheel(120, -240), vec![]));
}
#[test]
fn drag_keys_and_revoke() {
    let mut i = fixture();
    let now = Instant::now();
    i.enabled.store(false, Ordering::Release);
    i.inject(button(0., true), now);
    assert!(i.desktop.mouse.is_empty());
    i.enabled.store(true, Ordering::Release);
    i.inject(button(0., true), now);
    for _ in 0..2 {
        i.inject(Input::Move { x: 1., y: 1. }, now);
    }
    i.inject(key(), now);
    i.enabled.store(false, Ordering::Release);
    i.revoke();
    assert_eq!(
        i.desktop.mouse,
        [
            (1, Mouse::Down(Left), vec![Left]),
            (1, Mouse::Move, vec![Left]),
            (1, Mouse::Up(Left), vec![])
        ]
    );
    assert_eq!(
        i.desktop.keys,
        [(1, Key::Enter, true), (1, Key::Enter, false)]
    );
    i.enabled.store(true, Ordering::Release);
    assert_eq!(i.inject(key(), now), Some(Reason::NoTarget));
    i.inject(button(1., true), now);
    i.inject(key(), now);
    i.inject(Input::Release, now);
    assert_eq!(i.desktop.keys.last(), Some(&(2, Key::Enter, false)));
    assert_eq!(i.capture, None);
}
#[test]
fn double_click_conditions() {
    let now = Instant::now();
    for (x, elapsed, style, double) in [
        (0.04, 500, true, true),
        (0.05, 500, true, false),
        (0., 501, true, false),
        (0., 0, false, false),
        (1., 0, true, false),
    ] {
        let mut i = fixture();
        i.desktop.double = style;
        i.inject(button(0., true), now);
        i.inject(button(0., false), now);
        i.inject(button(x, true), now + Duration::from_millis(elapsed));
        assert_eq!(i.desktop.mouse[2].1 == Mouse::Double(Left), double);
    }
}
#[test]
fn scrollbar_click_reports_nonclient_without_posting_mouse_messages() {
    let mut i = fixture();
    i.desktop.hit = Hit::Unsupported;
    let now = Instant::now();
    assert_eq!(i.inject(button(0., true), now), Some(Reason::Nonclient));
    assert_eq!(i.inject(button(0., false), now), None);
    assert!(i.desktop.mouse.is_empty());
    assert!(i.desktop.commands.is_empty());
}
#[test]
fn frame_actions() {
    let now = Instant::now();
    for hit in [Hit::Close, Hit::Minimize] {
        let mut i = fixture();
        i.desktop.hit = hit;
        i.inject(button(0., true), now);
        assert!(i.desktop.commands.is_empty());
        i.inject(button(0., false), now);
        assert_eq!(i.desktop.commands, [(3, hit)]);
        assert!(i.desktop.mouse.is_empty());
    }
    let mut i = fixture();
    i.desktop.hit = Hit::Caption;
    assert_eq!(i.inject(button(0., true), now), None);
    assert_eq!(i.inject(Input::Move { x: 0.04, y: 0. }, now), None);
    assert_eq!(
        i.inject(Input::Move { x: 0.05, y: 0. }, now),
        Some(Reason::Nonclient)
    );
    i.inject(button(0.05, false), now);
    i.desktop.hit = Hit::Unsupported;
    assert_eq!(
        i.inject(button(0., true), now + Duration::from_secs(3)),
        Some(Reason::Nonclient)
    );
    assert!(i.desktop.mouse.is_empty());
}
#[test]
fn denied_targets_are_throttled_independently() {
    let mut i = fixture();
    let now = Instant::now();
    for r in [Reason::OwnWindow, Reason::Elevated, Reason::Uwp] {
        i.desktop.blocked = Some(r);
        assert_eq!(i.inject(button(0., true), now), Some(r));
        assert_eq!(
            i.inject(button(0., true), now + Duration::from_secs(2)),
            None
        );
        assert_eq!(
            i.inject(button(0., true), now + Duration::from_secs(3)),
            Some(r)
        );
    }
    assert!(i.desktop.mouse.is_empty());
}

#[test]
fn suspend_releases_held_input_without_revoking() {
    let mut i = fixture();
    let now = Instant::now();
    i.inject(button(0., true), now);
    i.inject(key(), now);
    i.suspend();
    assert!(i.allowed());
    assert_eq!(i.desktop.mouse.last(), Some(&(1, Mouse::Up(Left), vec![])));
    assert_eq!(i.desktop.keys.last(), Some(&(1, Key::Enter, false)));
    assert_eq!(i.capture, None);
}
#[test]
fn only_matching_resync_after_resume_opens_the_gate() {
    let mut i = fixture();
    let now = Instant::now();
    i.suspend();
    i.inject(Input::Resync { epoch: 7 }, now);
    i.inject(button(0., true), now);
    i.await_resync(7);
    for event in [
        button(1., true),
        key(),
        wheel(),
        Input::Release,
        Input::Resync { epoch: 6 },
        button(0., true),
    ] {
        assert_eq!(i.inject(event, now), None);
    }
    assert!(i.desktop.mouse.is_empty() && i.desktop.keys.is_empty());
    i.inject(Input::Resync { epoch: 7 }, now);
    i.inject(button(0., true), now);
    assert_eq!(i.desktop.mouse.len(), 1);
}
#[test]
fn subsequent_suspension_invalidates_a_late_marker_even_when_viewing() {
    let mut i = fixture();
    let now = Instant::now();
    i.suspend();
    i.await_resync(1);
    i.suspend();
    i.inject(Input::Resync { epoch: 1 }, now);
    i.inject(wheel(), now);
    assert!(i.desktop.mouse.is_empty());
    i.enabled.store(false, Ordering::Release);
    i.await_resync(2);
    i.inject(Input::Resync { epoch: 2 }, now);
    i.inject(wheel(), now);
    assert!(i.desktop.mouse.is_empty());
    i.enabled.store(true, Ordering::Release);
    i.inject(wheel(), now);
    assert_eq!(i.desktop.mouse.len(), 1);
}
