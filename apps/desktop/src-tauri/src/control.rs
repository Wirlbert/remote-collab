use input::{
    injector::{Injector, Policy},
    platform::WindowsDesktop,
    protocol::{Input, Notice, Receiver},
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

enum Command {
    Input(Input),
    Revoke(mpsc::Sender<()>),
    Stop,
}

struct Connection {
    receiver: Mutex<Receiver>,
    enabled: Arc<AtomicBool>,
    tx: mpsc::Sender<Command>,
    feedback: UnboundedSender<Notice>,
}
impl Connection {
    fn set(&self, enabled: bool) -> super::CommandResult {
        let _ingress = self.receiver.lock().unwrap();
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
    pub fn disconnect(&self) {
        if let Some(connection) = self.0.lock().unwrap().take() {
            let _ = connection.set(false);
        }
    }
}

pub struct Worker {
    connection: Arc<Connection>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Worker {
    pub fn attach(host: &transport::Host, feedback: UnboundedSender<Notice>) -> Self {
        let worker = Self::start(feedback, |flag, tx| {
            let mut injector = Injector::new(
                WindowsDesktop::on_injection_thread(),
                Policy {
                    block_own_process: true,
                },
                flag,
            );
            move |event| match event {
                Some(input) => {
                    if let Some(reason) = injector.inject(input, Instant::now()) {
                        let _ = tx.send(Notice::Blocked { reason });
                    }
                }
                None => injector.revoke(),
            }
        });
        host.on_input(worker.receiver());
        worker
    }
    fn start<F: FnMut(Option<Input>)>(
        feedback: UnboundedSender<Notice>,
        create: impl FnOnce(Arc<AtomicBool>, UnboundedSender<Notice>) -> F + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let enabled = Arc::new(AtomicBool::new(false));
        let connection = Arc::new(Connection {
            receiver: Mutex::new(Receiver::default()),
            enabled: enabled.clone(),
            tx,
            feedback: feedback.clone(),
        });
        let thread = thread::spawn(move || {
            let mut handle = create(enabled.clone(), feedback);
            for command in rx {
                match command {
                    Command::Input(input) => {
                        if enabled.load(Ordering::Acquire) {
                            handle(Some(input))
                        }
                    }
                    Command::Revoke(ack) => {
                        handle(None);
                        let _ = ack.send(());
                    }
                    Command::Stop => break,
                }
            }
            handle(None);
        });
        Self {
            connection,
            thread: Some(thread),
        }
    }
    fn receiver(&self) -> impl Fn(String) + Send + Sync + use<> {
        let connection = self.connection.clone();

        move |text| {
            // Validate and rate-limit at arrival, before allocating space in the worker queue.
            let mut receiver = connection.receiver.lock().unwrap();
            if connection.enabled.load(Ordering::Acquire)
                && let Some(input) = receiver.accept(&text, Instant::now())
                && connection.enabled.load(Ordering::Acquire)
            {
                let _ = connection.tx.send(Command::Input(input));
            }
        }
    }
    pub fn connect(&self, control: &Control) {
        *control.0.lock().unwrap() = Some(self.connection.clone());
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.connection.enabled.store(false, Ordering::Release);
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
        mpsc::Receiver<Option<Input>>,
        tokio::sync::mpsc::UnboundedReceiver<Notice>,
    ) {
        let (tx, rx) = mpsc::channel();
        let (out, feedback) = unbounded_channel();
        let worker = Worker::start(out, move |_, _| move |event| tx.send(event).unwrap());
        let control = Control::default();
        worker.connect(&control);
        (worker, control, rx, feedback)
    }
    const TEXT: &str = r#"{"v":1,"t":"text","text":"abc"}"#;
    #[test]
    fn new_connection_defaults_off() {
        let (worker, control, rx, _feedback) = fixture();
        worker.receiver()(TEXT.into());
        control.set(false).unwrap();
        assert_eq!(rx.recv().unwrap(), None);
        drop(worker);
    }
    #[test]
    fn disabled_input_is_discarded() {
        let (worker, control, rx, mut feedback) = fixture();
        let receive = worker.receiver();
        control.set(true).unwrap();
        receive(TEXT.into());
        assert!(matches!(rx.recv().unwrap(), Some(Input::Text { .. })));
        control.set(false).unwrap();
        assert_eq!(rx.recv().unwrap(), None);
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
        assert_eq!(rx.into_iter().collect::<Vec<_>>(), [None]);
    }
    #[test]
    fn stop_revokes_and_joins() {
        let (worker, control, rx, _feedback) = fixture();
        control.set(true).unwrap();
        control.disconnect();
        assert!(control.set(true).is_err());
        assert!(!worker.connection.enabled.load(Ordering::Acquire));
        drop(worker);
        assert_eq!(rx.recv().unwrap(), None);
        assert_eq!(rx.recv().unwrap(), None);
        assert!(rx.recv().is_err());
    }
}
