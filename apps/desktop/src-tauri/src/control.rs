use input::{
    injector::{Injector, Policy},
    platform::{WindowsDesktop, spawn_peer_cursor},
    protocol::{Cursor, Input, Notice, Receiver},
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Instant,
};
use tokio::sync::mpsc::UnboundedSender;

#[derive(Debug, PartialEq)]
enum Action {
    Input(Input),
    Tick,
    Suspend,
    AwaitResync(u32),
    Revoke,
}

enum Command {
    Handle(Action),
    Revoke(mpsc::Sender<()>),
    Stop,
}

#[derive(Default)]
struct Ingress {
    receiver: Receiver,
    expected: Option<u32>,
    overlay: Option<mpsc::Sender<Cursor>>,
    show_peer_cursor: bool,
}

impl Ingress {
    fn display(&self, cursor: Cursor) {
        if let Some(tx) = &self.overlay {
            let _ = tx.send(cursor);
        }
    }

    fn set_visible(&mut self, enabled: bool) {
        self.show_peer_cursor = enabled;
        if !enabled {
            self.display(Cursor::HIDDEN);
        }
    }

    fn close_overlay(&mut self) {
        self.display(Cursor::HIDDEN);
        self.overlay.take();
    }
}

struct Connection {
    ingress: Mutex<Ingress>,
    suspended: Arc<AtomicBool>,
    enabled: Arc<AtomicBool>,
    tx: mpsc::Sender<Command>,
    feedback: UnboundedSender<Notice>,
}
impl Connection {
    fn set(&self, enabled: bool) -> super::CommandResult {
        let _ingress = self.ingress.lock().unwrap();
        self.enabled.store(enabled, Ordering::Release);
        if !enabled {
            // Do not allow a new grant to overtake cleanup of the previous grant.
            let (ack, wait) = mpsc::channel();
            self.tx
                .send(Command::Revoke(ack))
                .map_err(|_| "注入執行緒已停止")?;
            wait.recv().map_err(|_| "收回控制失敗")?;
        }
        self.feedback
            .send(Notice::Control { enabled })
            .map_err(|_| "會話已結束".into())
    }
}

#[derive(Clone, Default)]
pub struct Control(Arc<Mutex<Option<Arc<Connection>>>>);
impl Control {
    pub fn set(&self, enabled: bool) -> super::CommandResult {
        self.0
            .lock()
            .unwrap()
            .as_ref()
            .ok_or("Host 尚未連線")?
            .set(enabled)
    }
    pub fn show_peer_cursor(&self) -> Option<bool> {
        let slot = self.0.lock().unwrap();
        Some(slot.as_ref()?.ingress.lock().unwrap().show_peer_cursor)
    }

    pub fn set_peer_cursor(
        &self,
        enabled: bool,
        save: impl FnOnce() -> super::CommandResult,
    ) -> super::CommandResult {
        let slot = self.0.lock().unwrap();
        let connection = slot.as_ref().ok_or("Host 尚未連線")?;
        save()?;
        connection.ingress.lock().unwrap().set_visible(enabled);
        Ok(())
    }

    pub fn disconnect(&self) {
        if let Some(connection) = self.0.lock().unwrap().take() {
            connection.ingress.lock().unwrap().close_overlay();
            let _ = connection.set(false);
        }
    }
}

pub struct Worker {
    connection: Arc<Connection>,
    thread: Option<thread::JoinHandle<()>>,
    overlay: Option<thread::JoinHandle<()>>,
    epoch: u32,
}
fn forward_feedback(tx: &UnboundedSender<Notice>, notice: Option<Notice>) {
    if let Some(notice) = notice {
        let _ = tx.send(notice);
    }
}
impl Worker {
    pub fn attach(
        host: &transport::Host,
        feedback: UnboundedSender<Notice>,
        guest_name: String,
        show_peer_cursor: bool,
    ) -> Self {
        let mut worker = Self::start(feedback, |flag, tx| {
            let mut injector = Injector::new(
                WindowsDesktop::on_injection_thread(),
                Policy {
                    block_own_process: true,
                },
                flag,
            );
            move |event| {
                match event {
                    Action::Tick => {
                        if let Some(reason) = injector.tick(Instant::now()) {
                            let _ = tx.send(Notice::Blocked { reason });
                        }
                    }
                    Action::Input(input) => {
                        if let Some(reason) = injector.inject(input, Instant::now()) {
                            let _ = tx.send(Notice::Blocked { reason });
                        }
                        forward_feedback(&tx, injector.take_menu().map(Notice::MenuOpen));
                        forward_feedback(&tx, injector.take_feedback());
                    }
                    Action::Suspend => injector.suspend(),
                    Action::AwaitResync(epoch) => injector.await_resync(epoch),
                    Action::Revoke => injector.revoke(),
                }
                injector.next_repeat()
            }
        });
        let (tx, rx) = mpsc::channel();
        worker.overlay = Some(spawn_peer_cursor(guest_name, rx));
        {
            let mut ingress = worker.connection.ingress.lock().unwrap();
            ingress.overlay = Some(tx);
            ingress.show_peer_cursor = show_peer_cursor;
        }
        host.on_input(worker.receiver());
        worker
    }
    fn start<F: FnMut(Action) -> Option<Instant>>(
        feedback: UnboundedSender<Notice>,
        create: impl FnOnce(Arc<AtomicBool>, UnboundedSender<Notice>) -> F + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let enabled = Arc::new(AtomicBool::new(false));
        let suspended = Arc::new(AtomicBool::new(false));
        let connection = Arc::new(Connection {
            ingress: Mutex::default(),
            suspended: suspended.clone(),
            enabled: enabled.clone(),
            tx,
            feedback: feedback.clone(),
        });
        let thread = thread::spawn(move || {
            let mut handle = create(enabled.clone(), feedback);
            let mut repeat: Option<Instant> = None;
            loop {
                // Check the deadline even when other input keeps the FIFO busy.
                if repeat.is_some_and(|at| Instant::now() >= at) {
                    repeat =
                        if enabled.load(Ordering::Acquire) && !suspended.load(Ordering::Acquire) {
                            handle(Action::Tick)
                        } else {
                            None
                        };
                }
                let command = if let Some(at) = repeat {
                    match rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                        Ok(command) => command,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    }
                } else if let Ok(command) = rx.recv() {
                    command
                } else {
                    break;
                };
                match command {
                    Command::Handle(Action::Input(input)) => {
                        if (enabled.load(Ordering::Acquire) && !suspended.load(Ordering::Acquire))
                            || matches!(input, Input::Resync { .. })
                        {
                            repeat = handle(Action::Input(input));
                        }
                    }
                    Command::Handle(action) => repeat = handle(action),
                    Command::Revoke(ack) => {
                        repeat = handle(Action::Revoke);
                        let _ = ack.send(());
                    }
                    Command::Stop => break,
                }
            }
            handle(Action::Revoke);
        });
        Self {
            connection,
            thread: Some(thread),
            overlay: None,
            epoch: 0,
        }
    }
    fn receiver(&self) -> impl Fn(String) + Send + Sync + use<> {
        let connection = self.connection.clone();

        move |text| {
            // Validate and rate-limit at arrival, before allocating space in the worker queue.
            let mut ingress = connection.ingress.lock().unwrap();
            if connection.suspended.load(Ordering::Acquire) {
                // A burst of buffered packets must not exhaust the rate limit for the
                // single synchronization marker. Only the expected marker is queued.
                if let Some(epoch) = ingress.expected
                    && text.len() <= 128
                    && input::protocol::parse(&text) == Ok(Input::Resync { epoch })
                {
                    ingress.expected = None;
                    let _ = connection
                        .tx
                        .send(Command::Handle(Action::Input(Input::Resync { epoch })));
                    connection.suspended.store(false, Ordering::Release);
                }
            } else if let Some(input) = ingress.receiver.accept(&text, Instant::now()) {
                // Serialize visibility changes with arrival so a stale move cannot
                // overtake suspend or the user's switch. Presence never enters the FIFO.
                if ingress.show_peer_cursor {
                    match &input {
                        Input::Presence(cursor) => ingress.display(*cursor),
                        Input::Move { x, y }
                        | Input::Button { x, y, .. }
                        | Input::Wheel { x, y, .. } => {
                            ingress.display(Cursor::Position { x: *x, y: *y })
                        }
                        _ => {}
                    }
                }
                if connection.enabled.load(Ordering::Acquire)
                    && !matches!(input, Input::Resync { .. } | Input::Presence(_))
                {
                    let _ = connection.tx.send(Command::Handle(Action::Input(input)));
                }
            }
        }
    }
    pub fn suspended(&self) -> bool {
        self.connection.suspended.load(Ordering::Acquire)
    }
    pub fn suspend(&self) {
        let mut ingress = self.connection.ingress.lock().unwrap();
        self.connection.suspended.store(true, Ordering::Release);
        ingress.expected = None;
        ingress.display(Cursor::HIDDEN);
        let _ = self.connection.tx.send(Command::Handle(Action::Suspend));
    }
    pub fn resume(&mut self) {
        let mut ingress = self.connection.ingress.lock().unwrap();
        self.epoch = self.epoch.wrapping_add(1);
        let epoch = self.epoch;
        // Arm the injector in the same FIFO as input before advertising the marker.
        if self
            .connection
            .tx
            .send(Command::Handle(Action::AwaitResync(epoch)))
            .is_ok()
        {
            ingress.expected = Some(epoch);
            let _ = self.connection.feedback.send(Notice::Resync { epoch });
        }
    }
    pub fn connect(&self, control: &Control) {
        *control.0.lock().unwrap() = Some(self.connection.clone());
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.connection.enabled.store(false, Ordering::Release);
        self.connection.ingress.lock().unwrap().close_overlay();
        if let Some(handle) = self.overlay.take()
            && handle.join().is_err()
        {
            eprintln!("Overlay thread terminated unexpectedly");
        }
        let _ = self.connection.tx.send(Command::Stop);
        if self.thread.take().unwrap().join().is_err() {
            eprintln!("Input thread terminated unexpectedly")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::unbounded_channel;
    fn fixture() -> (
        Worker,
        Control,
        mpsc::Receiver<Action>,
        tokio::sync::mpsc::UnboundedReceiver<Notice>,
    ) {
        let (tx, rx) = mpsc::channel();
        let (out, feedback) = unbounded_channel();
        let worker = Worker::start(out, move |_, _| {
            move |event| {
                tx.send(event).unwrap();
                None
            }
        });
        let control = Control::default();
        worker.connect(&control);
        (worker, control, rx, feedback)
    }
    const TEXT: &str = r#"{"v":1,"t":"text","text":"abc"}"#;
    #[test]
    fn injector_notices_enter_control_feedback() {
        use input::injector::MenuOpen;
        let (tx, mut rx) = unbounded_channel();
        forward_feedback(&tx, None);
        forward_feedback(
            &tx,
            Some(Notice::MenuOpen(MenuOpen {
                token: 9,
                x: 0.4,
                y: 0.5,
                items: vec![],
            })),
        );
        assert!(matches!(
            rx.try_recv(),
            Ok(Notice::MenuOpen(MenuOpen { token: 9, .. }))
        ));
        forward_feedback(
            &tx,
            Some(Notice::Windows {
                token: 7,
                items: vec![],
            }),
        );
        forward_feedback(&tx, Some(Notice::ComboUnverified));
        assert!(matches!(
            rx.try_recv(),
            Ok(Notice::Windows { token: 7, .. })
        ));
        assert!(matches!(rx.try_recv(), Ok(Notice::ComboUnverified)));
        assert!(rx.try_recv().is_err());
    }
    #[test]
    fn viewing_presence_never_enters_injector_and_visibility_is_independent() {
        let (worker, control, actions, _feedback) = fixture();
        let (tx, rx) = mpsc::channel();
        worker.connection.ingress.lock().unwrap().overlay = Some(tx);
        control.set_peer_cursor(true, || Ok(())).unwrap();
        let receive = worker.receiver();
        let point = Cursor::Position { x: 0.25, y: 0.5 };
        let presence = r#"{"v":1,"t":"presence","x":0.25,"y":0.5}"#;
        let movement = r#"{"v":1,"t":"move","x":0.25,"y":0.5}"#;
        for msg in [
            presence,
            movement,
            r#"{"v":1,"t":"button","x":0.25,"y":0.5,"button":"left","down":true}"#,
            r#"{"v":1,"t":"wheel","x":0.25,"y":0.5,"dx":0,"dy":1}"#,
        ] {
            receive(msg.into());
            assert_eq!(rx.try_recv(), Ok(point));
        }
        receive(r#"{"v":1,"t":"presence","hidden":true}"#.into());
        assert_eq!(rx.try_recv(), Ok(Cursor::HIDDEN));
        control.set(false).unwrap();
        assert_eq!(actions.recv().unwrap(), Action::Revoke);
        control.set(true).unwrap();
        receive(presence.into());
        assert_eq!(rx.try_recv(), Ok(point));
        assert!(
            control
                .set_peer_cursor(false, || Err("disk".into()))
                .is_err()
        );
        assert_eq!(control.show_peer_cursor(), Some(true));
        control.set_peer_cursor(false, || Ok(())).unwrap();
        assert_eq!(control.show_peer_cursor(), Some(false));
        assert_eq!(rx.try_recv(), Ok(Cursor::HIDDEN));
        receive(movement.into());
        assert!(matches!(
            actions.recv().unwrap(),
            Action::Input(Input::Move { .. })
        ));
        assert!(rx.try_recv().is_err());
        control.set_peer_cursor(true, || Ok(())).unwrap();
        receive(presence.into());
        assert_eq!(rx.try_recv(), Ok(point));
        worker.suspend();
        assert_eq!(rx.try_recv(), Ok(Cursor::HIDDEN));
        receive(presence.into());
        assert!(rx.try_recv().is_err());
        control.disconnect();
        assert_eq!(rx.try_recv(), Ok(Cursor::HIDDEN));
        assert!(matches!(
            rx.try_recv(),
            Err(mpsc::TryRecvError::Disconnected)
        ));
        drop(worker);
    }

    #[test]
    fn new_connection_defaults_off() {
        let (worker, control, rx, _feedback) = fixture();
        worker.receiver()(TEXT.into());
        control.set(false).unwrap();
        assert_eq!(rx.recv().unwrap(), Action::Revoke);
        drop(worker);
    }
    #[test]
    fn disabled_input_is_discarded() {
        let (worker, control, rx, mut feedback) = fixture();
        let receive = worker.receiver();
        control.set(true).unwrap();
        receive(TEXT.into());
        assert!(matches!(
            rx.recv().unwrap(),
            Action::Input(Input::Text { .. })
        ));
        control.set(false).unwrap();
        assert_eq!(rx.recv().unwrap(), Action::Revoke);
        receive(TEXT.into());
        assert!(matches!(
            feedback.try_recv(),
            Ok(Notice::Control { enabled: true })
        ));
        assert!(matches!(
            feedback.try_recv(),
            Ok(Notice::Control { enabled: false })
        ));
        drop(worker);
        assert_eq!(rx.into_iter().collect::<Vec<_>>(), [Action::Revoke]);
    }
    #[test]
    fn suspend_and_resume_are_ordered_even_for_a_viewer() {
        let (mut worker, _control, rx, mut feedback) = fixture();
        let receive = worker.receiver();
        for epoch in 1..=2 {
            worker.suspend();
            assert_eq!(rx.recv().unwrap(), Action::Suspend);
            worker.resume();
            assert_eq!(rx.recv().unwrap(), Action::AwaitResync(epoch));
            assert!(matches!(feedback.try_recv(),Ok(Notice::Resync{epoch:e}) if e==epoch));
            receive(serde_json::to_string(&Notice::Resync { epoch }).unwrap());
            assert_eq!(rx.recv().unwrap(), Action::Input(Input::Resync { epoch }));
        }
        drop(worker);
    }
    #[test]
    fn buffered_burst_cannot_crowd_out_the_marker() {
        let (mut worker, control, rx, _feedback) = fixture();
        control.set(true).unwrap();
        let receive = worker.receiver();
        worker.suspend();
        worker.resume();
        for _ in 0..600 {
            receive(TEXT.into());
        }
        receive(r#"{"t":"resync","epoch":0}"#.into());
        receive(r#"{"t":"resync","epoch":1}"#.into());
        receive(TEXT.into());
        assert_eq!(rx.recv().unwrap(), Action::Suspend);
        assert_eq!(rx.recv().unwrap(), Action::AwaitResync(1));
        assert_eq!(
            rx.recv().unwrap(),
            Action::Input(Input::Resync { epoch: 1 })
        );
        assert!(matches!(
            rx.recv().unwrap(),
            Action::Input(Input::Text { .. })
        ));
        drop(worker);
    }
    #[test]
    fn stop_revokes_and_joins() {
        let (worker, control, rx, _feedback) = fixture();
        control.set(true).unwrap();
        control.disconnect();
        assert!(control.set(true).is_err());
        assert!(!worker.connection.enabled.load(Ordering::Acquire));
        drop(worker);
        assert_eq!(rx.recv().unwrap(), Action::Revoke);
        assert_eq!(rx.recv().unwrap(), Action::Revoke);
        assert!(rx.recv().is_err());
    }
}
