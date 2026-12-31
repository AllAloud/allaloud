//! AllAloud Linux Control Center & isolated Settings Preview built on the
//! single canonical `CanonicalSettingsController` (`allaloud-runtime`), real
//! persistent `NativeReaderRuntime` (`LinuxLiveRuntimeControl`), real local
//! Speech Dispatcher / eSpeak NG voice catalog (`allaloud-linux`), and the native
//! GTK 4 `allaloud-ui` helper over `ToUi`/`FromUi` JSON lines.
//!
//! Safety guarantees:
//! - Starts strictly OFF by default until the user explicitly starts a session.
//! - Never auto-starts merely because AT-SPI2 or X11 access is available.
//! - Clearly differentiates unsupported environments (e.g. Wayland without
//!   compositor keyboard consent), valid X11 reader sessions, and
//!   qualification-only diagnostic modes.
//! - Independent lock-free `emergency_stop()` immediately revokes
//!   `X11InputAuthority` fail-open and retires `SessionGate` outside any worker
//!   lock even when the worker thread is wedged (`<300ms` verified).

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use allaloud_core::input::{Key, KeyAction, KeyEvent, Modifiers};
use allaloud_core::settings::multilingual::{Language as ConfigLanguage, Mode, Provider};
use allaloud_core::settings::Settings;
use allaloud_linux::atspi_bus::{process_launch_epoch_ms, AtspiBusClient, AtspiSensitivity};
use allaloud_linux::atspi_events::AtspiMetadataEvent;
use allaloud_linux::runtime_adapter::{
    LinuxForegroundDiscovery, LinuxInputSafety, LinuxPerAppSubscriptions,
};
use allaloud_linux::speech_ssip::{
    enumerate_ssip_catalog, LinuxSpeechDispatcherSink, LinuxSpeechMode,
};
use allaloud_linux::wayland_probe::{assess_wayland_and_session, WaylandCapabilityAssessment};
use allaloud_linux::x11_safety::{query_x11_foreground, X11InputAuthority, X11ScopedKeyHook};
use allaloud_runtime::document_sync::DocumentIdentity;
use allaloud_runtime::lifecycle::{
    AppIdentity, DailyLifecyclePolicy, EmergencyReason, SessionOwnerRegistry,
};
use allaloud_runtime::native_reader::{upstream_metadata_event, NativeReaderRuntime};
use allaloud_runtime::settings_controller::{
    CanonicalIsolatedProfile, CanonicalSettingsController, ProfileLoadStatus,
    RuntimeReadinessSummary, RuntimeSessionControlPort, RuntimeSessionControlState,
    SingleOwnerTestSessionControl,
};
use allaloud_runtime::speech::multilingual::{
    canonical_multilingual_settings, resolve_with_safe_fallback, Admission, Availability,
    MultilingualSpeechPipeline, OwnedCatalogVoice, SpeechKind,
};
use allaloud_runtime::web_dialogs::{ElementCategory, WebToolAction};
use allaloud_runtime::SessionGate;
use allaloud_ui_model::{decode, encode, ControlKind, FromUi, ToUi, Value};

fn build_linux_readiness(
    assessment: &WaylandCapabilityAssessment,
    catalog: &[OwnedCatalogVoice],
    persistent: bool,
    live_beta: bool,
    diagnostic_mode: bool,
) -> RuntimeReadinessSummary {
    let local_total = catalog.iter().filter(|v| v.is_verified_local()).count();
    let remote_blocked = catalog
        .iter()
        .filter(|v| v.availability == Availability::RemoteOnly)
        .count();
    let en = catalog
        .iter()
        .filter(|v| {
            v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::English)
        })
        .count();
    let he = catalog
        .iter()
        .filter(|v| v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::Hebrew))
        .count();
    let ru = catalog
        .iter()
        .filter(|v| {
            v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::Russian)
        })
        .count();
    let mode_summary = if diagnostic_mode {
        "Qualification-only diagnostic mode (isolated non-audible capture) — Off by default; not an interactive desktop install."
            .into()
    } else if live_beta {
        if persistent {
            "AllAloud Linux Private Beta Control Center (X11 vertical slice) — Off by default; settings persist only in the isolated AllAloud folder."
                .into()
        } else {
            "AllAloud Linux Private Beta Control Center (X11 vertical slice) — Off by default; in-memory session settings discard on close."
                .into()
        }
    } else if persistent {
        "Isolated Linux settings preview — live reader inactive; changes write only to the marked preview folder."
            .into()
    } else {
        "In-memory Linux settings preview — live reader inactive; changes discard on close.".into()
    };

    let session_label = format!(
        "{:?} (compositor: {:?}; AT-SPI2 bus: {})",
        assessment.classification.session_kind,
        assessment.classification.compositor,
        if assessment.dbus.atspi_bus_service_present {
            "reachable"
        } else {
            "unavailable"
        }
    );
    RuntimeReadinessSummary {
        mode_summary,
        permissions_and_voices: format!(
            "Desktop session: {session_label}. Speech provider: linux-speech-dispatcher. Verified offline local voices: {local_total} (EN {en}, HE {he}, RU {ru}); online-only blocked: {remote_blocked}."
        ),
        shortcuts_and_recovery:
            "Shortcuts: Tab/Shift+Tab navigate, Space toggle, Control interrupts speech, Esc Cancel/Forms exit, Enter Done. Orca stays active independently."
                .into(),
        unsupported_notice: if assessment.x11_vertical_slice_ready {
            "Off by default: pre-read AT-SPI2 privacy boundary, focus-bound fail-open X11 keyboard safety, no root/uinput, no autostart service, and no online voices."
                .into()
        } else {
            format!(
                "Unsupported environment for live keyboard capture: {} Ordinary desktop keyboard input remains strictly fail-open.",
                assessment.classification.guidance
            )
        },
    }
}

/// Only explicit, documented reader chords (and active Say All steering)
/// are admitted. All other keys are replayed to the focused application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProductivityCommand {
    SayAll,
    SayAllForward,
    SayAllBackward,
    SayAllPause,
    Interrupt,
    Clipboard(allaloud_runtime::l10n::ClipboardAction),
    ReadKey(Key, Modifiers),
    Rate(i32),
    Elements(ElementCategory),
    Find,
    FindNext,
    FindPrior,
    Time,
    PageSummary,
}
fn productivity_command(
    event: &KeyEvent,
    say_all: bool,
    virtual_document: bool,
    in_table: bool,
) -> Option<ProductivityCommand> {
    if !event.is_down {
        return None;
    }
    let m = &event.modifiers;
    if event.key == Key::Control {
        return Some(ProductivityCommand::Interrupt);
    }
    if m.ctrl && !m.alt && !m.win && !m.shift && !m.insert && !m.caps_lock {
        use allaloud_runtime::l10n::ClipboardAction;
        let cue = match event.key {
            Key::Alpha('C' | 'c') => Some(ClipboardAction::Copy),
            Key::Alpha('X' | 'x') => Some(ClipboardAction::Cut),
            Key::Alpha('V' | 'v') => Some(ClipboardAction::Paste),
            Key::Alpha('A' | 'a') => Some(ClipboardAction::SelectAll),
            Key::Alpha('Z' | 'z') => Some(ClipboardAction::Undo),
            _ => None,
        };
        if let Some(cue) = cue {
            return Some(ProductivityCommand::Clipboard(cue));
        }
    }
    if m.ctrl && m.alt && !m.win && !m.shift && !m.insert {
        match event.key {
            Key::PageUp => return Some(ProductivityCommand::Rate(1)),
            Key::PageDown => return Some(ProductivityCommand::Rate(-1)),
            Key::LeftArrow | Key::RightArrow | Key::UpArrow | Key::DownArrow if in_table => {
                return Some(ProductivityCommand::ReadKey(event.key, *m))
            }
            _ => {}
        }
    }
    if virtual_document
        && m.is_empty()
        && !m.shift
        && !m.caps_lock
        && matches!(
            event.key,
            Key::Alpha('H' | 'h' | 'U' | 'u' | 'R' | 'r' | 'T' | 't' | 'F' | 'f')
        )
    {
        return Some(ProductivityCommand::ReadKey(event.key, *m));
    }
    if m.alt || m.win {
        return None;
    }
    if say_all && m.is_empty() && !m.caps_lock && !m.shift {
        match event.key {
            Key::RightArrow => return Some(ProductivityCommand::SayAllForward),
            Key::LeftArrow => return Some(ProductivityCommand::SayAllBackward),
            _ => {}
        }
    }
    // Insert is the admitted desktop SR key. Unqualified laptop/CapsLock
    // capture remains pass-through rather than guessing settings.
    if !m.insert {
        return None;
    }
    match (event.key, m.ctrl, m.shift) {
        (Key::DownArrow, false, false) => Some(ProductivityCommand::SayAll),
        (Key::Alpha('P' | 'p'), false, true) if say_all => Some(ProductivityCommand::SayAllPause),
        (Key::F(7), false, false) if virtual_document => {
            Some(ProductivityCommand::Elements(ElementCategory::Links))
        }
        (Key::F(6), false, false) if virtual_document => {
            Some(ProductivityCommand::Elements(ElementCategory::Headings))
        }
        (Key::F(5), false, false) if virtual_document => {
            Some(ProductivityCommand::Elements(ElementCategory::FormControls))
        }
        (Key::Alpha('F' | 'f'), true, false) if virtual_document => Some(ProductivityCommand::Find),
        (Key::F(3), false, false) if virtual_document => Some(ProductivityCommand::FindNext),
        (Key::F(3), false, true) if virtual_document => Some(ProductivityCommand::FindPrior),
        (Key::F(12), false, false) => Some(ProductivityCommand::Time),
        (Key::Alpha('T' | 't') | Key::Tab | Key::UpArrow, false, false)
        | (Key::DownArrow, false, true) => Some(ProductivityCommand::ReadKey(event.key, *m)),
        (Key::Alpha('I' | 'i'), true, false) if virtual_document => {
            Some(ProductivityCommand::PageSummary)
        }
        _ => None,
    }
}

#[derive(Debug, Clone)]
struct ProductivityFocus {
    pid: u32,
    epoch: u64,
    window: u32,
    element: u64,
    generation: u64,
    app_epoch: u64,
    target_generation: u64,
    bus: String,
    path: String,
    virtual_document: bool,
    in_table: bool,
    say_all: bool,
}
struct ConfirmedKey {
    command: ProductivityCommand,
    focus: ProductivityFocus,
    pending: Arc<AtomicBool>,
}
impl Drop for ConfirmedKey {
    fn drop(&mut self) {
        self.pending.store(false, Ordering::Release);
    }
}

struct FocusValidation {
    focus: ProductivityFocus,
    answer: mpsc::SyncSender<bool>,
    deadline: Instant,
}

/// One bounded metadata verifier per session, never on the synchronous grab
/// thread. A wedged AT-SPI provider cannot stall later keyboard grabs.
fn spawn_focus_verifier() -> mpsc::SyncSender<FocusValidation> {
    let (tx, rx) = mpsc::sync_channel::<FocusValidation>(1);
    let _ = thread::Builder::new()
        .name("allaloud-linux-key-admission".into())
        .spawn(move || {
            let mut client = None;
            while let Ok(request) = rx.recv() {
                if Instant::now() >= request.deadline {
                    continue;
                }
                if client.is_none() {
                    client = AtspiBusClient::connect().ok();
                }
                let f = request.focus;
                let valid = query_x11_foreground().ok().flatten().is_some_and(|fg| {
                    fg.pid == f.pid && fg.launch_epoch_ms == f.epoch && fg.window_xid == f.window
                }) && client
                    .as_ref()
                    .is_some_and(|bus| bus.still_ordinary_focused(&f.bus, &f.path, f.pid, f.epoch))
                    && Instant::now() < request.deadline;
                let _ = request.answer.try_send(valid);
            }
        });
    tx
}

fn install_productivity_hook(
    window: u32,
    authority: Arc<X11InputAuthority>,
    focus: Arc<Mutex<Option<ProductivityFocus>>>,
    tx: mpsc::SyncSender<ConfirmedKey>,
    verifier: mpsc::SyncSender<FocusValidation>,
) -> Result<X11ScopedKeyHook, String> {
    let pending = Arc::new(AtomicBool::new(false));
    let callback_authority = Arc::clone(&authority);
    X11ScopedKeyHook::start_scoped_confirmed(
        window,
        authority,
        Box::new(move |event| {
            let start = Instant::now();
            let Some(binding) = focus.try_lock().ok().and_then(|slot| slot.clone()) else {
                return (KeyAction::PassThrough, None);
            };
            let Some(command) = productivity_command(
                &event,
                binding.say_all,
                binding.virtual_document,
                binding.in_table,
            ) else {
                return (KeyAction::PassThrough, None);
            };
            // Control is pass-through and stops speech without requesting
            // any content. Every other key must pass independent current-focus
            // validation before it is consumed or emits a clipboard cue.
            if command != ProductivityCommand::Interrupt {
                let (answer, checked) = mpsc::sync_channel(1);
                let deadline = start + Duration::from_millis(100);
                if verifier
                    .try_send(FocusValidation {
                        focus: binding.clone(),
                        answer,
                        deadline,
                    })
                    .is_err()
                    || checked
                        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                        .ok()
                        != Some(true)
                {
                    return (KeyAction::PassThrough, None);
                }
            }
            if callback_authority.snapshot().window_xid != binding.window
                || callback_authority.verify_live(
                    binding.pid,
                    binding.epoch,
                    binding.window,
                    binding.element,
                ) != Some(binding.generation)
                || start.elapsed() >= Duration::from_millis(140)
                || pending.swap(true, Ordering::AcqRel)
            {
                return (KeyAction::PassThrough, None);
            }
            let pass = matches!(
                command,
                ProductivityCommand::Interrupt | ProductivityCommand::Clipboard(_)
            );
            let delivery = ConfirmedKey {
                command,
                focus: binding,
                pending: Arc::clone(&pending),
            };
            let tx = tx.clone();
            (
                if pass {
                    KeyAction::PassThrough
                } else {
                    KeyAction::Consume
                },
                Some(Box::new(move || {
                    let _ = tx.try_send(delivery);
                })),
            )
        }),
    )
}

enum WorkerCommand {
    ReloadSettings(Box<Settings>),
    ToolUiEvent(FromUi),
    StopNormal,
}

pub(crate) enum LinuxUiLoopEvent {
    UiFromChild(FromUi),
    WorkerToUi(ToUi),
    #[allow(dead_code)]
    LiveVoiceRate(allaloud_core::settings::VoiceSettings),
    UiClosed,
}

struct ActiveWorker {
    tx: mpsc::SyncSender<WorkerCommand>,
    gate: Arc<SessionGate>,
    authority: Arc<X11InputAuthority>,
    emergency_flag: Arc<AtomicBool>,
    stopped_flag: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

/// Real production Linux runtime controller owning ONE persistent
/// `NativeReaderRuntime` worker thread on demand.
pub(crate) struct LinuxLiveRuntimeControl {
    scope_label: String,
    persistent_profile: bool,
    diagnostic_mode: bool,
    speech_mode: LinuxSpeechMode,
    scope_pid: Option<u32>,
    registry: Arc<SessionOwnerRegistry>,
    ui_tx: Option<mpsc::Sender<LinuxUiLoopEvent>>,
    ui_pid: Arc<AtomicU32>,
    state: RuntimeSessionControlState,
    active: Option<ActiveWorker>,
    next_session_id: u64,
    wedge_teardown_ms: u64,
}

impl LinuxLiveRuntimeControl {
    pub(crate) fn new(
        scope_label: impl Into<String>,
        persistent_profile: bool,
        diagnostic_mode: bool,
        speech_mode: LinuxSpeechMode,
        scope_pid: Option<u32>,
        registry: Arc<SessionOwnerRegistry>,
    ) -> Self {
        let mut ctrl = Self {
            scope_label: scope_label.into(),
            persistent_profile,
            diagnostic_mode,
            speech_mode,
            scope_pid,
            registry,
            ui_tx: None,
            ui_pid: Arc::new(AtomicU32::new(0)),
            state: RuntimeSessionControlState::Inactive,
            active: None,
            next_session_id: 1,
            wedge_teardown_ms: 0,
        };
        let _ = ctrl.recheck_readiness();
        ctrl
    }

    pub(crate) fn set_ui_event_sender(&mut self, tx: mpsc::Sender<LinuxUiLoopEvent>) {
        self.ui_tx = Some(tx);
    }

    pub(crate) fn set_wedge_teardown_ms(&mut self, ms: u64) {
        self.wedge_teardown_ms = ms;
    }

    fn reap_finished_worker(&mut self) {
        let finished = self
            .active
            .as_ref()
            .is_some_and(|w| w.stopped_flag.load(Ordering::Acquire));
        if finished {
            if let Some(mut worker) = self.active.take() {
                let _ = worker.authority.revoke_fail_open();
                worker.gate.retire();
                if let Some(h) = worker.join.take() {
                    let _ = h.join();
                }
            }
            if self.state.is_active() {
                self.state = RuntimeSessionControlState::StoppedCleanly;
            }
        }
    }
}

impl Drop for LinuxLiveRuntimeControl {
    fn drop(&mut self) {
        if self.active.is_some() {
            let _ = self.emergency_stop();
        }
    }
}

impl RuntimeSessionControlPort for LinuxLiveRuntimeControl {
    fn status(&self) -> RuntimeSessionControlState {
        if let Some(ref worker) = self.active {
            if worker.stopped_flag.load(Ordering::Acquire) {
                return RuntimeSessionControlState::StoppedCleanly;
            }
        }
        self.state.clone()
    }

    fn is_live_reader_runtime(&self) -> bool {
        !self.diagnostic_mode
    }

    fn recheck_readiness(&mut self) -> Option<RuntimeReadinessSummary> {
        self.reap_finished_worker();
        let assessment = assess_wayland_and_session();
        let catalog = enumerate_ssip_catalog(true).unwrap_or_default();
        let local_count = catalog.iter().filter(|v| v.is_verified_local()).count();
        let bus_ok = assessment.dbus.atspi_bus_service_present || AtspiBusClient::connect().is_ok();
        let x11_ok = assessment.classification.can_activate_x11_keyboard();
        if self.active.is_none() {
            if !x11_ok && self.scope_pid.is_none() {
                self.state = RuntimeSessionControlState::Unavailable {
                    reason: assessment.classification.guidance.clone(),
                };
            } else if !bus_ok {
                self.state = RuntimeSessionControlState::PermissionBlocked {
                    missing_permission: "AT-SPI2 accessibility bus".into(),
                    guidance:
                        "Start at-spi-bus-launcher / enable desktop screen-reader accessibility, then click Re-check."
                            .into(),
                };
            } else if local_count == 0 {
                self.state = RuntimeSessionControlState::Unavailable {
                    reason:
                        "No verified local Speech Dispatcher offline voices (e.g. espeak-ng) found."
                            .into(),
                };
            } else if matches!(
                self.state,
                RuntimeSessionControlState::PermissionBlocked { .. }
                    | RuntimeSessionControlState::Unavailable { .. }
            ) {
                self.state = RuntimeSessionControlState::Inactive;
            }
        }
        Some(build_linux_readiness(
            &assessment,
            &catalog,
            self.persistent_profile,
            true,
            self.diagnostic_mode,
        ))
    }

    fn test_voice(&mut self, settings: &Settings) -> Result<String, String> {
        self.reap_finished_worker();
        if self.active.is_some() {
            return Err("Stop the active AllAloud Linux session before running Test Voice.".into());
        }
        let sink = LinuxSpeechDispatcherSink::new(self.speech_mode.clone(), true)
            .map_err(|_| "Speech Dispatcher (SSIP) voice startup failed.".to_owned())?;
        let gate = SessionGate::new(900_003);
        let (mut pipe, _notices) =
            MultilingualSpeechPipeline::new(sink, gate, settings.voice.clone(), true)
                .map_err(|_| "No verified local Speech Dispatcher voice available.".to_owned())?;
        pipe.enqueue(
            SpeechKind::Ordinary,
            Admission::Ordinary,
            "AllAloud voice ready.",
            &[],
            &[],
            None,
            true,
        )
        .map_err(|_| "Speech Dispatcher voice test failed.".to_owned())?;
        Ok("Voice test submitted cleanly via Speech Dispatcher.".into())
    }

    fn start_bounded_test_session(&mut self, duration_secs: u64) -> Result<String, String> {
        self.start_with_settings(Some(duration_secs), &Settings::default())
    }

    fn start_with_settings(
        &mut self,
        duration_secs: Option<u64>,
        settings: &Settings,
    ) -> Result<String, String> {
        self.reap_finished_worker();
        if let Some(secs) = duration_secs {
            if !(1..=60).contains(&secs) {
                return Err("Refused: bounded session duration must be 1–60 seconds.".into());
            }
        }
        if self.active.is_some() {
            return Err("An AllAloud Linux reading session is already active.".into());
        }
        let assessment = assess_wayland_and_session();
        if !assessment.classification.can_activate_x11_keyboard() && self.scope_pid.is_none() {
            self.state = RuntimeSessionControlState::Unavailable {
                reason: assessment.classification.guidance.clone(),
            };
            return Err(format!("Refused: {}", assessment.classification.guidance));
        }
        if !(assessment.dbus.atspi_bus_service_present || AtspiBusClient::connect().is_ok()) {
            self.state = RuntimeSessionControlState::PermissionBlocked {
                missing_permission: "AT-SPI2 accessibility bus".into(),
                guidance: "Enable AT-SPI2 accessibility bus, then click Re-check.".into(),
            };
            return Err("Refused: AT-SPI2 accessibility bus is unavailable.".into());
        }
        if self.registry.is_owned() {
            return Err(
                "Refused: another runtime owner already holds the single session lease.".into(),
            );
        }

        self.state = RuntimeSessionControlState::Starting {
            scope: self.scope_label.clone(),
        };

        let sid = self.next_session_id;
        self.next_session_id = self.next_session_id.saturating_add(1).max(1);
        let gate = SessionGate::new(sid);
        let authority = Arc::new(X11InputAuthority::new());
        let emergency_flag = Arc::new(AtomicBool::new(false));
        let stopped_flag = Arc::new(AtomicBool::new(false));
        let (cmd_tx, cmd_rx) = mpsc::sync_channel::<WorkerCommand>(32);
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);

        let reg_clone = Arc::clone(&self.registry);
        let gate_clone = Arc::clone(&gate);
        let auth_clone = Arc::clone(&authority);
        let em_clone = Arc::clone(&emergency_flag);
        let st_clone = Arc::clone(&stopped_flag);
        let speech_mode = self.speech_mode.clone();
        let scope_pid = self.scope_pid;
        let initial_settings = settings.clone();
        let wedge_ms = self.wedge_teardown_ms;

        let ui_tx_clone = self.ui_tx.clone();
        let ui_pid = Arc::clone(&self.ui_pid);
        let handle = match thread::Builder::new()
            .name("allaloud-linux-runtime".into())
            .spawn(move || {
                let sink = match LinuxSpeechDispatcherSink::new(speech_mode, true) {
                    Ok(s) => s,
                    Err(_) => {
                        let _ = ready_tx.send(Err(
                            "Speech Dispatcher (SSIP) offline voice startup failed.".into(),
                        ));
                        st_clone.store(true, Ordering::Release);
                        return;
                    }
                };
                let mut discovery = match scope_pid {
                    Some(pid) => LinuxForegroundDiscovery::scoped_to_fixtures(vec![pid]),
                    None => LinuxForegroundDiscovery::live_x11_desktop(),
                };
                if let Some(pid) = scope_pid {
                    if let Some(ep) = process_launch_epoch_ms(pid) {
                        discovery.set_owned_fixture_target(Some(AppIdentity {
                            pid,
                            launch_epoch_ms: ep,
                            app_id: format!("linux-pid-{pid}"),
                        }));
                    }
                }
                let (ev_tx, ev_rx) = mpsc::sync_channel::<AtspiMetadataEvent>(128);
                let policy = DailyLifecyclePolicy {
                    opt_in_enabled: true,
                    ..DailyLifecyclePolicy::default()
                };
                let mut rt = match NativeReaderRuntime::new(
                    policy,
                    Arc::clone(&reg_clone),
                    Arc::clone(&gate_clone),
                    discovery,
                    LinuxPerAppSubscriptions::new(ev_tx),
                    LinuxInputSafety::new(Arc::clone(&auth_clone)),
                    sink,
                    initial_settings.voice.clone(),
                ) {
                    Ok((rt, _notices)) => rt,
                    Err(_) => {
                        let _ = ready_tx.send(Err(
                            "Failed to initialize NativeReaderRuntime with selected profile."
                                .into(),
                        ));
                        st_clone.store(true, Ordering::Release);
                        return;
                    }
                };
                rt.set_clock(Box::new(allaloud_linux::clock::LinuxClock));
                rt.set_typing_echo(initial_settings.typing_echo);
                if rt.start().is_err() {
                    let _ = ready_tx.send(Err("NativeReaderRuntime failed to start.".into()));
                    st_clone.store(true, Ordering::Release);
                    return;
                }
                let _ = ready_tx.send(Ok(()));

                let mut bus = AtspiBusClient::connect().ok();
                let started = Instant::now();
                let deadline = duration_secs.map(|s| started + Duration::from_secs(s));
                let mut last_elem = 0u64;
                let mut seq = 0u64;
                let (key_tx, key_rx) = mpsc::sync_channel::<ConfirmedKey>(1);
                let key_verifier = spawn_focus_verifier();
                let key_focus = Arc::new(Mutex::new(None::<ProductivityFocus>));
                let mut hook: Option<(u32, X11ScopedKeyHook)> = None;
                let mut last_epoch = 0u64;
                let mut last_document: Option<(String, String)> = None;
                let mut prior_focus: Option<ProductivityFocus> = None;
                let mut doc_dirty = true;
                let mut doc_revision = 0u64;
                let mut last_probe = Instant::now() - Duration::from_secs(1);
                loop {
                    if em_clone.load(Ordering::Acquire) || gate_clone.is_retired() {
                        break;
                    }
                    if let Some(dl) = deadline {
                        if Instant::now() >= dl {
                            break;
                        }
                    }
                    while let Ok(cmd) = cmd_rx.try_recv() {
                        match cmd {
                            WorkerCommand::StopNormal => {
                                let _ = rt.stop_normal();
                                let _ = auth_clone.revoke_fail_open();
                                st_clone.store(true, Ordering::Release);
                                return;
                            }
                            WorkerCommand::ReloadSettings(new_settings) => {
                                let _ = rt.reload_full_settings(&new_settings);
                            }
                            WorkerCommand::ToolUiEvent(ui_ev) => {
                                let allowed = rt.active_attachment().is_some_and(|att| {
                                    query_x11_foreground().ok().flatten().is_some_and(|fg|
                                        fg.pid == ui_pid.load(Ordering::Acquire)
                                        || (fg.pid == att.app.pid && fg.launch_epoch_ms == att.app.launch_epoch_ms
                                            && prior_focus.as_ref().is_some_and(|f| f.window == fg.window_xid)))
                                });
                                if !allowed || !assess_wayland_and_session().classification.can_activate_x11_keyboard() {
                                    rt.invalidate_native_document();
                                    continue;
                                }
                                let mut stale_document = false;
                                while let Ok(meta) = ev_rx.try_recv() {
                                    use allaloud_runtime::lifecycle::LifecycleEventKind;
                                    if rt.active_attachment().is_some_and(|att| meta.app_pid == att.app.pid && meta.subscription_id == att.subscription_id)
                                        && matches!(meta.kind, LifecycleEventKind::TextChanged | LifecycleEventKind::WindowOpened | LifecycleEventKind::Announcement) {
                                        stale_document = true;
                                    }
                                }
                                if stale_document { rt.invalidate_native_document(); doc_dirty = true; prior_focus = None; continue; }
                                if let Some((_disp, ui_msgs, action)) =
                                    rt.handle_web_tool_ui_event(&ui_ev)
                                {
                                    // Act only against the admitted app's exact live bus/path identity.
                                    if let Some(att) = rt.active_attachment().cloned() {
                                        if let Some(ref client) = bus {
                                            let target = match &action {
                                                WebToolAction::FocusNative { runtime_id, .. } | WebToolAction::ActivateNative { runtime_id, .. } => runtime_id.as_deref(),
                                                _ => None,
                                            };
                                            let restore_id = prior_focus.as_ref().and_then(|f|
                                                (f.pid == att.app.pid && f.epoch == att.app.launch_epoch_ms).then(|| format!("atspi|{}|{}", f.bus, f.path)));
                                            let requested = if action == WebToolAction::RestorePriorFocus { restore_id.as_deref() } else { target };
                                            if let Some((name, path)) = requested.and_then(|id| id.strip_prefix("atspi|")).and_then(|id| id.split_once('|')) {
                                                let same_app = client.belongs_to_live_application(name, path, att.app.pid, att.app.launch_epoch_ms);
                                                if same_app {
                                                    let result = if matches!(action, WebToolAction::ActivateNative { .. }) {
                                                        client.inspect_object_pre_read(name, path, att.app.pid, att.app.launch_epoch_ms).ok()
                                                            .filter(|snap| snap.sensitivity == AtspiSensitivity::Ordinary)
                                                            .and_then(|snap| snap.actions.iter().position(|action| matches!(action.to_ascii_lowercase().as_str(), "click" | "press" | "activate" | "toggle")))
                                                            .and_then(|i| i32::try_from(i).ok())
                                                            .map_or(allaloud_linux::atspi_bus::ActionOutcome::NotSupported, |i| client.do_action(name, path, att.app.pid, att.app.launch_epoch_ms, i))
                                                    } else {
                                                        client.grab_focus(name, path, att.app.pid, att.app.launch_epoch_ms)
                                                    };
                                                    if result != allaloud_linux::atspi_bus::ActionOutcome::Delivered {
                                                        let _ = rt.announce_unsupported_guidance("Native action unavailable.");
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if let Some(ref tx) = ui_tx_clone {
                                        for msg in ui_msgs {
                                            let _ = tx.send(LinuxUiLoopEvent::WorkerToUi(msg));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    for pending_msg in rt.drain_tool_ui_messages() {
                        if let Some(ref tx) = ui_tx_clone {
                            let _ = tx.send(LinuxUiLoopEvent::WorkerToUi(pending_msg));
                        }
                    }
                    let foreground = query_x11_foreground().ok().flatten();
                    let helper_owns_focus = foreground.as_ref().is_some_and(|f| f.pid == ui_pid.load(Ordering::Acquire));
                    if helper_owns_focus {
                        if !assess_wayland_and_session().classification.can_activate_x11_keyboard() {
                            rt.on_protected_observation();
                        }
                        // Tool UI is not a new reading source. Keep the admitted
                        // document, but immediately release all keyboard claims.
                        auth_clone.revoke_fail_open();
                        if let Ok(mut focus) = key_focus.lock() { *focus = None; }
                        if !rt.web_tools().is_open() {
                            rt.lifecycle_mut().suspend_with(allaloud_runtime::lifecycle::SuspendReason::NoForegroundApp);
                            prior_focus = None;
                        }
                    } else {
                        rt.poll_environment();
                        if let (Some(att), Some(fg)) = (rt.active_attachment().cloned(), foreground) {
                            if fg.pid == att.app.pid && fg.launch_epoch_ms == att.app.launch_epoch_ms {
                                if last_epoch != att.app_epoch || hook.as_ref().is_none_or(|(window, _)| *window != fg.window_xid) {
                                    auth_clone.revoke_fail_open();
                                    hook = None;
                                    if let Ok(mut focus) = key_focus.lock() { *focus = None; }
                                    rt.lifecycle_mut().input_safety_mut().set_scoped_window_xid(fg.window_xid);
                                    last_elem = 0; last_epoch = att.app_epoch; last_document = None; prior_focus = None; doc_dirty = true;
                                    last_probe = Instant::now() - Duration::from_secs(1);
                                    if let Ok(h) = install_productivity_hook(fg.window_xid, Arc::clone(&auth_clone), Arc::clone(&key_focus), key_tx.clone(), key_verifier.clone()) {
                                        hook = Some((fg.window_xid, h));
                                    }
                                }
                                let mut requested_probe = false;
                                while let Ok(meta) = ev_rx.try_recv() {
                                    if meta.app_pid != att.app.pid || meta.subscription_id != att.subscription_id { continue; }
                                    requested_probe = true;
                                    use allaloud_runtime::lifecycle::LifecycleEventKind;
                                    if matches!(meta.kind, LifecycleEventKind::TextChanged | LifecycleEventKind::WindowActivated | LifecycleEventKind::WindowOpened | LifecycleEventKind::WindowClosed | LifecycleEventKind::Announcement | LifecycleEventKind::FocusChanged) { doc_dirty = true; }
                                    let ev = upstream_metadata_event(&att, meta.sequence, meta.timestamp_ms, meta.kind, meta.element_hash);
                                    let _ = rt.handle_upstream_metadata_event(ev);
                                }
                                if requested_probe || last_probe.elapsed() >= Duration::from_millis(250) || auth_clone.is_fail_open() {
                                    last_probe = Instant::now();
                                    if bus.is_none() { bus = AtspiBusClient::connect().ok(); }
                                    let snapshot = bus.as_ref().and_then(|client| client.find_focused_in_pid(att.app.pid, att.app.launch_epoch_ms, 256).ok().flatten());
                                    if let Some(snap) = snapshot {
                                        let changed = snap.element_hash != last_elem;
                                        let admission = match snap.sensitivity {
                                            AtspiSensitivity::Ordinary => Admission::Ordinary,
                                            AtspiSensitivity::Protected => Admission::Protected,
                                            AtspiSensitivity::Unknown => Admission::Unknown,
                                        };
                                        if changed || auth_clone.is_fail_open() || admission != Admission::Ordinary {
                                            last_elem = snap.element_hash;
                                            seq = seq.saturating_add(1);
                                            let _ = rt.handle_native_focus(&att.app, att.app_epoch, att.subscription_id, snap.element_hash, seq,
                                                u64::try_from(started.elapsed().as_millis()).unwrap_or(0), admission, snap.to_focus_event());
                                        }
                                        if !changed && admission == Admission::Ordinary {
                                            if let Some(context) = snap.to_focus_event().text {
                                                if rt.native_text_changed(&context) {
                                                    seq = seq.saturating_add(1);
                                                    let _ = rt.handle_native_text_context(&att.app, att.app_epoch, att.subscription_id, snap.element_hash, seq, u64::try_from(started.elapsed().as_millis()).unwrap_or(0), admission, context, false);
                                                }
                                            }
                                        }
                                        if admission == Admission::Ordinary && hook.is_some() && !rt.is_paused() {
                                            let document = bus.as_ref().and_then(|client| client.document_ancestor(&snap));
                                            if document != last_document || doc_dirty {
                                                if let Some((name, path)) = document.as_ref() {
                                                    if let Some(tree) = bus.as_ref().and_then(|client| client.read_bounded_aom_tree(name, path, att.app.pid, att.app.launch_epoch_ms, 512).ok()) {
                                                        let identity = DocumentIdentity::from_root(&att.app, fg.window_xid.to_string(), None, &tree.0);
                                                        if rt.document_sync().cached_tree() != Some(&tree.0) || rt.document_sync().identity() != Some(&identity) {
                                                            doc_revision = doc_revision.saturating_add(1);
                                                            let _ = rt.handle_document_tree_sync(&att.app, att.app_epoch, identity, doc_revision, seq, &tree.0, false, false);
                                                        }
                                                        last_document = document;
                                                        doc_dirty = false;
                                                    } else {
                                                        rt.invalidate_native_document();
                                                        last_document = None;
                                                        doc_dirty = true;
                                                    }
                                                } else {
                                                    last_document = None;
                                                    if rt.engine().app_mode == allaloud_core::engine::AppMode::VirtualBuffer {
                                                        rt.invalidate_native_document();
                                                    }
                                                    doc_dirty = false;
                                                }
                                            }
                                            let generation = auth_clone.verify_live(att.app.pid, att.app.launch_epoch_ms, fg.window_xid, snap.element_hash);
                                            if let Ok(mut slot) = key_focus.lock() {
                                                *slot = generation.map(|generation| ProductivityFocus {
                                                    pid: att.app.pid, epoch: att.app.launch_epoch_ms, window: fg.window_xid, element: snap.element_hash,
                                                    generation, app_epoch: att.app_epoch, target_generation: att.target_generation,
                                                    bus: snap.bus_name, path: snap.object_path,
                                                    virtual_document: last_document.is_some() && !doc_dirty && rt.is_web_browse_mode(),
                                                    in_table: rt.is_web_browse_mode() && rt.engine().cursor.buffer.table_at_offset(rt.engine().cursor.offset).is_some(),
                                                    say_all: rt.say_all().is_active(),
                                                });
                                                prior_focus = slot.clone();
                                            }
                                        } else {
                                            auth_clone.revoke_fail_open();
                                            if let Ok(mut slot) = key_focus.lock() { *slot = None; }
                                            last_document = None;
                                        }
                                    } else {
                                        auth_clone.revoke_fail_open();
                                        if let Ok(mut slot) = key_focus.lock() { *slot = None; }
                                        rt.clear_stale_native_text();
                                        rt.invalidate_native_document();
                                        prior_focus = None;
                                        last_elem = 0; doc_dirty = true;
                                    }
                                }
                            } else {
                                auth_clone.revoke_fail_open(); hook = None; last_elem = 0; doc_dirty = true;
                                if let Ok(mut slot) = key_focus.lock() { *slot = None; }
                            }
                        } else {
                            auth_clone.revoke_fail_open(); hook = None; last_elem = 0; doc_dirty = true;
                            if let Ok(mut slot) = key_focus.lock() { *slot = None; }
                        }
                    }
                    while let Ok(key) = key_rx.try_recv() {
                        let f = &key.focus;
                        let current = rt.active_attachment().is_some_and(|att| att.app_epoch == f.app_epoch && att.target_generation == f.target_generation)
                            && auth_clone.verify_live(f.pid, f.epoch, f.window, f.element) == Some(f.generation)
                            && query_x11_foreground().ok().flatten().is_some_and(|fg| fg.pid == f.pid && fg.launch_epoch_ms == f.epoch && fg.window_xid == f.window)
                            && bus.as_ref().is_some_and(|client| client.still_ordinary_focused(&f.bus, &f.path, f.pid, f.epoch));
                        if !current { continue; }
                        let msgs = match key.command {
                            ProductivityCommand::SayAll => { let _ = rt.start_say_all(f.app_epoch, None); Vec::new() }
                            ProductivityCommand::SayAllForward => { let _ = rt.skip_say_all(true); Vec::new() }
                            ProductivityCommand::SayAllBackward => { let _ = rt.skip_say_all(false); Vec::new() }
                            ProductivityCommand::Interrupt => { let _ = rt.interrupt_speech(); Vec::new() }
                            ProductivityCommand::Clipboard(cue) => { let _ = rt.announce_clipboard_action(cue, Admission::Ordinary); Vec::new() }
                            ProductivityCommand::ReadKey(key, modifiers) => {
                                seq = seq.saturating_add(1);
                                let mut event = KeyEvent::new(key, modifiers, true);
                                event.time_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
                                let _ = rt.handle_key_command_with_decision(f.app_epoch, f.target_generation, f.element, seq, &event); Vec::new()
                            }
                            ProductivityCommand::Rate(delta) => {
                                let (_, updated) = rt.adjust_speech_rate_with_settings(delta);
                                if let (Some(tx), Some(voice)) = (&ui_tx_clone, updated) { let _ = tx.send(LinuxUiLoopEvent::LiveVoiceRate(voice)); }
                                Vec::new()
                            }
                            ProductivityCommand::SayAllPause => {
                                if rt.say_all().is_paused() { let _ = rt.resume_say_all(); } else { let _ = rt.pause_say_all(); }
                                Vec::new()
                            }
                            ProductivityCommand::Elements(category) => rt.open_elements_list(f.app_epoch, category).1,
                            ProductivityCommand::Find => rt.open_virtual_find(f.app_epoch).1,
                            ProductivityCommand::FindNext | ProductivityCommand::FindPrior => { let _ = rt.find_in_page(f.app_epoch, None, None, key.command == ProductivityCommand::FindNext); Vec::new() }
                            ProductivityCommand::Time => { let _ = rt.announce_time_or_date(u64::try_from(started.elapsed().as_millis()).unwrap_or(0)); Vec::new() }
                            ProductivityCommand::PageSummary => { let _ = rt.announce_page_summary(); Vec::new() }
                        };
                        if let Some(ref tx) = ui_tx_clone { for msg in msgs { let _ = tx.send(LinuxUiLoopEvent::WorkerToUi(msg)); } }
                        if let Ok(mut slot) = key_focus.lock() { if let Some(binding) = slot.as_mut() { binding.say_all = rt.say_all().is_active();
                            binding.virtual_document = last_document.is_some() && !doc_dirty && rt.is_web_browse_mode();
                            binding.in_table = binding.virtual_document && rt.engine().cursor.buffer.table_at_offset(rt.engine().cursor.offset).is_some(); } }
                    }
                    while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                        let _ = rt.on_speech_callback(cb);
                    }
                    if let Ok(mut slot) = key_focus.lock() {
                        if let Some(binding) = slot.as_mut() { binding.say_all = rt.say_all().is_active();
                            binding.virtual_document = last_document.is_some() && !doc_dirty && rt.is_web_browse_mode();
                            binding.in_table = binding.virtual_document && rt.engine().cursor.buffer.table_at_offset(rt.engine().cursor.offset).is_some(); }
                    }
                    thread::sleep(Duration::from_millis(25));
                }

                if wedge_ms > 0 && em_clone.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(wedge_ms.min(2000)));
                }
                if em_clone.load(Ordering::Acquire) {
                    rt.emergency_retire(EmergencyReason::OwnerRequested);
                } else {
                    let _ = rt.stop_normal();
                }
                let _ = auth_clone.revoke_fail_open();
                st_clone.store(true, Ordering::Release);
            }) {
            Ok(h) => h,
            Err(_) => {
                self.state = RuntimeSessionControlState::ErrorRecovery {
                    reason: "Could not spawn Linux runtime worker thread.".into(),
                    recovered: true,
                };
                return Err("Could not spawn AllAloud runtime thread.".into());
            }
        };

        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => {
                self.active = Some(ActiveWorker {
                    tx: cmd_tx,
                    gate,
                    authority,
                    emergency_flag,
                    stopped_flag,
                    join: Some(handle),
                });
                let reported_secs = duration_secs.unwrap_or(0);
                self.state = RuntimeSessionControlState::TestSessionActive {
                    duration_secs: reported_secs,
                    scope: self.scope_label.clone(),
                };
                if reported_secs == 0 {
                    Ok(format!(
                        "Started AllAloud Linux reading session (continuous until Stop; {}).",
                        self.scope_label
                    ))
                } else {
                    Ok(format!(
                        "Started bounded AllAloud Linux session ({reported_secs}s limit; {}).",
                        self.scope_label
                    ))
                }
            }
            Ok(Err(msg)) => {
                let _ = handle.join();
                self.state = RuntimeSessionControlState::ErrorRecovery {
                    reason: msg.clone(),
                    recovered: true,
                };
                Err(msg)
            }
            Err(_) => {
                emergency_flag.store(true, Ordering::Release);
                let _ = authority.emergency_revoke();
                gate.retire();
                self.state = RuntimeSessionControlState::ErrorRecovery {
                    reason: "Runtime startup timed out; input fail-open.".into(),
                    recovered: true,
                };
                Err("AllAloud Linux runtime startup timed out; fail-open restored.".into())
            }
        }
    }

    fn reload_live_settings(&mut self, settings: &Settings) -> Result<String, String> {
        self.reap_finished_worker();
        if let Some(ref worker) = self.active {
            if worker
                .tx
                .try_send(WorkerCommand::ReloadSettings(Box::new(settings.clone())))
                .is_ok()
            {
                return Ok("Applied settings live to the active AllAloud Linux session.".into());
            }
            return Err("Settings saved; active session command queue busy.".into());
        }
        Ok("Settings saved; new values apply on next session start.".into())
    }

    fn stop_session(&mut self) -> Result<String, String> {
        let Some(mut worker) = self.active.take() else {
            self.state = RuntimeSessionControlState::StoppedCleanly;
            return Ok("AllAloud Linux session is already stopped.".into());
        };
        let _ = worker.tx.try_send(WorkerCommand::StopNormal);
        let deadline = Instant::now() + Duration::from_millis(800);
        while !worker.stopped_flag.load(Ordering::Acquire) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        let _ = worker.authority.revoke_fail_open();
        worker.gate.retire();
        if worker.stopped_flag.load(Ordering::Acquire) {
            if let Some(h) = worker.join.take() {
                let _ = h.join();
            }
            self.state = RuntimeSessionControlState::StoppedCleanly;
            Ok(
                "AllAloud Linux session stopped cleanly; input fail-open and owner lease released."
                    .into(),
            )
        } else {
            worker.emergency_flag.store(true, Ordering::Release);
            let _ = worker.authority.emergency_revoke();
            self.state = RuntimeSessionControlState::EmergencyStopped;
            Ok("Worker stop timed out; escalated to emergency fail-open retirement.".into())
        }
    }

    fn route_tool_ui_event(&mut self, event: &FromUi) -> bool {
        if let Some(ref worker) = self.active {
            return worker
                .tx
                .try_send(WorkerCommand::ToolUiEvent(event.clone()))
                .is_ok();
        }
        false
    }

    fn emergency_stop(&mut self) -> String {
        if let Some(mut worker) = self.active.take() {
            // Immediate lock-free recovery BEFORE waiting on any wedged worker:
            worker.emergency_flag.store(true, Ordering::Release);
            let _ = worker.authority.emergency_revoke();
            worker.gate.retire();
            let deadline = Instant::now() + Duration::from_millis(150);
            while !worker.stopped_flag.load(Ordering::Acquire) && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(5));
            }
            if worker.stopped_flag.load(Ordering::Acquire) {
                if let Some(h) = worker.join.take() {
                    let _ = h.join();
                }
            }
        }
        self.state = RuntimeSessionControlState::EmergencyStopped;
        "Emergency stop completed: fail-open input restored and all speech/subscriptions retired."
            .into()
    }
}

fn find_allaloud_ui_bin() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let sibling = exe.with_file_name("AllAloudUI");
    sibling.is_file().then_some(sibling)
}

/// Run the interactive native GTK 4 Control Center (`live_beta=true`) or
/// isolated Settings Preview (`live_beta=false`) using sibling `allaloud-ui`.
pub(crate) fn run_interactive(
    isolated_new: Option<&str>,
    isolated_reopen: Option<&str>,
    live_beta: bool,
    diagnostic_mode: bool,
) -> i32 {
    let profile = match (isolated_new, isolated_reopen) {
        (Some(_), Some(_)) => {
            eprintln!(
                "Provide at most one of --isolated-profile-new or --isolated-profile-reopen."
            );
            return 2;
        }
        (Some(dir), None) => match CanonicalIsolatedProfile::create(Path::new(dir)) {
            Ok(p) => Some(p),
            Err(err) => {
                eprintln!("Refused isolated profile creation: {err}");
                return 2;
            }
        },
        (None, Some(dir)) => match CanonicalIsolatedProfile::reopen(Path::new(dir)) {
            Ok(p) => Some(p),
            Err(err) => {
                eprintln!("Refused isolated profile reopen: {err}");
                return 2;
            }
        },
        (None, None) => None,
    };

    let Some(ui_bin) = find_allaloud_ui_bin() else {
        eprintln!("Native GTK 4 AllAloudUI helper not found next to AllAloud.");
        return 1;
    };

    let assessment = assess_wayland_and_session();
    let catalog = enumerate_ssip_catalog(true).unwrap_or_default();
    let owner_reg = SessionOwnerRegistry::new();
    let (ui_loop_tx, ui_loop_rx) = mpsc::channel::<LinuxUiLoopEvent>();
    let helper_pid = Arc::new(AtomicU32::new(0));
    let (readiness, rt_ctrl): (RuntimeReadinessSummary, Box<dyn RuntimeSessionControlPort>) =
        if live_beta {
            let speech_mode = if diagnostic_mode {
                LinuxSpeechMode::SsipProtocolOnly
            } else {
                LinuxSpeechMode::LiveAudible
            };
            let mut live = LinuxLiveRuntimeControl::new(
                if diagnostic_mode {
                    "Linux Qualification Diagnostic Mode"
                } else {
                    "Linux AllAloud Private Beta (X11)"
                },
                profile.is_some(),
                diagnostic_mode,
                speech_mode,
                None,
                owner_reg,
            );
            live.set_ui_event_sender(ui_loop_tx.clone());
            live.ui_pid = Arc::clone(&helper_pid);
            let r = live.recheck_readiness().unwrap_or_else(|| {
                build_linux_readiness(
                    &assessment,
                    &catalog,
                    profile.is_some(),
                    true,
                    diagnostic_mode,
                )
            });
            (r, Box::new(live))
        } else {
            let r = build_linux_readiness(&assessment, &catalog, profile.is_some(), false, false);
            (
                r,
                Box::new(SingleOwnerTestSessionControl::new(
                    "Linux isolated preview",
                    owner_reg,
                )),
            )
        };

    let mut ctrl = CanonicalSettingsController::with_readiness_and_control(
        Provider::LinuxSpeechDispatcher,
        catalog,
        profile,
        Some(readiness),
        Some(rt_ctrl),
    );
    let Some(initial_show) = ctrl.open() else {
        return 1;
    };

    let mut child = match Command::new(&ui_bin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
    {
        Ok(c) => c,
        Err(err) => {
            eprintln!("Failed to launch native allaloud-ui: {err}");
            return 1;
        }
    };

    helper_pid.store(child.id(), Ordering::Release);
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return 1;
    };

    let send_msg = |writer: &mut std::process::ChildStdin, msg: &ToUi| -> bool {
        let Ok(json) = encode(msg) else {
            return false;
        };
        writeln!(writer, "{json}")
            .and_then(|()| writer.flush())
            .is_ok()
    };

    if !send_msg(&mut stdin, &initial_show) {
        let _ = child.kill();
        let _ = child.wait();
        return 1;
    }

    let reader_tx = ui_loop_tx;
    let _reader_thread = thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines() {
            let Ok(line) = line else {
                break;
            };
            let Ok(ev) = decode::<FromUi>(&line) else {
                continue;
            };
            if reader_tx.send(LinuxUiLoopEvent::UiFromChild(ev)).is_err() {
                break;
            }
        }
        let _ = reader_tx.send(LinuxUiLoopEvent::UiClosed);
    });

    while let Ok(loop_ev) = ui_loop_rx.recv() {
        match loop_ev {
            LinuxUiLoopEvent::UiClosed => break,
            LinuxUiLoopEvent::WorkerToUi(msg) => {
                if !send_msg(&mut stdin, &msg) {
                    break;
                }
            }
            LinuxUiLoopEvent::LiveVoiceRate(voice) => {
                for resp in ctrl.sync_live_voice_rate(&voice) {
                    if !send_msg(&mut stdin, &resp) {
                        break;
                    }
                }
            }
            LinuxUiLoopEvent::UiFromChild(ev) => {
                let is_main_close = matches!(
                    &ev,
                    FromUi::DialogClosed { id }
                        if *id < allaloud_runtime::web_dialogs::TOOL_DIALOG_ID_BASE
                );
                if is_main_close {
                    let _ = ctrl.event(&ev);
                    break;
                }
                let responses = ctrl.event(&ev);
                let mut closed = false;
                for resp in responses {
                    if matches!(
                        resp,
                        ToUi::DialogClose { id }
                            if id < allaloud_runtime::web_dialogs::TOOL_DIALOG_ID_BASE
                    ) {
                        closed = true;
                    }
                    if !send_msg(&mut stdin, &resp) {
                        closed = true;
                        break;
                    }
                }
                if closed {
                    break;
                }
            }
        }
    }

    drop(stdin);
    let _ = child.wait();
    0
}

/// Safe, zero-audio, zero-hook Linux Control Center & Settings headless audit:
/// enumerates real local Speech Dispatcher voices, audits DialogSpec labels,
/// exercises `LinuxLiveRuntimeControl` (starts Off -> Re-check stays Off ->
/// Start -> live Apply -> Stop -> 600ms wedged-worker Emergency Stop <300ms
/// fail-open!), and runs full isolated profile persistence/cancel/reset/
/// simultaneous-owner/unmarked-dir/corrupt-TOML verification.
pub(crate) fn run_headless_check() -> i32 {
    let assessment = assess_wayland_and_session();
    let catalog = enumerate_ssip_catalog(true).unwrap_or_default();
    let local_count = catalog.iter().filter(|v| v.is_verified_local()).count();

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let Ok(tmp_root) = std::env::temp_dir().canonicalize() else {
        return 1;
    };
    let dir = tmp_root.join(format!(
        "allaloud-linux-settings-check-{}-{stamp}",
        std::process::id()
    ));
    let unmarked = tmp_root.join(format!(
        "allaloud-linux-settings-unmarked-{}-{stamp}",
        std::process::id()
    ));

    let mut wire_ok = false;
    let mut a11y_focusable_controls = 0usize;
    let mut a11y_unlabeled_focusable = 0usize;
    let mut live_runtime_ok = false;
    let mut wedged_emergency_ok = false;
    let mut persist_ok = false;
    let mut cancel_ok = false;
    let mut reset_ok = false;
    let mut simultaneous_refused = false;
    let mut unmarked_refused = false;
    let mut corrupt_preserved = false;

    if std::fs::create_dir(&unmarked).is_ok() {
        unmarked_refused = CanonicalIsolatedProfile::reopen(&unmarked).is_err();
    }

    if let Ok(profile) = CanonicalIsolatedProfile::create(&dir) {
        simultaneous_refused = CanonicalIsolatedProfile::reopen(&dir).is_err();
        let owner_reg = SessionOwnerRegistry::new();
        let mut live = LinuxLiveRuntimeControl::new(
            "Linux headless check",
            true,
            false,
            LinuxSpeechMode::SsipProtocolOnly,
            Some(u32::MAX),
            Arc::clone(&owner_reg),
        );
        let starts_off = !live.status().is_active() && !owner_reg.is_owned();
        let _ = live.recheck_readiness();
        let recheck_stays_off = !live.status().is_active() && !owner_reg.is_owned();

        if starts_off && recheck_stays_off && live.status().can_start() {
            let start_ok = live
                .start_with_settings(Some(15), &Settings::default())
                .is_ok();
            let active_ok = live.status().is_active() && owner_reg.is_owned();
            let reload_ok = live.reload_live_settings(&Settings::default()).is_ok();
            let stop_ok = live.stop_session().is_ok();
            let stopped_clean = live.status() == RuntimeSessionControlState::StoppedCleanly
                && !owner_reg.is_owned();
            live_runtime_ok = start_ok && active_ok && reload_ok && stop_ok && stopped_clean;

            // Inject 600ms teardown wedge and prove lock-free emergency stop recovers <300ms!
            live.set_wedge_teardown_ms(600);
            if live
                .start_with_settings(Some(15), &Settings::default())
                .is_ok()
            {
                let t0 = Instant::now();
                let msg = live.emergency_stop();
                wedged_emergency_ok = msg.contains("Emergency stop")
                    && t0.elapsed() < Duration::from_millis(300)
                    && live.status() == RuntimeSessionControlState::EmergencyStopped;
            }
        }

        let readiness = build_linux_readiness(&assessment, &catalog, true, true, false);
        let mut ctrl = CanonicalSettingsController::with_readiness_and_control(
            Provider::LinuxSpeechDispatcher,
            catalog.clone(),
            Some(profile),
            Some(readiness),
            Some(Box::new(SingleOwnerTestSessionControl::new(
                "Linux settings check",
                SessionOwnerRegistry::new(),
            ))),
        );
        if let Some(ToUi::DialogShow { dialog }) = ctrl.open() {
            let encoded_ok = encode(&ToUi::DialogShow {
                dialog: dialog.clone(),
            })
            .is_ok();
            wire_ok = encoded_ok && dialog.title == "AllAloud Settings Preview";
            for c in &dialog.controls {
                let interactive = !matches!(
                    c.kind,
                    ControlKind::Group
                        | ControlKind::Message { .. }
                        | ControlKind::Text { .. }
                        | ControlKind::Note { .. }
                );
                if interactive {
                    a11y_focusable_controls += 1;
                    if c.label.trim().is_empty() {
                        a11y_unlabeled_focusable += 1;
                    }
                }
            }
            let id = dialog.id;
            let _ = ctrl.event(&FromUi::DialogChanged {
                id,
                control: "voice.rate".into(),
                value: Value::Number(3),
            });
            let _ = ctrl.event(&FromUi::DialogPressed {
                id,
                control: "apply".into(),
            });
            // Change draft then Cancel -> must discard draft!
            let _ = ctrl.event(&FromUi::DialogChanged {
                id,
                control: "voice.rate".into(),
                value: Value::Number(-5),
            });
            let _ = ctrl.event(&FromUi::DialogPressed {
                id,
                control: "cancel".into(),
            });
            cancel_ok = ctrl.committed().voice.rate == 3 && ctrl.draft().voice.rate == 3;
            // Reopen in-memory and test Reset -> Apply.
            if let Some(ToUi::DialogShow { dialog: d2 }) = ctrl.open() {
                let _ = ctrl.event(&FromUi::DialogPressed {
                    id: d2.id,
                    control: "reset_defaults".into(),
                });
                reset_ok = ctrl.draft().voice.rate == Settings::default().voice.rate;
            }
        }
        drop(ctrl);

        if let Ok(reopened) = CanonicalIsolatedProfile::reopen(&dir) {
            if let Ok((loaded, ProfileLoadStatus::Loaded)) = reopened.load_with_status() {
                persist_ok = loaded.voice.rate == 3;
            }
        }

        // Corrupt TOML non-clobber proof.
        let toml_path = dir.join("settings.toml");
        if std::fs::write(&toml_path, "not valid = [toml").is_ok() {
            if let Ok(reopened) = CanonicalIsolatedProfile::reopen(&dir) {
                let status_ok = matches!(
                    reopened.load_with_status(),
                    Ok((_, ProfileLoadStatus::CorruptPreserved))
                );
                let save_refused = reopened.save(&Settings::default()).is_err();
                let bytes_untouched =
                    std::fs::read_to_string(&toml_path).is_ok_and(|s| s == "not valid = [toml");
                corrupt_preserved = status_ok && save_refused && bytes_untouched;
            }
        }
    }

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&unmarked);

    let a11y_audit_passed = a11y_focusable_controls >= 15 && a11y_unlabeled_focusable == 0;
    let passed = local_count > 0
        && wire_ok
        && a11y_audit_passed
        && live_runtime_ok
        && wedged_emergency_ok
        && persist_ok
        && cancel_ok
        && reset_ok
        && simultaneous_refused
        && unmarked_refused
        && corrupt_preserved;

    println!(
        "{{\"passed\":{passed},\"provider\":\"linux-speech-dispatcher\",\"local_voices\":{local_count},\"wire_ok\":{wire_ok},\"a11y_audit_passed\":{a11y_audit_passed},\"a11y_focusable_controls\":{a11y_focusable_controls},\"a11y_unlabeled_focusable\":{a11y_unlabeled_focusable},\"live_runtime_ok\":{live_runtime_ok},\"wedged_emergency_ok\":{wedged_emergency_ok},\"persist_ok\":{persist_ok},\"cancel_ok\":{cancel_ok},\"reset_ok\":{reset_ok},\"simultaneous_refused\":{simultaneous_refused},\"unmarked_refused\":{unmarked_refused},\"corrupt_preserved\":{corrupt_preserved}}}"
    );
    if passed {
        0
    } else {
        1
    }
}

pub(crate) fn run_doctor() -> i32 {
    let assessment = assess_wayland_and_session();
    let catalog = enumerate_ssip_catalog(false).unwrap_or_default();
    let local_total = catalog.iter().filter(|v| v.is_verified_local()).count();
    let en = catalog
        .iter()
        .filter(|v| {
            v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::English)
        })
        .count();
    let he = catalog
        .iter()
        .filter(|v| v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::Hebrew))
        .count();
    let ru = catalog
        .iter()
        .filter(|v| {
            v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::Russian)
        })
        .count();
    let out = serde_json::json!({
        "platform": "linux",
        "session_assessment": assessment,
        "speech_dispatcher": {
            "verified_local_voices": local_total,
            "en": en,
            "he": he,
            "ru": ru,
            "online_only_blocked": catalog.iter().filter(|v| v.availability == Availability::RemoteOnly).count(),
        },
        "gtk4_ui_helper_present": find_allaloud_ui_bin().is_some(),
    });
    if let Ok(text) = serde_json::to_string_pretty(&out) {
        println!("{text}");
    }
    0
}

pub(crate) fn run_qualify_multilingual_catalog() -> i32 {
    let Ok(catalog) = enumerate_ssip_catalog(true) else {
        println!("{{\"passed\":false,\"error\":\"speech_dispatcher_unavailable\"}}");
        return 1;
    };
    let pick = |lang: ConfigLanguage| {
        catalog
            .iter()
            .find(|v| v.is_verified_local() && v.supported_language() == Some(lang))
            .map(|v| v.opaque_id.clone())
    };
    let (en, he, ru) = (
        pick(ConfigLanguage::English),
        pick(ConfigLanguage::Hebrew),
        pick(ConfigLanguage::Russian),
    );
    let settings = canonical_multilingual_settings(
        Provider::LinuxSpeechDispatcher,
        Mode::Auto,
        ConfigLanguage::English,
        Some(ConfigLanguage::English),
        en.as_deref(),
        he.as_deref(),
        ru.as_deref(),
        1,
        0,
        -1,
        85,
    );
    let ok = resolve_with_safe_fallback(
        settings.multilingual.as_ref(),
        en.as_deref(),
        0,
        Provider::LinuxSpeechDispatcher,
        &catalog,
        1,
        true,
    )
    .is_ok();
    let passed = ok && en.is_some() && he.is_some() && ru.is_some();
    println!(
        "{{\"passed\":{passed},\"provider\":\"linux-speech-dispatcher\",\"local_voices\":{},\"en_ready\":{},\"he_ready\":{},\"ru_ready\":{}}}",
        catalog.iter().filter(|v| v.is_verified_local()).count(),
        en.is_some(),
        he.is_some(),
        ru.is_some()
    );
    if passed {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod productivity_tests {
    use super::*;
    use allaloud_core::input::Modifiers;

    #[test]
    fn scoped_productivity_policy_never_consumes_ordinary_editor_input() {
        for key in [Key::Alpha('A'), Key::LeftArrow, Key::F(3), Key::DownArrow] {
            let e = KeyEvent::new(key, Modifiers::none(), true);
            assert_eq!(productivity_command(&e, false, false, false), None);
        }
        let sr = Modifiers {
            insert: true,
            ..Modifiers::none()
        };
        let read = KeyEvent::new(Key::DownArrow, sr, true);
        assert_eq!(
            productivity_command(&read, false, false, false),
            Some(ProductivityCommand::SayAll)
        );
        let heading = KeyEvent::new(Key::F(6), sr, true);
        assert_eq!(productivity_command(&heading, false, false, false), None);
        assert_eq!(
            productivity_command(&heading, false, true, false),
            Some(ProductivityCommand::Elements(ElementCategory::Headings))
        );
        let right = KeyEvent::new(Key::RightArrow, Modifiers::none(), true);
        assert_eq!(
            productivity_command(&right, true, true, false),
            Some(ProductivityCommand::SayAllForward)
        );
        let release = KeyEvent::new(Key::DownArrow, sr, false);
        assert_eq!(productivity_command(&release, false, true, false), None);
    }
    #[test]
    #[ignore = "requires explicitly owned WebKit fixture and isolated Xvfb/SSIP session"]
    fn production_linux_owner_real_scoped_key_opens_elements_list() -> Result<(), String> {
        let pid = std::env::var("ALLALOUD_OWNED_WEBKIT_PID")
            .map_err(|e| e.to_string())?
            .parse::<u32>()
            .map_err(|e| e.to_string())?;
        let epoch = process_launch_epoch_ms(pid).ok_or("fixture exited")?;
        let xid = allaloud_linux::x11_safety::find_window_xid_for_pid(pid)?
            .ok_or("fixture window missing")?;
        let activate = Command::new("xdotool")
            .args(["windowactivate", "--sync", &xid.to_string()])
            .status()
            .map_err(|e| e.to_string())?;
        assert!(activate.success());
        // A bare foreground WebKit window has no AT-SPI focused accessible.
        // Establish actual DOM focus with ordinary user keyboard navigation
        // before asking the production owner to admit it.
        let client = AtspiBusClient::connect()?;
        let focus_by_tab = |key: &str, role: u32| -> Result<_, String> {
            let mut last = String::new();
            for _ in 0..6 {
                if !Command::new("xdotool")
                    .args(["key", key])
                    .status()
                    .map_err(|e| e.to_string())?
                    .success()
                {
                    return Err("fixture Tab failed".into());
                }
                thread::sleep(Duration::from_millis(100));
                match client.find_focused_in_pid(pid, epoch, 256) {
                    Ok(Some(f)) if f.role_num == role => return Ok(f),
                    Ok(Some(f)) => last = format!("unexpected focus role {}", f.role_num),
                    Ok(None) => last = "no actual focus".into(),
                    Err(e) => last = e,
                }
            }
            Err(format!("fixture role {role} not focused: {last}"))
        };
        let focus = focus_by_tab("Tab", 88)?;
        assert_eq!(focus.sensitivity, AtspiSensitivity::Ordinary);
        let focus_start = Instant::now();
        assert!(client.still_ordinary_focused(&focus.bus_name, &focus.object_path, pid, epoch));
        println!(
            "exact_fixture_focus_validation_us={}",
            focus_start.elapsed().as_micros()
        );
        // The WebKit document/scroll pane may still claim FOCUSED when the
        // nested password has real focus. Prove the former ordinary bound
        // identity cannot authorize capture, and no password fields were read.
        let pw = focus_by_tab("Tab", 40)?;
        assert_eq!(pw.sensitivity, AtspiSensitivity::Protected);
        assert!(pw.name.is_none() && pw.text.is_none() && pw.value.is_none());
        assert!(!client.still_ordinary_focused(&focus.bus_name, &focus.object_path, pid, epoch));
        assert!(!client.still_ordinary_focused(&pw.bus_name, &pw.object_path, pid, epoch));
        let focus = focus_by_tab("shift+Tab", 88)?;
        assert_eq!(focus.sensitivity, AtspiSensitivity::Ordinary);
        assert!(client.still_ordinary_focused(&focus.bus_name, &focus.object_path, pid, epoch));
        let registry = SessionOwnerRegistry::new();
        let mut owner = LinuxLiveRuntimeControl::new(
            "Owned WebKit fixture",
            false,
            true,
            LinuxSpeechMode::SsipProtocolOnly,
            Some(pid),
            Arc::clone(&registry),
        );
        let (tx, rx) = mpsc::channel();
        owner.set_ui_event_sender(tx);
        let _ = owner.start_with_settings(Some(45), &Settings::default())?;
        let result = (|| -> Result<(), String> {
            let deadline = Instant::now() + Duration::from_secs(15);
            let mut ready = false;
            while Instant::now() < deadline {
                if let Some(active) = owner.active.as_ref() {
                    let a = active.authority.snapshot();
                    if a.admitted
                        && a.pid == pid
                        && a.launch_epoch_ms == epoch
                        && a.window_xid == xid
                    {
                        ready = true;
                        break;
                    }
                }
                thread::sleep(Duration::from_millis(100));
            }
            if !ready {
                return Err("production owner never admitted actual fixture focus".into());
            }
            // Allow the initial bounded AT-SPI document capture to finish.
            thread::sleep(Duration::from_secs(2));
            let foreground = query_x11_foreground()?.ok_or("fixture not foreground")?;
            if foreground.pid != pid || foreground.window_xid != xid {
                return Err("fixture focus changed".into());
            }
            let start = Instant::now();
            let sent = Command::new("xdotool")
                .args(["key", "Insert+F6"])
                .status()
                .map_err(|e| e.to_string())?;
            if !sent.success() {
                return Err("fixture key delivery failed".into());
            }
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                let msg = rx
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .map_err(|e| format!("production owner did not open Elements List: {e}"))?;
                if let LinuxUiLoopEvent::WorkerToUi(ToUi::DialogShow { dialog }) = msg {
                    let exact = dialog.controls.iter().any(|c| c.id == allaloud_runtime::web_dialogs::CTRL_ELEM_LIST
                        && matches!(&c.kind, ControlKind::ListBox { items, .. } if items.len() == 4 && ["AllAloud Web Qualification Fixture", "Mixed Language Reading", "Platform Matrix", "Synthetic Controls"].iter().all(|name| items.iter().any(|i| i.contains(name)))));
                    if !exact {
                        return Err("production key opened an incorrect or empty list".into());
                    }
                    println!(
                        "production_scoped_x11_elements_passed=true command_to_dialog_ms={}",
                        start.elapsed().as_millis()
                    );
                    if !owner.route_tool_ui_event(&FromUi::DialogClosed { id: dialog.id }) {
                        return Err("owner close route failed".into());
                    }
                    return Ok(());
                }
            }
        })();
        let stop = owner.stop_session();
        if stop.is_err() {
            let _ = owner.emergency_stop();
        }
        result?;
        stop?;
        assert!(!registry.is_owned());
        Ok(())
    }
}
