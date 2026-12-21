use super::*;
use Button::Left;
struct Fake {
    minimized: bool,
    raised: Vec<Win>,
    combos: Vec<(Win, Combo)>,
    hit: Hit,
    menu_items: Vec<MenuItem>,
    selected: Vec<(Win, bool, u32)>,
    scrolls: Vec<(bool, ScrollCommand)>,
    thumb: (i32, i32),
    uia: bool,
    percents: std::cell::RefCell<Vec<f64>>,
    hit_tests: std::cell::Cell<usize>,
    blocked: Option<Reason>,
    double: bool,
    mouse: Vec<(Win, Mouse, Vec<Button>)>,
    keys: Vec<(Win, Key, bool)>,
    commands: Vec<(Win, SystemCommand)>,
    rect: Rect,
    zoomed: bool,
    moves: Vec<Rect>,
    refuses: bool,
    width_limits: Option<(i32, i32)>,
}
impl Desktop for Fake {
    fn windows(&self) -> Vec<(Win, String)> {
        (2..60).map(|w| (w, "字".repeat(130))).collect()
    }
    fn minimized(&self, _: Win) -> bool {
        self.minimized
    }
    fn raise(&mut self, w: Win) -> Posted {
        assert!(!self.minimized);
        self.raised.push(w);
        Ok(())
    }
    fn monitor_rect(&self) -> Option<Rect> {
        Some(Rect {
            origin: (0, 0),
            width: 1001,
            height: 1001,
        })
    }
    fn window_rect(&self, _: Win) -> Option<Rect> {
        Some(self.rect)
    }
    fn set_window_rect(&mut self, w: Win, r: Rect, _: bool) -> Posted {
        assert_eq!(w, 3);
        self.moves.push(r);
        if !self.refuses {
            self.rect = r;
            if let Some((min, max)) = self.width_limits {
                self.rect.width = r.width.clamp(min, max);
            }
        }
        Ok(())
    }
    fn is_zoomed(&self, _: Win) -> bool {
        self.zoomed
    }
    fn caption_height(&self) -> i32 {
        24
    }
    fn scroll_bar(&self, _: Win, v: bool) -> Option<ScrollBar> {
        Some(ScrollBar {
            rect: Rect {
                origin: (0, 0),
                width: if v { 20 } else { 120 },
                height: if v { 120 } else { 20 },
            },
            arrow: 10,
            thumb: self.thumb,
            range: (0, 199),
            page: 20,
        })
    }
    fn scroll_percent(&self, _: Win, _: bool, percent: f64) -> bool {
        self.percents.borrow_mut().push(percent);
        self.uia
    }
    fn post_scroll(&mut self, _: Win, v: bool, cmd: ScrollCommand) -> Posted {
        self.scrolls.push((v, cmd));
        Ok(())
    }
    fn read_menu(&self, _: Win, _: bool, point: Point) -> Option<Menu> {
        Some(Menu {
            handle: 123,
            anchor: point,
            items: self.menu_items.clone(),
        })
    }
    fn menu_command(&mut self, w: Win, system: bool, id: u32) -> Posted {
        self.selected.push((w, system, id));
        Ok(())
    }
    fn window_at(&self, p: Point) -> Option<Win> {
        Some(if p.0 < 500 { 1 } else { 2 })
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
    fn system_command(&mut self, w: Win, h: SystemCommand) -> Posted {
        if h == SystemCommand::Restore {
            self.minimized = false;
        }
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
    fn accelerators(&self, root: Win) -> Vec<MenuItem> {
        assert_eq!(root, 3);
        self.menu_items.clone()
    }
    fn post_combo(&mut self, w: Win, c: &Combo) -> Posted {
        self.combos.push((w, c.clone()));
        Ok(())
    }
    fn edit_command(&mut self, _: Win, _: Shortcut) -> Posted {
        Ok(())
    }
}
fn fixture() -> Injector<Fake> {
    Injector::new(
        Fake {
            minimized: false,
            raised: vec![],
            combos: vec![],
            hit: Hit::Client,
            menu_items: vec![],
            selected: vec![],
            scrolls: vec![],
            thumb: (10, 30),
            uia: true,
            percents: Default::default(),
            hit_tests: Default::default(),
            blocked: None,
            double: true,
            mouse: vec![],
            keys: vec![],
            commands: vec![],
            rect: Rect {
                origin: (100, 100),
                width: 400,
                height: 300,
            },
            zoomed: false,
            moves: vec![],
            refuses: false,
            width_limits: None,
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
        (0.004, 500, true, true),
        (0.005, 500, true, false),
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
fn unsupported_frame_click_reports_nonclient_without_posting_mouse_messages() {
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
    for (hit, cmd, zoomed) in [
        (Hit::Close, SystemCommand::Close, false),
        (Hit::Minimize, SystemCommand::Minimize, false),
        (Hit::Maximize, SystemCommand::Maximize, false),
        (Hit::Maximize, SystemCommand::Restore, true),
    ] {
        let mut i = fixture();
        i.desktop.hit = hit;
        i.desktop.zoomed = zoomed;
        i.inject(button(0., true), now);
        assert!(i.desktop.commands.is_empty());
        i.inject(button(0., false), now);
        assert_eq!(i.desktop.commands, [(3, cmd)]);
        assert!(i.desktop.mouse.is_empty());
    }
}
fn frame_button(x: f64, y: f64, down: bool) -> Input {
    Input::Button {
        x,
        y,
        button: Left,
        down,
    }
}
#[test]
fn caption_throttles_and_flushes_last_position() {
    let mut i = fixture();
    let t = Instant::now();
    i.desktop.hit = Hit::Caption;
    i.inject(button(0., true), t);
    for n in 1..4 {
        i.inject(
            Input::Move {
                x: 0.01 * n as f64,
                y: 0.,
            },
            t + Duration::from_millis(n),
        );
    }
    assert_eq!(i.desktop.moves.len(), 1);
    i.inject(frame_button(0.2, 0.2, false), t + Duration::from_millis(5));
    assert_eq!(i.desktop.moves.len(), 2);
    assert_eq!(i.desktop.rect.origin, (300, 300));
}
#[test]
fn resize_anchors_opposite_corner_and_caption_stays_reachable() {
    let mut i = fixture();
    let t = Instant::now();
    i.desktop.hit = Hit::Edge(Edge::TopLeft);
    i.inject(button(0., true), t);
    i.inject(frame_button(0.1, 0.1, false), t);
    assert_eq!(
        i.desktop.rect,
        Rect {
            origin: (200, 200),
            width: 300,
            height: 200
        }
    );
    i.desktop.hit = Hit::Caption;
    i.inject(frame_button(0., 0.3, true), t);
    i.inject(button(1., false), t);
    assert_eq!(i.desktop.rect.origin, (961, 0));
}
#[test]
fn zoomed_or_revoked_drag_does_nothing() {
    for zoomed in [true, false] {
        let mut i = fixture();
        let t = Instant::now();
        i.desktop.hit = Hit::Caption;
        i.desktop.zoomed = zoomed;
        i.inject(button(0., true), t);
        if !zoomed {
            i.revoke();
        }
        i.inject(button(0.2, false), t);
        assert!(i.desktop.moves.is_empty());
    }
}
#[test]
fn double_caption_toggles_without_dragging() {
    let mut i = fixture();
    let t = Instant::now();
    i.desktop.hit = Hit::Caption;
    for down in [true, false, true] {
        i.inject(button(0., down), t);
    }
    i.inject(button(0.2, false), t);
    assert_eq!(i.desktop.commands, [(3, SystemCommand::Maximize)]);
    assert!(i.desktop.moves.is_empty());
}
#[test]
fn resize_at_limit_does_not_report_refusal_on_release() {
    for (limit, end) in [(220, 0.1), (500, 0.9)] {
        let mut i = fixture();
        let t = Instant::now();
        i.desktop.hit = Hit::Edge(Edge::Right);
        i.desktop.width_limits = Some((220, 500));
        i.inject(button(0.4, true), t);
        assert_eq!(i.inject(Input::Move { x: end, y: 0. }, t), None);
        assert_eq!(i.desktop.rect.width, limit);
        assert_eq!(i.inject(button(end, false), t), None);
        assert_eq!(i.desktop.rect.width, limit);
    }
}
#[test]
fn refused_resize_still_reports_nonclient() {
    let mut i = fixture();
    let t = Instant::now();
    i.desktop.hit = Hit::Edge(Edge::Right);
    i.desktop.refuses = true;
    i.inject(button(0.4, true), t);
    assert_eq!(i.inject(button(0.1, false), t), Some(Reason::Nonclient));
}
#[test]
fn refused_drag_reports_only_once() {
    let mut i = fixture();
    let t = Instant::now();
    i.desktop.hit = Hit::Caption;
    i.desktop.refuses = true;
    i.inject(button(0., true), t);
    assert_eq!(
        i.inject(Input::Move { x: 0.2, y: 0. }, t),
        Some(Reason::Nonclient)
    );
    assert_eq!(
        i.inject(button(0.3, false), t + Duration::from_secs(4)),
        None
    );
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

#[test]
fn arrow_click_hold_leave_and_revoke() {
    let mut i = fixture();
    i.desktop.hit = Hit::VScroll;
    let t = Instant::now();
    let arrow = |down| frame_button(0.01, 0.115, down);
    i.inject(arrow(true), t);
    i.inject(arrow(false), t);
    assert_eq!(
        i.desktop.scrolls,
        [(true, ScrollCommand::LineDown), (true, ScrollCommand::End)]
    );
    i.desktop.scrolls.clear();
    i.inject(arrow(true), t);
    for ms in 0..=1000 {
        i.tick(t + Duration::from_millis(ms));
    }
    assert_eq!(i.desktop.scrolls, [(true, ScrollCommand::LineDown); 14]);
    i.inject(
        Input::Move { x: 0.2, y: 0.115 },
        t + Duration::from_millis(1010),
    );
    assert_eq!(i.next_repeat(), None);
    i.revoke();
    assert_eq!(i.desktop.scrolls.last(), Some(&(true, ScrollCommand::End)));
}
#[test]
fn track_stops_repeating_when_thumb_arrives() {
    let mut i = fixture();
    i.desktop.hit = Hit::HScroll;
    let t = Instant::now();
    i.inject(button(0.08, true), t);
    i.desktop.thumb = (70, 90);
    i.tick(t + Duration::from_millis(400));
    assert_eq!(i.next_repeat(), None);
    assert_eq!(i.desktop.scrolls, [(false, ScrollCommand::PageDown)]);
}
#[test]
fn thumb_prefers_uia_and_falls_back_to_page_adjusted_position() {
    for uia in [true, false] {
        let mut i = fixture();
        i.desktop.hit = Hit::VScroll;
        i.desktop.uia = uia;
        let t = Instant::now();
        i.inject(frame_button(0., 0.02, true), t);
        i.inject(Input::Move { x: 0., y: 0.06 }, t);
        i.inject(Input::Move { x: 0., y: 0.07 }, t);
        i.inject(frame_button(0., 0.06, false), t);
        assert_eq!(*i.desktop.percents.borrow(), [50., 50.]);
        assert_eq!(i.desktop.scrolls.pop(), Some((true, ScrollCommand::End)));
        if uia {
            assert!(i.desktop.scrolls.is_empty());
        } else {
            assert_eq!(i.desktop.scrolls, [(true, ScrollCommand::Thumb(90)); 2]);
        }
    }
}

fn menu_fixture() -> Injector<Fake> {
    let mut i = fixture();
    i.desktop.menu_items = vec![
        MenuItem::Command {
            label: "Save".into(),
            enabled: true,
            checked: false,
            id: 100,
        },
        MenuItem::Command {
            label: "Disabled".into(),
            enabled: false,
            checked: false,
            id: 101,
        },
    ];
    i
}
#[test]
fn menu_rejects_stale_disabled_missing_and_changed_commands() {
    for id in [101, 102, 100] {
        let mut i = menu_fixture();
        i.open_menu(3, false, (0, 0)).unwrap();
        let old = i.take_menu().unwrap().token;
        i.open_menu(3, false, (0, 0)).unwrap();
        let token = i.take_menu().unwrap().token;
        assert_eq!(i.select_menu(old, 100), Err(Reason::NoTarget));
        if id == 100 {
            i.desktop.menu_items.pop();
        }
        assert_eq!(i.select_menu(token, id), Err(Reason::NoTarget));
        assert!(i.desktop.selected.is_empty());
    }
}
#[test]
fn menu_checks_classification_and_revoke_before_execution() {
    for revoke in [true, false] {
        let mut i = menu_fixture();
        i.open_menu(3, false, (0, 0)).unwrap();
        let token = i.take_menu().unwrap().token;
        if revoke {
            i.revoke();
        } else {
            i.desktop.blocked = Some(Reason::Elevated);
        }
        assert_eq!(i.select_menu(token, 100), Err(Reason::NoTarget));
        assert!(i.desktop.selected.is_empty());
    }
}
#[test]
fn system_menu_executes_once_and_empty_menu_reports() {
    let mut i = menu_fixture();
    let now = Instant::now();
    i.desktop.hit = Hit::SysMenu;
    for down in [true, false] {
        i.inject(button(0.2, down), now);
    }
    let menu = i.take_menu().unwrap();
    assert_eq!(menu.x, 0.2);
    assert_eq!(
        i.inject(
            Input::Menu {
                token: menu.token,
                id: 100
            },
            now
        ),
        None
    );
    assert_eq!(i.select_menu(menu.token, 100), Err(Reason::NoTarget));
    assert_eq!(i.desktop.selected, [(3, true, 100)]);
    i.desktop.menu_items.clear();
    i.inject(button(0., true), now);
    assert_eq!(i.inject(button(0., false), now), Some(Reason::Menu));
}

fn combo(code: &str, alt: bool) -> Input {
    Input::Combo {
        code: code.into(),
        ctrl: !alt,
        alt,
        shift: false,
    }
}
#[test]
fn combo_routes_to_root_then_falls_back_to_child_after_cache_expiry() {
    let mut i = fixture();
    let now = Instant::now();
    assert_eq!(i.inject(combo("KeyS", false), now), Some(Reason::NoTarget));
    i.keyboard = Some(1);
    let save = |enabled| MenuItem::Command {
        label: "儲存\tCtrl+S".into(),
        id: 100,
        enabled,
        checked: false,
    };
    i.desktop.menu_items = vec![save(true)];
    i.inject(combo("F4", true), now);
    assert_eq!(i.desktop.commands, [(3, SystemCommand::Close)]);
    i.inject(combo("Space", true), now);
    let menu = i.take_menu().unwrap();
    assert_eq!((menu.x, menu.y), (0.1, 0.1));
    i.inject(combo("KeyS", false), now);
    i.desktop.menu_items = vec![save(false)];
    i.inject(combo("KeyS", false), now + Duration::from_millis(1999));
    assert_eq!(i.desktop.selected, [(3, false, 100); 2]);
    assert!(i.take_feedback().is_none());
    i.inject(combo("KeyS", false), now + Duration::from_secs(2));
    assert_eq!(i.desktop.selected.len(), 2);
    assert_eq!(
        i.desktop.combos,
        [(
            1,
            Combo {
                code: "KeyS".into(),
                ctrl: true,
                ..Default::default()
            }
        )]
    );
    assert!(matches!(
        i.take_feedback(),
        Some(crate::protocol::Notice::ComboUnverified)
    ));
}

#[test]
fn window_snapshot_rechecks_target_and_restores_before_raising() {
    let mut i = fixture();
    let now = Instant::now();
    i.keyboard = Some(1);
    i.inject(key(), now);
    i.desktop.minimized = true;
    let list = |i: &mut Injector<Fake>| {
        i.inject(Input::Windows, now);
        let Some(crate::protocol::Notice::Windows { token, items }) = i.take_feedback() else {
            panic!()
        };
        assert_eq!(items.len(), 50);
        assert_eq!(items[0].title.chars().count(), 128);
        token
    };
    let old = list(&mut i);
    let token = list(&mut i);
    assert_eq!(i.raise_window(old, 0), Err(Reason::NoTarget));
    assert_eq!(i.raise_window(token, 50), Err(Reason::NoTarget));
    i.desktop.blocked = Some(Reason::Elevated);
    assert_eq!(i.raise_window(token, 0), Err(Reason::NoTarget));
    i.desktop.blocked = None;
    assert!(i.desktop.raised.is_empty());
    assert_eq!(i.inject(Input::WindowRaise { token, id: 0 }, now), None);
    assert_eq!(i.desktop.commands, [(2, SystemCommand::Restore)]);
    assert_eq!(i.desktop.raised, [2]);
    i.inject(key(), now);
    assert_eq!(
        i.desktop.keys,
        [
            (1, Key::Enter, true),
            (1, Key::Enter, false),
            (2, Key::Enter, true)
        ]
    );
    let token = list(&mut i);
    i.revoke();
    assert_eq!(i.raise_window(token, 0), Err(Reason::NoTarget));
}
