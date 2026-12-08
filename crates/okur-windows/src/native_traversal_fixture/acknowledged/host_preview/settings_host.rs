//! Private Settings Center vertical entry. No document acquisition,
//! global interception, or modeled reader gestures. Keyboard interaction
//! belongs to the real okur-ui controls. The shared host and one original
//! native worker remain the only owners.
use super::{failure, join, PAUSE, ROUTE};
use crate::tts::sapi5::tagged::selected_owner::{
    catalog, NativeSelectedRoute, WindowsProfileOwner,
};
use okur_core::{
    semantic_contract::{ErrorCode, SessionId},
    settings::{
        selected_profile::{SelectedProfile, SelectedProfileControl},
        SpeechMode,
    },
    speech::InstalledVoice,
    AomNode, Role, VirtualBuffer,
};
use okur_runtime::{
    command_admission::{InputOwner, OutputAvailability},
    events::{document_publication::DocumentReadingBinding, EventSink, EventSource},
    hook::{HookCallback, KeyboardHook, SharedHookMode},
    host::{
        committed_reading::HostReading, Config, ExitReason, ExitSender, Exits, Platform,
        SharedReadingOwner,
    },
    settings_file::SettingsFolder,
    speech::{
        output_port::{HealthEvidence, HealthTicket, OutputPort},
        selected_profile::{ProfileControl, ProfileOwner},
        SilentSynthesizers,
    },
    RuntimeError,
};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{sync_channel, Receiver, SyncSender, TryRecvError},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

struct State {
    stop: AtomicBool,
    drained: AtomicBool,
    failed: AtomicBool,
    exit: ExitSender,
}
struct Initial {
    observed: SelectedProfile,
    catalog: Vec<InstalledVoice>,
}
struct Attached {
    sink: EventSink,
    port: OutputPort,
    owner: ProfileOwner,
}
struct Owner {
    state: Arc<State>,
    initial: Option<Initial>,
    attach: Option<SyncSender<Attached>>,
    control: Option<ProfileControl>,
}
impl SharedReadingOwner for Owner {
    fn attach(&mut self, sink: &EventSink, port: &OutputPort) -> Result<(), RuntimeError> {
        let initial = self
            .initial
            .take()
            .ok_or_else(|| RuntimeError::Speech("selected profile already attached".into()))?;
        let attach = self
            .attach
            .take()
            .ok_or_else(|| RuntimeError::Speech("original profile worker unavailable".into()))?;
        let owner = ProfileOwner::new(port.clone(), initial.observed, initial.catalog)
            .map_err(|e| RuntimeError::Speech(e.to_string()))?;
        let control = owner.control();
        attach
            .try_send(Attached {
                sink: sink.clone(),
                port: port.clone(),
                owner,
            })
            .map_err(|_| RuntimeError::Speech("original profile owner handoff failed".into()))?;
        self.control = Some(control);
        Ok(())
    }
    fn selected_profile_control(&mut self) -> Option<Box<dyn SelectedProfileControl>> {
        self.control
            .as_ref()
            .map(|control| Box::new(control.clone()) as Box<dyn SelectedProfileControl>)
    }
    fn ready_binding(&mut self) -> Result<Option<Arc<DocumentReadingBinding>>, ErrorCode> {
        Ok(None)
    }
    fn poll(&mut self, reading: Option<&mut HostReading>) -> Result<(), ErrorCode> {
        if reading.is_some() {
            return Err(ErrorCode::Unsupported);
        }
        if self.state.failed.load(Ordering::Acquire) {
            return Err(ErrorCode::Fault);
        }
        Ok(())
    }
    fn native_drained(&mut self, _: Option<&HostReading>) -> Result<bool, ErrorCode> {
        Ok(self.state.drained.load(Ordering::Acquire))
    }
}

/// Hold the host's sole input token without installing any OS hook or
/// offering reader gestures. This is not native physical input evidence.
#[derive(Default)]
struct UiInput(Mutex<Option<InputOwner>>);
impl KeyboardHook for UiInput {
    fn start(&mut self, _: HookCallback) -> Result<(), RuntimeError> {
        Err(RuntimeError::Hook(
            "legacy input prohibited in selected settings".into(),
        ))
    }
    fn supports_shared_admission(&self) -> bool {
        true
    }
    fn shared_hook_mode(&self) -> SharedHookMode {
        SharedHookMode::TypedFocus
    }
    fn start_shared(&mut self, owner: InputOwner) -> Result<(), RuntimeError> {
        let slot = self
            .0
            .get_mut()
            .map_err(|_| RuntimeError::Hook("settings input owner poisoned".into()))?;
        if slot.is_some() {
            return Err(RuntimeError::Hook("duplicate settings input owner".into()));
        }
        *slot = Some(owner);
        Ok(())
    }
    fn stop(&mut self) -> Result<(), RuntimeError> {
        drop(
            self.0
                .get_mut()
                .map_err(|_| RuntimeError::Hook("settings input owner poisoned".into()))?
                .take(),
        );
        Ok(())
    }
    fn is_active(&self) -> bool {
        self.0.lock().is_ok_and(|slot| slot.is_some())
    }
}

struct Source {
    state: Arc<State>,
    worker: Option<JoinHandle<Result<(), String>>>,
    start: Option<SyncSender<EventSink>>,
    ready: Mutex<Receiver<Result<(), String>>>,
    stop_result: Option<bool>,
}
impl EventSource for Source {
    fn start(&mut self, sink: EventSink) -> Result<(), RuntimeError> {
        if self.state.stop.load(Ordering::Acquire) || self.stop_result.is_some() {
            return Err(RuntimeError::EventSource(
                "original profile worker stopped".into(),
            ));
        }
        self.start
            .take()
            .ok_or_else(|| RuntimeError::EventSource("original profile start absent".into()))?
            .try_send(sink)
            .map_err(|_| RuntimeError::EventSource("original profile start failed".into()))?;
        self.ready
            .get_mut()
            .map_err(|_| RuntimeError::EventSource("profile readiness poisoned".into()))?
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| RuntimeError::EventSource("original profile startup deadline".into()))?
            .map_err(RuntimeError::EventSource)
    }
    fn stop(&mut self) -> Result<(), RuntimeError> {
        self.state.stop.store(true, Ordering::Release);
        drop(self.start.take());
        if let Some(success) = self.stop_result {
            return if success {
                Ok(())
            } else {
                Err(RuntimeError::EventSource(
                    "original profile stop unresolved".into(),
                ))
            };
        }
        let result = join(&mut self.worker);
        self.stop_result = Some(result.is_ok());
        if result.is_err() {
            self.state.failed.store(true, Ordering::Release);
        }
        result
    }
    fn is_active(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|worker| !worker.is_finished())
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        if self.stop_result.is_none() {
            if let Err(error) = self.stop() {
                eprintln!("original selected profile finalization failed: {error}");
            }
        }
    }
}

fn wait_original<T>(
    rx: &Receiver<T>,
    state: &State,
    sink: Option<&EventSink>,
    deadline: Instant,
) -> Result<Option<T>, String> {
    loop {
        if state.stop.load(Ordering::Acquire) || sink.is_some_and(EventSink::is_closed) {
            return Ok(None);
        }
        match rx.try_recv() {
            Ok(value) => return Ok(Some(value)),
            Err(TryRecvError::Disconnected) => return Ok(None),
            Err(TryRecvError::Empty) => {}
        }
        if Instant::now() >= deadline {
            return Err("original profile startup handoff deadline".into());
        }
        thread::sleep(PAUSE);
    }
}
fn empty_inventory(port: &OutputPort) -> Result<bool, ErrorCode> {
    let counts = port.accounting()?;
    Ok(counts.entries == 0
        && counts.rendering == 0
        && counts.charged_bytes == 0
        && counts.native_backing_bytes == 0)
}
fn finish(owner: &mut WindowsProfileOwner, port: &OutputPort, state: &State) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match empty_inventory(port).and_then(|empty| owner.finish(empty)) {
            Ok(true) => {
                state.drained.store(true, Ordering::Release);
                return Ok(());
            }
            Ok(false) | Err(ErrorCode::Busy) => {}
            Err(error) => return Err(failure(error)),
        }
        if Instant::now() >= deadline {
            return Err("original profile native drain unestablished".into());
        }
        thread::sleep(PAUSE);
    }
}
fn renew(
    owner: &WindowsProfileOwner,
    port: &OutputPort,
    pending: &mut Option<(HealthTicket, HealthEvidence)>,
    last: &mut Option<Instant>,
) -> Result<(), ErrorCode> {
    if pending.is_none() && last.is_none_or(|time| time.elapsed() >= Duration::from_millis(70)) {
        let ticket = port.health_ticket()?;
        owner.current().ok_or(ErrorCode::Stale)?.health()?;
        *pending = Some((
            ticket,
            HealthEvidence::SelectedUsable {
                observed_at: Instant::now(),
            },
        ));
    }
    if let Some((ticket, evidence)) = *pending {
        let output = port.report_health(ticket, evidence)?;
        if output.availability != OutputAvailability::Usable {
            return Err(ErrorCode::Stale);
        }
        *pending = None;
        if let HealthEvidence::SelectedUsable { observed_at } = evidence {
            *last = Some(observed_at);
        }
    }
    Ok(())
}
fn worker(
    state: &State,
    requested: SelectedProfile,
    preflight: &SyncSender<Result<Initial, String>>,
    attach: &Receiver<Attached>,
    start: &Receiver<EventSink>,
    ready: &SyncSender<Result<(), String>>,
) -> Result<(), String> {
    let _mta = crate::com::Mta::enter().map_err(failure)?;
    if state.stop.load(Ordering::Acquire) {
        return Err("original profile preflight retired".into());
    }
    let initial = NativeSelectedRoute::open(&requested, ROUTE)?;
    let catalog = match catalog() {
        Ok(catalog) => catalog,
        Err(error) => {
            initial.finish().map_err(failure)?;
            return Err(failure(error));
        }
    };
    let metadata = Initial {
        observed: initial.observed().clone(),
        catalog,
    };
    if preflight.try_send(Ok(metadata)).is_err() {
        initial.finish().map_err(failure)?;
        state.drained.store(true, Ordering::Release);
        return Ok(());
    }
    let startup_deadline = Instant::now() + Duration::from_secs(10);
    let attached = match wait_original(attach, state, None, startup_deadline) {
        Ok(Some(attached)) => attached,
        other => {
            initial.finish().map_err(failure)?;
            state.drained.store(true, Ordering::Release);
            return other.map(|_| ());
        }
    };
    let Attached { sink, port, owner } = attached;
    let mut owner = WindowsProfileOwner::attached(port.clone(), initial, owner);
    match wait_original(start, state, Some(&sink), startup_deadline) {
        Ok(Some(_)) => {}
        other => {
            finish(&mut owner, &port, state)?;
            return other.map(|_| ());
        }
    }
    let mut pending_health = None;
    let mut last_health = None;
    let result = (|| -> Result<(), String> {
        while last_health.is_none() {
            if state.stop.load(Ordering::Acquire) || sink.is_closed() {
                return Err("original selected profile startup retired".into());
            }
            match renew(&owner, &port, &mut pending_health, &mut last_health) {
                Ok(()) | Err(ErrorCode::Busy) => {}
                Err(error) => return Err(failure(error)),
            }
            if Instant::now() >= startup_deadline {
                return Err("original profile health startup deadline".into());
            }
            if last_health.is_none() {
                thread::sleep(PAUSE);
            }
        }
        ready.try_send(Ok(())).map_err(failure)?;
        while !state.stop.load(Ordering::Acquire) && !sink.is_closed() {
            let empty = match empty_inventory(&port) {
                Ok(empty) => empty,
                Err(ErrorCode::Busy) => {
                    thread::sleep(PAUSE);
                    continue;
                }
                Err(error) => return Err(failure(error)),
            };
            if !empty {
                owner.disarm();
                return Err("unexpected native output inventory in settings-only scope".into());
            }
            if let Err(error) = owner.poll(true) {
                if error != ErrorCode::Busy {
                    // The exact shared failure is available to the UI;
                    // no automatic replay, fallback or new output.
                    eprintln!("selected native profile transaction refused or uncertain: {error}");
                }
            }
            if owner.accepting_output() {
                match renew(&owner, &port, &mut pending_health, &mut last_health) {
                    Ok(()) | Err(ErrorCode::Busy) => {}
                    Err(error) => {
                        eprintln!("original selected profile health lost: {error}");
                        owner.disarm();
                    }
                }
            } else {
                pending_health = None;
                last_health = None;
            }
            thread::sleep(PAUSE);
        }
        Ok(())
    })();
    let drained = finish(&mut owner, &port, state);
    result.and(drained)
}

/// Await W2's explicit existing Settings Center startup entry before
/// exposing a command. This scope has no global interception or live
/// document authority, and accepts only an explicit private settings file.
pub(crate) async fn run(private_settings: PathBuf) -> Result<(), String> {
    if !private_settings.is_dir() || !private_settings.join("settings.toml").is_file() {
        return Err("explicit existing private settings fixture required".into());
    }
    let folder = SettingsFolder::at(private_settings);
    let layers = folder.load();
    if !layers.applications.is_empty()
        || !layers.sites.is_empty()
        || !layers.session.is_empty()
        || !layers.until_focus_moves.is_empty()
    {
        return Err("private selected profile requires global-only settings".into());
    }
    let settings = layers.resolve(None, None);
    if settings.speech_mode != SpeechMode::Full {
        return Err("selected route probe requires explicit full speech mode".into());
    }
    let requested = SelectedProfile::from_voice(&settings.voice).map_err(failure)?;
    let exits = Exits::new();
    let state = Arc::new(State {
        stop: AtomicBool::new(false),
        drained: AtomicBool::new(false),
        failed: AtomicBool::new(false),
        exit: exits.sender(),
    });
    let (pre_tx, pre_rx) = sync_channel(1);
    let (attach_tx, attach_rx) = sync_channel(1);
    let (start_tx, start_rx) = sync_channel(1);
    let (ready_tx, ready_rx) = sync_channel(1);
    let worker_state = state.clone();
    let thread = thread::spawn(move || {
        let result = worker(
            &worker_state,
            requested,
            &pre_tx,
            &attach_rx,
            &start_rx,
            &ready_tx,
        );
        if let Err(error) = &result {
            let _ = pre_tx.try_send(Err(error.clone()));
            let _ = ready_tx.try_send(Err(error.clone()));
            worker_state.failed.store(true, Ordering::Release);
            worker_state.exit.send(ExitReason::RuntimeFault);
        }
        result
    });
    let mut source = Source {
        state: state.clone(),
        worker: Some(thread),
        start: Some(start_tx),
        ready: Mutex::new(ready_rx),
        stop_result: None,
    };
    let initial = match pre_rx.recv_timeout(Duration::from_secs(35)) {
        Ok(Ok(initial)) => initial,
        result => {
            drop(pre_rx);
            drop(attach_tx);
            let error = match result {
                Ok(Err(error)) => error,
                Err(error) => failure(error),
                Ok(Ok(_)) => "unreachable profile preflight result".into(),
            };
            source
                .stop()
                .map_err(|stop| format!("{error}; original profile stop failed: {stop}"))?;
            return Err(error);
        }
    };
    drop(pre_rx);
    let platform = Platform {
        keyboard_hook: Box::new(UiInput::default()),
        event_source: Box::new(source),
        synthesizers: Arc::new(SilentSynthesizers),
        ui_spawner: Box::new(crate::ui_spawner::WindowsUiSpawner::for_this_process()),
        actions: None,
        clock: None,
        sounds: None,
        start_options: None,
    };
    let config = Config {
        settings,
        layers,
        settings_folder: Some(folder),
        first_start: false,
        speech_log: None,
        buffer: VirtualBuffer::from_aom(&AomNode::new(0, Role::Document)),
        is_fixture: false,
        console: false,
    };
    let reason = okur_runtime::host::run_with_shared_reading(
        platform,
        config,
        exits,
        SessionId::FIRST,
        ROUTE,
        Box::new(Owner {
            state: state.clone(),
            initial: Some(initial),
            attach: Some(attach_tx),
            control: None,
        }),
    )
    .await
    .map_err(failure)?;
    if !matches!(reason, ExitReason::Interrupted | ExitReason::Command)
        || state.failed.load(Ordering::Acquire)
        || !state.drained.load(Ordering::Acquire)
    {
        return Err(format!(
            "selected profile host stopped without exact drain: {reason:?}"
        ));
    }
    Ok(())
}
