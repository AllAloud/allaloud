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
    settings::selected_profile::{SelectedProfile, SelectedProfileControl},
    speech::InstalledVoice,
    AomNode, Role, VirtualBuffer,
};
use okur_runtime::{
    command_admission::OutputAvailability,
    events::{document_publication::DocumentReadingBinding, EventSink, EventSource},
    hook::{HookCallback, KeyboardHook},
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
            .map_err(|e| RuntimeError::Speech(format!("{e:?}")))?;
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

/// No input owner and no OS hook. The explicit shared settings host
/// never calls this legacy-mode placeholder. An accidental invocation
/// is a failure, not simulated TypedFocus or passive input authority.
struct NoSettingsHook;
impl KeyboardHook for NoSettingsHook {
    fn start(&mut self, _: HookCallback) -> Result<(), RuntimeError> {
        Err(RuntimeError::Hook(
            "settings-only scope has no keyboard hook".into(),
        ))
    }
    fn stop(&mut self) -> Result<(), RuntimeError> {
        Err(RuntimeError::Hook(
            "settings-only scope has no keyboard hook".into(),
        ))
    }
    fn is_active(&self) -> bool {
        false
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
pub(super) fn empty_inventory(port: &OutputPort) -> Result<bool, ErrorCode> {
    let counts = port.accounting()?;
    Ok(counts.entries == 0
        && counts.rendering == 0
        && counts.charged_bytes == 0
        && counts.native_backing_bytes == 0)
}
fn finish(
    owner: &mut WindowsProfileOwner,
    port: &OutputPort,
    drained: &AtomicBool,
) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match empty_inventory(port).and_then(|empty| owner.finish(empty)) {
            Ok(true) => {
                drained.store(true, Ordering::Release);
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
// A stale shared ledger receipt racing an already retired host is not
// evidence that the native selected voice failed. Never retry that receipt.
// Native errors and stale receipts while the host is live remain failures.
fn live_ledger<T>(
    result: Result<T, ErrorCode>,
    current: &dyn Fn() -> bool,
) -> Result<Option<T>, ErrorCode> {
    match result {
        Err(ErrorCode::Stale) if !current() => Ok(None),
        other => other.map(Some),
    }
}

fn renew(
    owner: &WindowsProfileOwner,
    port: &OutputPort,
    pending: &mut Option<(HealthTicket, HealthEvidence)>,
    last: &mut Option<Instant>,
    current: &dyn Fn() -> bool,
) -> Result<bool, ErrorCode> {
    if !current() {
        *pending = None;
        return Ok(false);
    }
    if pending.is_none() && last.is_none_or(|time| time.elapsed() >= Duration::from_millis(70)) {
        let Some(ticket) = live_ledger(port.health_ticket(), current)? else {
            return Ok(false);
        };
        if !current() {
            return Ok(false);
        }
        // Do not classify native health loss as an expected ledger retirement.
        owner.current().ok_or(ErrorCode::Stale)?.health()?;
        *pending = Some((
            ticket,
            HealthEvidence::SelectedUsable {
                observed_at: Instant::now(),
            },
        ));
    }
    if let Some((ticket, evidence)) = *pending {
        if !current() {
            *pending = None;
            return Ok(false);
        }
        let Some(output) = live_ledger(port.report_health(ticket, evidence), current)? else {
            *pending = None;
            return Ok(false);
        };
        if output.availability != OutputAvailability::Usable {
            if !current() {
                *pending = None;
                return Ok(false);
            }
            return Err(ErrorCode::Stale);
        }
        *pending = None;
        if let HealthEvidence::SelectedUsable { observed_at } = evidence {
            *last = Some(observed_at);
        }
    }
    Ok(true)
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
    let initial = NativeSelectedRoute::open_while(&requested, ROUTE, &|| {
        !state.stop.load(Ordering::Acquire)
    })?;
    let catalog = match catalog() {
        Ok(catalog) => catalog,
        Err(error) => {
            initial.finish().map_err(failure)?;
            return Err(failure(error));
        }
    };
    eprintln!(
        "private_settings_initial_profile_json {}",
        serde_json::json!({
            "voice_id": initial.observed().voice_id,
            "rate": initial.observed().rate,
            "volume": initial.observed().volume,
        })
    );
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
            finish(&mut owner, &port, &state.drained)?;
            return other.map(|_| ());
        }
    }
    drive_attached_modal(
        owner,
        &port,
        &|| !state.stop.load(Ordering::Acquire) && !sink.is_closed(),
        startup_deadline,
        || ready.try_send(Ok(())).map_err(failure),
        &state.drained,
    )
}

/// Service the already attached exact selected route on its original MTA.
/// This function owns no thread, input hook, document or second scheduler.
/// The caller must independently retire any prior document and native
/// output before entry. Readiness follows fresh original health, not UI
/// construction or an empty shared queue alone.
pub(super) fn drive_attached_modal(
    mut owner: WindowsProfileOwner,
    port: &OutputPort,
    current: &dyn Fn() -> bool,
    startup_deadline: Instant,
    ready: impl FnOnce() -> Result<(), String>,
    drained: &AtomicBool,
) -> Result<(), String> {
    let mut pending_health = None;
    let mut last_health = None;
    let result = (|| -> Result<(), String> {
        while last_health.is_none() {
            if !current() {
                return Err("original selected profile startup retired".into());
            }
            if Instant::now() >= startup_deadline {
                return Err("original profile health startup deadline".into());
            }
            match empty_inventory(port) {
                Ok(true) => {}
                Ok(false) => return Err("original modal readiness charged".into()),
                Err(ErrorCode::Busy) => {
                    thread::sleep(PAUSE);
                    continue;
                }
                Err(error) => return Err(failure(error)),
            }
            match renew(&owner, port, &mut pending_health, &mut last_health, current) {
                Ok(true) | Err(ErrorCode::Busy) => {}
                Ok(false) => return Err("original selected profile startup retired".into()),
                Err(error) => return Err(failure(error)),
            }
            if Instant::now() >= startup_deadline {
                return Err("original profile health startup deadline".into());
            }
            if last_health.is_none() {
                thread::sleep(PAUSE);
            }
        }
        if !current() || !empty_inventory(port).map_err(failure)? {
            return Err("original profile modal readiness retired or charged".into());
        }
        ready()?;
        while current() {
            let empty = match empty_inventory(port) {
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
            if let Err(error) = owner.poll(true, current) {
                if error != ErrorCode::Busy {
                    // The exact shared failure is available to the UI;
                    // no automatic replay, fallback or new output.
                    eprintln!("selected native profile transaction refused or uncertain: {error}");
                }
            }
            if !current() {
                break;
            }
            if owner.accepting_output() {
                match renew(&owner, port, &mut pending_health, &mut last_health, current) {
                    Ok(true) | Err(ErrorCode::Busy) => {}
                    Ok(false) => break,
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
    let uncertain = owner.failed();
    let drained = finish(&mut owner, port, drained);
    result.and(drained).and_then(|()| {
        if uncertain {
            Err("selected profile session had an uncertain native effect or health loss".into())
        } else {
            Ok(())
        }
    })
}

// A deliberate fixture marker and explicit existing absolute directory
// prevent accidentally resolving the user's usual profile. Never follow
// a reparse point for the root, marker, settings or fixture children.
// The approved runner additionally establishes original private custody.
fn check_private_folder(path: &std::path::Path) -> Result<(), String> {
    use std::os::windows::fs::MetadataExt;
    const REPARSE_POINT: u32 = 0x400;
    const MARKER: &[u8] = b"allaloud-private-selected-settings-v1\n";
    fn ordinary(path: &std::path::Path, directory: bool) -> Result<(), String> {
        let metadata = std::fs::symlink_metadata(path).map_err(|_| "private fixture missing")?;
        if metadata.file_attributes() & REPARSE_POINT != 0
            || (directory && !metadata.is_dir())
            || (!directory && !metadata.is_file())
        {
            return Err("private fixture must not be a reparse point or wrong file type".into());
        }
        Ok(())
    }
    if !path.is_absolute() {
        return Err("explicit absolute private fixture directory required".into());
    }
    ordinary(path, true)?;
    let marker = path.join("allaloud-private-selected-settings.marker");
    ordinary(&marker, false)?;
    let mut bytes = Vec::new();
    use std::io::Read;
    std::fs::File::open(&marker)
        .map_err(|_| "private fixture marker unavailable")?
        .take((MARKER.len() + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "private fixture marker unreadable")?;
    if bytes != MARKER {
        return Err("exact private fixture marker required".into());
    }
    ordinary(&path.join("settings.toml"), false)?;
    for entry in std::fs::read_dir(path).map_err(|_| "private fixture directory unreadable")? {
        let entry = entry.map_err(|_| "private fixture entry unreadable")?;
        ordinary(&entry.path(), false)?;
    }
    Ok(())
}

pub(super) fn private_config(private_settings: PathBuf) -> Result<Config, String> {
    check_private_folder(&private_settings)?;
    let folder = SettingsFolder::at(private_settings);
    let layers = folder.load();
    let settings = layers.resolve(None, None);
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
    // Exact shared preflight runs before creating the native worker.
    // The shared host independently repeats this same validation.
    okur_runtime::host::validate_selected_settings_config(&config).map_err(failure)?;
    Ok(config)
}

/// Feature-gated private settings experiment; no ordinary product
/// activation, native input interception, document acquisition or fallback.
pub async fn run(private_settings: PathBuf, requested: SelectedProfile) -> Result<(), String> {
    let spawner = super::private_ui::PrivateUiSpawner::new(&private_settings)?;
    let config = private_config(private_settings)?;
    requested.validate().map_err(failure)?;
    if requested.voice_id.is_none()
        || SelectedProfile::from_voice(&config.settings.voice).map_err(failure)? != requested
    {
        return Err("private settings and independently requested profile differ".into());
    }
    // Establish a real console event receiver before any audible native
    // probe. The ordinary host installs its own stop listener only later.
    // Do not spawn a second input or console worker.
    let mut console_stop = tokio::signal::windows::ctrl_c().map_err(failure)?;
    let exits = Exits::new();
    let early_exit = exits.sender();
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
    let preflight = async {
        let deadline = Instant::now() + Duration::from_secs(35);
        loop {
            match pre_rx.try_recv() {
                Ok(result) => return result,
                Err(TryRecvError::Disconnected) => {
                    return Err("original profile preflight disconnected".into())
                }
                Err(TryRecvError::Empty) => {}
            }
            if Instant::now() >= deadline {
                return Err("original profile preflight deadline".into());
            }
            tokio::time::sleep(PAUSE).await;
        }
    };
    let preflight = tokio::select! {
        biased;
        _ = console_stop.recv() => Err("original profile preflight console stop".into()),
        result = preflight => result,
    };
    let initial = match preflight {
        Ok(initial) => initial,
        Err(error) => {
            state.stop.store(true, Ordering::Release);
            drop(pre_rx);
            drop(attach_tx);
            source
                .stop()
                .map_err(|stop| format!("{error}; original profile stop failed: {stop}"))?;
            return Err(error);
        }
    };
    drop(pre_rx);
    let platform = Platform {
        keyboard_hook: Box::new(NoSettingsHook),
        event_source: Box::new(source),
        synthesizers: Arc::new(SilentSynthesizers),
        ui_spawner: Box::new(spawner),
        actions: None,
        clock: None,
        sounds: None,
        start_options: None,
    };
    let host = okur_runtime::host::run_with_selected_settings(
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
    );
    tokio::pin!(host);
    let reason = tokio::select! {
        biased;
        event = console_stop.recv() => {
            // The same original host stop path owns retirement. A signal
            // arriving in the preflight/startup handoff cannot be lost.
            early_exit.send(if event.is_some() { ExitReason::Interrupted } else { ExitReason::RuntimeFault });
            host.await
        }
        result = &mut host => result,
    }.map_err(failure)?;
    if !matches!(reason, ExitReason::Command)
        || state.failed.load(Ordering::Acquire)
        || !state.drained.load(Ordering::Acquire)
    {
        return Err(format!(
            "selected profile host stopped without exact drain: {reason:?}"
        ));
    }
    eprintln!("private settings-only original modal owner drained after Command");
    Ok(())
}

#[cfg(test)]
mod native_settings_host_tests {
    use super::*;

    fn state() -> Arc<State> {
        Arc::new(State {
            stop: AtomicBool::new(false),
            drained: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            exit: Exits::new().sender(),
        })
    }

    fn unstarted(
        state: Arc<State>,
        worker: impl FnOnce(Receiver<EventSink>) -> Result<(), String> + Send + 'static,
    ) -> Source {
        let (start, receive) = sync_channel(1);
        let (_ready, ready) = sync_channel(1);
        Source {
            state,
            worker: Some(thread::spawn(move || worker(receive))),
            start: Some(start),
            ready: Mutex::new(ready),
            stop_result: None,
        }
    }

    #[test]
    fn native_settings_host_shutdown_stale_ledger_is_not_live_health_loss() {
        let live = AtomicBool::new(true);
        let current = || live.load(Ordering::Acquire);
        assert_eq!(
            live_ledger::<()>(Err(ErrorCode::Stale), &current),
            Err(ErrorCode::Stale)
        );
        // An already acquired ticket can become stale when the host retires.
        live.store(false, Ordering::Release);
        assert_eq!(live_ledger::<()>(Err(ErrorCode::Stale), &current), Ok(None));
        assert_eq!(
            live_ledger::<()>(Err(ErrorCode::Fault), &current),
            Err(ErrorCode::Fault)
        );
        assert_eq!(
            live_ledger::<()>(Err(ErrorCode::Busy), &current),
            Err(ErrorCode::Busy)
        );
        assert_eq!(live_ledger(Ok(7), &current), Ok(Some(7)));
    }

    #[test]
    fn native_settings_host_original_unstarted_source_is_joined() -> Result<(), String> {
        let state = state();
        let observed = state.clone();
        let mut source = unstarted(state.clone(), move |receive| {
            assert!(receive.recv().is_err());
            assert!(observed.stop.load(Ordering::Acquire));
            observed.drained.store(true, Ordering::Release);
            Ok(())
        });
        source.stop().map_err(failure)?;
        assert!(source.worker.is_none() && state.drained.load(Ordering::Acquire));
        assert!(!state.failed.load(Ordering::Acquire));
        source.stop().map_err(failure)?;
        Ok(())
    }

    #[test]
    fn native_settings_host_original_failed_worker_stays_failed() {
        let state = state();
        let mut source = unstarted(state.clone(), |_| {
            Err("controlled original worker failure".into())
        });
        assert!(source.stop().is_err());
        assert!(source.worker.is_none() && state.failed.load(Ordering::Acquire));
        assert!(!state.drained.load(Ordering::Acquire));
        assert!(source.stop().is_err());
    }

    #[test]
    fn native_settings_host_no_hook_has_no_input_authority() {
        let mut hook = NoSettingsHook;
        assert!(!hook.supports_shared_admission());
        assert!(!hook.is_active());
        assert!(hook.stop().is_err());
    }

    #[test]
    fn native_settings_host_requires_exact_private_marker() -> Result<(), String> {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(failure)?
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "allaloud-settings-marker-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir(&path).map_err(failure)?;
        let _cleanup = Cleanup(path.clone());
        std::fs::write(
            path.join("settings.toml"),
            b"[voice]\nsynthesizer = \"sapi5\"\n",
        )
        .map_err(failure)?;
        assert!(check_private_folder(&path).is_err());
        let marker = path.join("allaloud-private-selected-settings.marker");
        std::fs::write(&marker, b"wrong marker").map_err(failure)?;
        assert!(check_private_folder(&path).is_err());
        std::fs::write(&marker, b"allaloud-private-selected-settings-v1\n").map_err(failure)?;
        check_private_folder(&path)?;
        std::fs::create_dir(path.join("unexpected")).map_err(failure)?;
        assert!(check_private_folder(&path).is_err());
        assert!(check_private_folder(std::path::Path::new("relative")).is_err());
        Ok(())
    }
}
