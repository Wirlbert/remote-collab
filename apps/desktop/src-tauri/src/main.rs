#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod control;
mod shortcut;
use capture::EncoderKind;
use collab_core::{
    client::{self, Notice},
    config::Config,
    protocol::Payload,
    session::{Event, State},
};
use control::{Control, Worker};
use input::{platform::HostCursor, protocol::Notice as InputNotice};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::watch;
use transport::{Host, StreamNotice};

type CommandResult<T = ()> = Result<T, String>;

#[derive(Default)]
struct Session(Mutex<Option<SessionHandle>>);

struct SessionHandle {
    tx: UnboundedSender<Event>,
    control: Control,
    audio: watch::Sender<bool>,
}

impl Session {
    fn send(&self, event: Event) -> CommandResult {
        let slot = self.0.lock().unwrap();
        let SessionHandle { tx, control, .. } = slot.as_ref().ok_or("尚未開啟會話")?;
        if matches!(event, Event::Leave) {
            control.disconnect();
        }
        tx.send(event).map_err(|_| "會話已結束".into())
    }
}

fn config() -> CommandResult<Config> {
    Config::path()
        .and_then(|path| Config::load(&path))
        .map_err(|e| e.to_string())
}

fn begin(app: AppHandle, code: Option<String>) -> CommandResult {
    let settings = config()?;
    let start = match code {
        None => Event::Share(settings.device_name.clone()),
        Some(code) if code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()) => {
            Event::Join(code, settings.device_name.clone())
        }
        Some(_) => return Err("請輸入六位數配對碼".into()),
    };
    let (tx, rx) = unbounded_channel();
    let session = app.state::<Session>();
    let mut slot = session.0.lock().unwrap();
    if slot.as_ref().is_some_and(|s| !s.tx.is_closed()) {
        return Err("請先中斷目前會話".into());
    }
    let control = Control::default();
    let (audio, audio_settings) = watch::channel(settings.share_audio);
    *slot = Some(SessionHandle {
        tx: tx.clone(),
        control: control.clone(),
        audio,
    });
    drop(slot);
    let (out, notices) = unbounded_channel();
    let url = settings.signaling_url.clone();
    tauri::async_runtime::spawn(async move {
        client::run(&url, start, rx, out).await;
    });
    tauri::async_runtime::spawn(async move {
        bridge(
            settings,
            tx,
            notices,
            control,
            audio_settings,
            |control| shortcut::Registration::register(&app, control),
            |name, payload| {
                let _ = app.emit(name, payload);
            },
        )
        .await;
    });
    Ok(())
}

#[tauri::command]
fn set_fullscreen(window: tauri::WebviewWindow, on: bool) -> CommandResult {
    window.set_fullscreen(on).map_err(|e| e.to_string())
}

#[tauri::command]
fn set_control(session: tauri::State<'_, Session>, enabled: bool) -> CommandResult {
    session
        .0
        .lock()
        .unwrap()
        .as_ref()
        .ok_or("尚未開啟會話")?
        .control
        .set(enabled)
}
#[tauri::command]
fn set_peer_cursor(session: tauri::State<'_, Session>, enabled: bool) -> CommandResult {
    let slot = session.0.lock().unwrap();
    let SessionHandle { control, .. } = slot.as_ref().ok_or("尚未開啟會話")?;
    control.set_peer_cursor(enabled, || {
        let mut settings = config()?;
        settings.show_peer_cursor = enabled;
        save_config(settings)
    })
}

#[tauri::command]
fn set_share_audio(session: tauri::State<'_, Session>, enabled: bool) -> CommandResult {
    let slot = session.0.lock().unwrap();
    let handle = slot.as_ref().ok_or("尚未開啟會話")?;
    let mut settings = config()?;
    settings.share_audio = enabled;
    save_config(settings)?;
    handle.audio.send(enabled).map_err(|_| "會話已結束".into())
}

#[tauri::command]
fn start_sharing(app: AppHandle) -> CommandResult {
    begin(app, None)
}
#[tauri::command]
fn join(app: AppHandle, code: String) -> CommandResult {
    begin(app, Some(code))
}
#[tauri::command]
fn stop_sharing(session: tauri::State<'_, Session>) -> CommandResult {
    session.send(Event::Leave)
}
#[tauri::command]
fn leave(session: tauri::State<'_, Session>) -> CommandResult {
    session.send(Event::Leave)
}
#[tauri::command]
fn respond_consent(
    session: tauri::State<'_, Session>,
    request_id: String,
    accept: bool,
) -> CommandResult {
    session.send(Event::Consent(
        request_id.parse().map_err(|_| "無效的請求識別碼")?,
        accept,
    ))
}
#[tauri::command]
fn send_local_sdp(session: tauri::State<'_, Session>, sdp: String) -> CommandResult {
    session.send(Event::Local(Payload::Answer { sdp }))
}
#[tauri::command]
fn send_local_candidate(session: tauri::State<'_, Session>, payload: Payload) -> CommandResult {
    if !matches!(payload, Payload::Candidate { .. }) {
        return Err("無效的 ICE 候選".into());
    }
    session.send(Event::Local(payload))
}
#[tauri::command]
fn report_ice(session: tauri::State<'_, Session>, status: String) -> CommandResult {
    session.send(match status.as_str() {
        "connected" | "completed" => Event::IceConnected,
        "disconnected" => Event::IceDisconnected,
        "failed" => Event::IceFailed,
        "bye" => Event::Bye,
        _ => return Err("未知連線狀態".into()),
    })
}

async fn offer(settings: &Config, tx: &UnboundedSender<Event>) -> anyhow::Result<Host> {
    let host = Host::new(settings.stun_servers.clone(), tx.clone()).await?;
    match host.offer().await {
        Ok(payload) => {
            tx.send(Event::Local(payload))?;
            Ok(host)
        }
        Err(e) => {
            host.close().await;
            Err(e)
        }
    }
}

fn notice_failure_event(notice: &InputNotice) -> Option<Event> {
    match notice {
        InputNotice::Cursor(_)
        | InputNotice::Blocked { .. }
        | InputNotice::MenuOpen(_)
        | InputNotice::Windows { .. }
        | InputNotice::ComboUnverified => None,
        InputNotice::Resync { .. } | InputNotice::Control { .. } => Some(Event::IceFailed),
    }
}

#[derive(Default)]
struct BlockedErrorLog(HashMap<String, Instant>);

impl BlockedErrorLog {
    fn should_log(&mut self, error: &str, now: Instant) -> bool {
        self.0
            .retain(|_, at| now.duration_since(*at) < Duration::from_secs(10));
        if self.0.contains_key(error) {
            return false;
        }
        self.0.insert(error.to_owned(), now);
        true
    }
}

async fn restart_ice(host: &mut Host, tx: &UnboundedSender<Event>) {
    match host.restart_ice().await {
        Ok(offer) => {
            let _ = tx.send(Event::Local(offer));
        }
        Err(err) => eprintln!("ICE restart failed: {err:#}"),
    }
}

async fn bridge(
    settings: Config,
    tx: UnboundedSender<Event>,
    mut notices: UnboundedReceiver<Notice>,
    control: Control,
    mut audio_settings: watch::Receiver<bool>,
    register: impl Fn(Control) -> Option<shortcut::Registration>,
    emit: impl Fn(&str, Value),
) {
    let (media, mut updates) = unbounded_channel();
    let mut host: Option<Host> = None;
    let mut pipeline = None;
    let mut sound = audio::Sharing::default();
    let (feedback, mut input_notices) = unbounded_channel();
    let mut worker: Option<Worker> = None;
    let mut cursor = HostCursor::default();
    let mut sampling = tokio::time::interval(HostCursor::INTERVAL);
    sampling.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut blocked_errors = BlockedErrorLog::default();
    let mut shortcut = None;
    let mut current = State::Idle;
    let mut encoder = None;
    let show_peer_cursor = || {
        control
            .show_peer_cursor()
            .unwrap_or(settings.show_peer_cursor)
    };
    let publish = |state: &State,
                   kind: Option<EncoderKind>,
                   enabled: bool,
                   sound: Option<transport::AudioState>| {
        let mut ui = json!(state);
        ui["share_audio"] = json!(enabled);
        ui["audio_unavailable"] = json!(sound == Some(transport::AudioState::Unavailable));
        ui["show_peer_cursor"] = json!(show_peer_cursor());
        ui["signaling_url"] = json!(settings.signaling_url);
        ui["stun_servers"] = json!(settings.stun_servers);
        ui["encoder"] = json!(kind.map(|k| match k {
            EncoderKind::Hardware => "硬體編碼",
            EncoderKind::Software => "軟體編碼",
        }));
        emit("session://state", ui);
    };
    loop {
        let enabled = *audio_settings.borrow_and_update();
        if let Some(host) = &host {
            let active = matches!(
                current,
                State::Connected {
                    interrupted: false,
                    ..
                }
            );
            if let Some(state) = sound.sync(active, enabled, |tx| host.audio(tx)) {
                audio::notify(host, state).await;
                publish(&current, encoder, enabled, sound.state);
            }
        }
        tokio::select! {
            biased;
            Ok(()) = audio_settings.changed() => continue,
            status = sound.update() => {
                if let Some(host) = &host {
                    publish(&current, encoder, enabled, sound.state);
                    if let Some(status) = status {
                        audio::notify(host, status).await;
                    }
                }
            }
            notice=notices.recv()=>match notice {
                Some(Notice::State(state))=>{
                    if matches!(state,State::Ended{..}) {
                        control.disconnect();
                        drop(shortcut.take());
                        drop(worker.take());
                        drop(pipeline.take());
                    } else if matches!(state,State::Connected{..}) && !matches!(current,State::Connected{..})
                        && let Some(worker)=&worker {
                        worker.connect(&control);
                        shortcut=register(control.clone());
                        emit("session://shortcut",json!({"available":shortcut.is_some()}));
                        emit("session://control",json!({"enabled":false}));
                    }
                    if let State::Connected{signaling,..}=&state
                        && !matches!(&current,State::Connected{signaling:previous,..} if previous==signaling) {
                        eprintln!("Signaling: {signaling:?}");
                    }
                    publish(&state,encoder,enabled,sound.state);
                    if let State::AwaitingConsent{guest_name,request_id,..}=&state {
                        emit("session://consent-request",json!({"guestName":guest_name,"requestId":request_id}));
                    }
                    current=state;
                }
                Some(Notice::Connect(peer)) if peer.host=>{
                    match offer(&settings,&tx).await{
                        Ok(pc)=>{
                            worker=Some(Worker::attach(&pc,feedback.clone(),peer.name,show_peer_cursor()));
                            host=Some(pc);
                        },
                        Err(e)=>{eprintln!("Offer failed: {e:#}");let _=tx.send(Event::IceFailed);}
                    }
                }
                Some(Notice::Connect(_))=>{}
                Some(Notice::Deliver(payload))=>{
                    if let Some(host)=host.as_mut(){
                        if let Err(e)=host.remote(payload).await {eprintln!("Remote signal: {e:#}");let _=tx.send(Event::IceFailed);}
                    } else if current.peer().is_some_and(|p|!p.host) {
                        match payload {
                            Payload::Offer{..}=>emit("webrtc://remote-sdp",json!(payload)),
                            Payload::Candidate{..}=>emit("webrtc://remote-candidate",json!(payload)),
                            Payload::Answer{..}=>{}
                        }
                    }
                }
                Some(Notice::StartCapture)=>{
                    if let Some(host)=host.as_ref(){
                        pipeline=Some(host.desktop(std::env::args().any(|a|a=="--force-software-encoder"),media.clone()));
                    }
                }
                Some(Notice::RestartIce)=>{
                    if let Some(host)=host.as_mut(){restart_ice(host,&tx).await;}
                }
                Some(Notice::InputSuspend)=>{
                    cursor = HostCursor::default();
                    if let Some(worker)=&worker {worker.suspend();}
                }
                Some(Notice::InputResume)=>{
                    if let Some(worker)=&mut worker {worker.resume();}
                }
                Some(Notice::Close)|None=>break,
            },
            Some(notice)=input_notices.recv(), if worker.is_some()=>{
                if let Some(host)=&host{
                    let failure=notice_failure_event(&notice);
                    let result=match notice{
                        InputNotice::Control{enabled}=>{
                            emit("session://control",json!({"enabled":enabled}));
                            host.set_control(enabled).await
                        }
                        InputNotice::Resync{epoch}=>host.resync(epoch).await,
                        InputNotice::Blocked{reason}=>host.input_blocked(reason).await,
                        InputNotice::MenuOpen(menu)=>host.menu_open(menu).await,
                        InputNotice::Cursor(_)|InputNotice::Windows{..}|InputNotice::ComboUnverified=>host.input_feedback(notice).await,
                    };
                    if let Err(e) = result {
                        if let Some(event) = failure {
                            eprintln!("Control notification failed: {e:#}");
                            let _ = tx.send(event);
                        } else {
                            let error = format!("{e:#}");
                            if blocked_errors.should_log(&error, Instant::now()) {
                                eprintln!("Input notification failed: {error}");
                            }
                        }
                    }
                }
            }
            _=sampling.tick(), if pipeline.is_some()=>{
                if let (Some(worker),Some(host))=(&worker,&host)
                    && let Some(notice)=cursor.poll(worker.suspended())
                    && let Err(err)=host.input_feedback(notice).await {
                    let error = format!("{err:#}");
                    if blocked_errors.should_log(&error, Instant::now()) {
                        eprintln!("Cursor notification failed: {error}");
                    }
                }
            }
            Some(update)=updates.recv()=>match update {
                StreamNotice::Encoder(kind)=>{encoder=Some(kind);publish(&current,encoder,enabled,sound.state);}
                StreamNotice::Failed(e)=>{eprintln!("Capture failed: {e}");let _=tx.send(Event::IceFailed);}
            }
        }
    }
    control.disconnect();
    drop(shortcut);
    drop(worker);
    drop(sound);
    drop(pipeline);
    if let Some(host) = host {
        emit("session://control", json!({"enabled":false}));
        let _ = host.set_control(false).await;
        host.close().await;
    }
}

#[tauri::command]
fn read_config() -> CommandResult<Config> {
    config()
}

#[tauri::command]
fn save_config(settings: Config) -> CommandResult {
    Config::path()
        .and_then(|path| settings.save(&path))
        .map_err(|e| e.to_string())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(Session::default())
        .invoke_handler(tauri::generate_handler![
            set_fullscreen,
            set_control,
            set_peer_cursor,
            set_share_audio,
            start_sharing,
            stop_sharing,
            join,
            respond_consent,
            leave,
            send_local_sdp,
            send_local_candidate,
            report_ice,
            read_config,
            save_config
        ])
        .on_window_event(|window, event| {
            if matches!(
                event,
                tauri::WindowEvent::Resized(_) | tauri::WindowEvent::Focused(_)
            ) && let Ok(on) = window.is_fullscreen()
            {
                let _ = window.emit("window://fullscreen", on);
            }
            if matches!(event, tauri::WindowEvent::CloseRequested { .. }) {
                let _ = window.state::<Session>().send(Event::Leave);
            }
        })
        .run(tauri::generate_context!())
        .expect("failed to run RemoteCollab");
}

#[cfg(test)]
mod tests {
    use super::*;
    use collab_core::session::Peer;

    #[test]
    fn blocked_notification_failure_keeps_session_open() {
        let notice = InputNotice::Blocked {
            reason: input::protocol::Reason::Nonclient,
        };
        assert_eq!(notice_failure_event(&notice), None);
    }

    #[test]
    fn control_notification_failure_ends_session() {
        for enabled in [true, false] {
            assert_eq!(
                notice_failure_event(&InputNotice::Control { enabled }),
                Some(Event::IceFailed)
            );
        }
    }

    #[test]
    fn blocked_errors_are_logged_once_per_error_every_ten_seconds() {
        let mut errors = BlockedErrorLog::default();
        let now = Instant::now();
        assert!(errors.should_log("closed", now));
        assert!(errors.should_log("timeout", now + Duration::from_secs(1)));
        assert!(!errors.should_log("closed", now + Duration::from_millis(9999)));
        assert!(errors.should_log("closed", now + Duration::from_secs(10)));
        assert!(!errors.should_log("timeout", now + Duration::from_secs(10)));
    }

    #[tokio::test]
    async fn failed_restart_does_not_end_session() {
        let (tx, mut rx) = unbounded_channel();
        let (events, _) = unbounded_channel();
        let mut host = Host::new(vec![], events).await.unwrap();
        host.pc.close().await.unwrap();
        restart_ice(&mut host, &tx).await;
        assert!(rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn publishes_interruption_without_credentials() {
        let (tx, _) = unbounded_channel();
        let (out, notices) = unbounded_channel();
        for interrupted in [true, false] {
            out.send(Notice::State(State::Connected {
                peer: Peer {
                    session_id: Default::default(),
                    host: false,
                    name: "A".into(),
                    resume_token: Some("secret".into()),
                },
                interrupted,
                signaling: collab_core::session::Signaling::Reconnecting,
            }))
            .unwrap();
        }
        out.send(Notice::Close).unwrap();
        let states = Mutex::new(Vec::new());
        bridge(
            Config::default(),
            tx,
            notices,
            Control::default(),
            watch::channel(true).1,
            |_| None,
            |name, data| {
                if name == "session://state" {
                    assert!(!data.to_string().contains("secret"));
                    states
                        .lock()
                        .unwrap()
                        .push(data["interrupted"].as_bool().unwrap());
                }
            },
        )
        .await;
        assert_eq!(states.into_inner().unwrap(), [true, false]);
    }

    #[tokio::test]
    async fn commands_and_notices() {
        let (tx, mut rx) = unbounded_channel();
        let session = Session(Mutex::new(Some(SessionHandle {
            tx: tx.clone(),
            control: Control::default(),
            audio: watch::channel(true).0,
        })));
        for event in [
            Event::Consent(Default::default(), true),
            Event::Local(Payload::Answer {
                sdp: "answer".into(),
            }),
            Event::Leave,
        ] {
            session.send(event.clone()).unwrap();
            assert_eq!(rx.recv().await, Some(event));
        }
        let (out, notices) = unbounded_channel();
        out.send(Notice::State(State::AwaitingConsent {
            request_id: Default::default(),
            guest_name: "B".into(),
            code: "123456".into(),
            expires_at: 42,
        }))
        .unwrap();
        out.send(Notice::State(State::Connecting {
            peer: Peer {
                resume_token: None,
                host: false,
                name: "A".into(),
                session_id: Default::default(),
            },
        }))
        .unwrap();
        out.send(Notice::Deliver(Payload::Offer { sdp: "sdp".into() }))
            .unwrap();
        out.send(Notice::Deliver(Payload::Candidate {
            candidate: "c".into(),
            sdp_mid: None,
            sdp_m_line_index: Some(0),
        }))
        .unwrap();
        out.send(Notice::Close).unwrap();
        let events = Mutex::new(Vec::new());
        bridge(
            Config::default(),
            tx,
            notices,
            Control::default(),
            watch::channel(true).1,
            |_| None,
            |name, data| events.lock().unwrap().push((name.to_owned(), data)),
        )
        .await;
        let log = events.into_inner().unwrap();
        assert_eq!(log[0].1["status"], "AwaitingConsent");
        assert_eq!(log[1].0, "session://consent-request");
        assert_eq!(log[1].1["guestName"], "B");
        assert_eq!(log[3].0, "webrtc://remote-sdp");
        assert_eq!(log[4].0, "webrtc://remote-candidate");
        assert_eq!(log[4].1["sdpMLineIndex"], 0);
    }
}
