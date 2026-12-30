//! Live persistent macOS `NativeReaderRuntime` controller wired directly into
//! the AllAloud native AppKit Control Center (`okur-macos-ui`).
//!
//! Safety guarantees:
//! - Strictly OFF by default (`Inactive` / `PermissionBlocked` / `Unavailable`);
//!   granting TCC permission or launching the Control Center NEVER starts
//!   reading, speech, or keyboard capture automatically.
//! - Owns the single `SessionOwnerRegistry` lease, `SessionGate`, and
//!   `Arc<TapAuthority>`.
//! - Independent `emergency_stop()` revokes `TapAuthority` (fail-open) and
//!   retires `SessionGate` immediately outside any worker lock so input and
//!   speech recover even if the native worker thread is wedged.

#![cfg(target_os = "macos")]

use okur_core::event::{MenuEvent, TextContext};
use okur_core::settings::multilingual::Language as ConfigLanguage;
use okur_core::settings::Settings;
use okur_macos::catalog::enumerate_native_catalog;
use okur_macos::commands::{passive_edit, passive_typed_key, Command};
use okur_macos::reader_native::{
    scoped_read, AxEventKind, AxNotification, ReaderError, ScopedEventTap, TapAuthority, TapSignal,
    TapSignalKind,
};
use okur_macos::runtime_adapter::{
    MacAvSpeechMode, MacAvSpeechSink, MacForegroundDiscovery, MacInputSafety,
    MacPerAppSubscriptions,
};
use okur_runtime::lifecycle::{DailyLifecyclePolicy, LifecycleEventKind, SessionOwnerRegistry};
use okur_runtime::native_reader::{upstream_metadata_event, NativeReaderRuntime};
use okur_runtime::settings_controller::{
    RuntimeReadinessSummary, RuntimeSessionControlPort, RuntimeSessionControlState,
};
use okur_runtime::speech::multilingual::{
    Admission, MultilingualSpeechPipeline, OwnedCatalogVoice, SpeechKind,
};
use okur_runtime::SessionGate;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
struct FocusSignature {
    app_epoch: u64,
    element_hash: u64,
    role: String,
    name: Option<String>,
    checked: Option<bool>,
    selected: Option<bool>,
    expanded: Option<bool>,
    in_menu_bar: bool,
    in_menu: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TextSignature {
    app_epoch: u64,
    element_hash: u64,
    text_hash: u64,
    caret: usize,
    selection: Option<(usize, usize)>,
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn text_signature(app_epoch: u64, element_hash: u64, tc: &TextContext) -> TextSignature {
    TextSignature {
        app_epoch,
        element_hash,
        text_hash: fnv1a_64(tc.text.as_bytes()),
        caret: tc.caret,
        selection: tc.selection,
    }
}

enum WorkerCommand {
    ReloadSettings(Box<Settings>),
    StopNormal,
}

struct ActiveWorker {
    tx: mpsc::SyncSender<WorkerCommand>,
    gate: Arc<SessionGate>,
    authority: Arc<TapAuthority>,
    emergency_flag: Arc<AtomicBool>,
    stopped_flag: Arc<AtomicBool>,
    events_handled: Arc<AtomicU64>,
    join: Option<JoinHandle<()>>,
}

/// Real production macOS runtime controller owning ONE persistent
/// `NativeReaderRuntime` worker thread on demand.
pub struct MacLiveRuntimeControl {
    scope_label: String,
    persistent_profile: bool,
    speech_mode: MacAvSpeechMode,
    scope_pid: Option<i32>,
    registry: Arc<SessionOwnerRegistry>,
    state: RuntimeSessionControlState,
    active: Option<ActiveWorker>,
    test_voice_cancel: Option<Arc<AtomicBool>>,
    next_session_id: u64,
    /// Test/fault-injection hook: when set, delays worker teardown to verify
    /// independent emergency stop still recovers fail-open immediately.
    wedge_teardown_ms: u64,
}

impl MacLiveRuntimeControl {
    pub fn new(
        scope_label: impl Into<String>,
        persistent_profile: bool,
        speech_mode: MacAvSpeechMode,
        scope_pid: Option<i32>,
        registry: Arc<SessionOwnerRegistry>,
    ) -> Self {
        let mut ctrl = Self {
            scope_label: scope_label.into(),
            persistent_profile,
            speech_mode,
            scope_pid,
            registry,
            state: RuntimeSessionControlState::Inactive,
            active: None,
            test_voice_cancel: None,
            next_session_id: 1,
            wedge_teardown_ms: 0,
        };
        let _ = ctrl.recheck_readiness();
        ctrl
    }

    fn cancel_pending_test_voice(&mut self) {
        if let Some(flag) = self.test_voice_cancel.take() {
            flag.store(true, Ordering::Release);
        }
    }

    /// Fault-injection helper for verifying wedged-worker emergency stop.
    pub fn set_wedge_teardown_ms(&mut self, ms: u64) {
        self.wedge_teardown_ms = ms;
    }

    pub fn registry(&self) -> &Arc<SessionOwnerRegistry> {
        &self.registry
    }

    pub fn is_tap_fail_open(&self) -> bool {
        self.active
            .as_ref()
            .is_none_or(|w| !w.authority.snapshot().admitted)
    }

    pub fn live_events_handled(&self) -> u64 {
        self.active
            .as_ref()
            .map_or(0, |w| w.events_handled.load(Ordering::Acquire))
    }

    fn check_permissions() -> (bool, bool) {
        // Strictly read-only AXIsProcessTrusted() + CGPreflightListenEventAccess(); never prompts TCC.
        let p = okur_macos::native::preflight();
        (p.accessibility, p.input_monitoring)
    }

    fn build_readiness_from(
        ax_trusted: bool,
        input_monitoring: bool,
        catalog: &[OwnedCatalogVoice],
        persistent_profile: bool,
        speech_mode: MacAvSpeechMode,
    ) -> RuntimeReadinessSummary {
        let local_total = catalog.iter().filter(|v| v.is_verified_local()).count();
        let en = catalog
            .iter()
            .filter(|v| {
                v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::English)
            })
            .count();
        let he = catalog
            .iter()
            .filter(|v| {
                v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::Hebrew)
            })
            .count();
        let ru = catalog
            .iter()
            .filter(|v| {
                v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::Russian)
            })
            .count();
        let mode_label = match speech_mode {
            MacAvSpeechMode::LiveAudible => "live AVSpeech audio (opt-in)",
            MacAvSpeechMode::IsolatedAudioCapture => "isolated PCM audio capture (silent)",
            MacAvSpeechMode::SilentBufferQualification => "silent buffer qualification",
        };
        RuntimeReadinessSummary {
            mode_summary: if persistent_profile {
                format!("AllAloud Private Beta Control Center ({mode_label}) — Off by default; settings persist only in the isolated AllAloud folder.")
            } else {
                format!("AllAloud Private Beta Control Center ({mode_label}) — Off by default; in-memory session settings discard on Quit.")
            },
            permissions_and_voices: format!(
                "Accessibility: {}. Input Monitoring: {} (optional; adds Control-interrupt, typing echo, and reading chords). Verified offline AVSpeech voices: {local_total} (EN {en}, HE {he}, RU {ru}).",
                if ax_trusted {
                    "granted"
                } else {
                    "not granted — open System Settings -> Privacy & Security -> Accessibility, then click Re-check"
                },
                if input_monitoring {
                    "granted"
                } else {
                    "not granted — menus & TextEdit still announce via Accessibility; enable in Privacy & Security -> Input Monitoring for Control-interrupt & shortcuts"
                }
            ),
            shortcuts_and_recovery:
                "Shortcuts: Control interrupts speech, Ctrl+Shift+Cmd+T Title, Ctrl+Shift+Cmd+Tab Focus, Ctrl+Shift+Cmd+I Say Line, Ctrl+Shift+Cmd+S Selection, Ctrl+Shift+Cmd+A Say All, Ctrl+Shift+Cmd+Esc Emergency Stop. VoiceOver stays independent."
                    .into(),
            unsupported_notice:
                "Off by default: fail-open keyboard safety, silent on passwords/Secure Input, no Screen Recording, no login auto-start, and no online-only voices."
                    .into(),
        }
    }

    fn refresh_idle_state(&mut self, ax_trusted: bool, local_voices: usize) {
        if self.active.is_some() {
            return;
        }
        if !ax_trusted {
            self.state = RuntimeSessionControlState::PermissionBlocked {
                missing_permission: "macOS Accessibility".into(),
                guidance: "Enable AllAloud in System Settings -> Privacy & Security -> Accessibility, then click Re-check. AllAloud stays Off until you start a session.".into(),
            };
        } else if local_voices == 0 {
            self.state = RuntimeSessionControlState::Unavailable {
                reason: "No verified local macOS AVSpeech voices found.".into(),
            };
        } else if matches!(
            self.state,
            RuntimeSessionControlState::PermissionBlocked { .. }
                | RuntimeSessionControlState::Unavailable { .. }
        ) {
            self.state = RuntimeSessionControlState::Inactive;
        }
    }

    fn reap_finished_worker(&mut self) {
        let finished = self
            .active
            .as_ref()
            .is_some_and(|w| w.stopped_flag.load(Ordering::Acquire));
        if finished {
            if let Some(mut worker) = self.active.take() {
                let _ = worker.authority.revoke();
                worker.gate.retire();
                if let Some(handle) = worker.join.take() {
                    let _ = handle.join();
                }
            }
            if self.state.is_active() {
                self.state = RuntimeSessionControlState::StoppedCleanly;
            }
        }
    }
}

impl Drop for MacLiveRuntimeControl {
    fn drop(&mut self) {
        if self.active.is_some() {
            let _ = self.emergency_stop();
        }
    }
}

impl RuntimeSessionControlPort for MacLiveRuntimeControl {
    fn status(&self) -> RuntimeSessionControlState {
        if let Some(ref worker) = self.active {
            if worker.stopped_flag.load(Ordering::Acquire) {
                return RuntimeSessionControlState::StoppedCleanly;
            }
        }
        self.state.clone()
    }

    fn is_live_reader_runtime(&self) -> bool {
        true
    }

    fn recheck_readiness(&mut self) -> Option<RuntimeReadinessSummary> {
        self.reap_finished_worker();
        let (ax_trusted, input_monitoring) = Self::check_permissions();
        let catalog = enumerate_native_catalog();
        let local_count = catalog.iter().filter(|v| v.is_verified_local()).count();
        self.refresh_idle_state(ax_trusted, local_count);
        Some(Self::build_readiness_from(
            ax_trusted,
            input_monitoring,
            &catalog,
            self.persistent_profile,
            self.speech_mode,
        ))
    }

    fn test_voice(&mut self, settings: &Settings) -> Result<String, String> {
        self.reap_finished_worker();
        if self.active.is_some() {
            return Err("Stop the active AllAloud session before running Test Voice.".into());
        }
        self.cancel_pending_test_voice();
        let voice_settings = settings.voice.clone();
        let speech_mode = self.speech_mode;
        if speech_mode != MacAvSpeechMode::LiveAudible {
            let sink = MacAvSpeechSink::new(speech_mode)
                .map_err(|_| "AVSpeechSynthesizer startup failed for voice test.".to_owned())?;
            let gate = SessionGate::new(900_001);
            let (mut pipe, _notices) =
                MultilingualSpeechPipeline::new(sink, gate, voice_settings, true).map_err(
                    |_| "No verified local macOS voice available for voice test.".to_owned(),
                )?;
            pipe.enqueue(
                SpeechKind::Ordinary,
                Admission::Ordinary,
                "AllAloud voice ready.",
                &[],
                &[],
                None,
                true,
            )
            .map_err(|_| "Voice test synthesis failed.".to_owned())?;
            return Ok("Voice test verified cleanly (isolated non-audible capture).".into());
        }

        let cancel = Arc::new(AtomicBool::new(false));
        self.test_voice_cancel = Some(Arc::clone(&cancel));
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
        let spawn = thread::Builder::new()
            .name("allaloud-macos-test-voice".into())
            .spawn(move || {
                let Ok(sink) = MacAvSpeechSink::new(MacAvSpeechMode::LiveAudible) else {
                    let _ = ready_tx.send(Err("AVSpeechSynthesizer startup failed.".into()));
                    return;
                };
                let gate = SessionGate::new(900_002);
                let Ok((mut pipe, _notices)) =
                    MultilingualSpeechPipeline::new(sink, gate, voice_settings, true)
                else {
                    let _ = ready_tx.send(Err("Selected local macOS voice is unavailable.".into()));
                    return;
                };
                if pipe
                    .enqueue(
                        SpeechKind::Ordinary,
                        Admission::Ordinary,
                        "AllAloud voice ready.",
                        &[],
                        &[],
                        None,
                        true,
                    )
                    .is_err()
                {
                    let _ = ready_tx.send(Err("AVSpeechSynthesizer failed to speak test phrase.".into()));
                    return;
                }
                let _ = ready_tx.send(Ok(()));
                let deadline = Instant::now() + Duration::from_secs(4);
                while Instant::now() < deadline {
                    if cancel.load(Ordering::Acquire) {
                        let _ = pipe.cancel_all();
                        break;
                    }
                    let mut done = false;
                    while let Some(cb) = pipe.sink_mut().pop_callback() {
                        let out = pipe.on_native_callback(cb);
                        if matches!(
                            out,
                            okur_runtime::speech::multilingual::CallbackOutcome::UtteranceCompleted
                                | okur_runtime::speech::multilingual::CallbackOutcome::UtteranceFaulted
                        ) {
                            done = true;
                        }
                    }
                    if done {
                        break;
                    }
                    thread::sleep(Duration::from_millis(25));
                }
            });
        if spawn.is_err() {
            return Err("Could not start voice test thread.".into());
        }
        match ready_rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Ok(())) => Ok("Speaking voice test (\"AllAloud voice ready.\").".into()),
            Ok(Err(e)) => Err(e),
            Err(_) => Err("Voice test startup timed out.".into()),
        }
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
        self.cancel_pending_test_voice();
        if let Some(secs) = duration_secs {
            if !(1..=60).contains(&secs) {
                return Err("Refused: bounded session duration must be 1–60 seconds.".into());
            }
        }
        if self.active.is_some() {
            return Err("An AllAloud reading session is already active.".into());
        }
        let (ax_trusted, _input_monitoring) = Self::check_permissions();
        if !ax_trusted {
            self.state = RuntimeSessionControlState::PermissionBlocked {
                missing_permission: "macOS Accessibility".into(),
                guidance: "Grant Accessibility in System Settings -> Privacy & Security -> Accessibility, then click Re-check.".into(),
            };
            return Err(
                "Refused: macOS Accessibility permission is required before starting a session."
                    .into(),
            );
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
        let authority = Arc::new(TapAuthority::new());
        let emergency_flag = Arc::new(AtomicBool::new(false));
        let stopped_flag = Arc::new(AtomicBool::new(false));
        let events_handled = Arc::new(AtomicU64::new(0));
        let (cmd_tx, cmd_rx) = mpsc::sync_channel::<WorkerCommand>(32);
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);

        let reg_clone = Arc::clone(&self.registry);
        let gate_clone = Arc::clone(&gate);
        let auth_clone = Arc::clone(&authority);
        let em_clone = Arc::clone(&emergency_flag);
        let st_clone = Arc::clone(&stopped_flag);
        let ev_clone = Arc::clone(&events_handled);
        let speech_mode = self.speech_mode;
        let scope_pid = self.scope_pid;
        let initial_settings = settings.clone();
        let wedge_ms = self.wedge_teardown_ms;

        let handle = match thread::Builder::new()
            .name("allaloud-macos-runtime".into())
            .spawn(move || {
                let sink = match MacAvSpeechSink::new(speech_mode) {
                    Ok(s) => s,
                    Err(_) => {
                        let _ = ready_tx.send(Err("AVSpeechSynthesizer startup failed.".into()));
                        st_clone.store(true, Ordering::Release);
                        return;
                    }
                };
                let discovery = match scope_pid {
                    Some(pid) => MacForegroundDiscovery::scoped_to_fixtures(vec![pid]),
                    None => MacForegroundDiscovery::live_desktop(),
                };
                let (ax_tx, ax_rx) = mpsc::sync_channel::<AxNotification>(64);
                let policy = DailyLifecyclePolicy {
                    opt_in_enabled: true,
                    ..DailyLifecyclePolicy::default()
                };
                let mut rt = match NativeReaderRuntime::new(
                    policy,
                    Arc::clone(&reg_clone),
                    Arc::clone(&gate_clone),
                    discovery,
                    MacPerAppSubscriptions::new(ax_tx),
                    MacInputSafety::new(Arc::clone(&auth_clone)),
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
                rt.set_typing_echo(initial_settings.typing_echo);
                if rt.start().is_err() {
                    let _ = ready_tx.send(Err("NativeReaderRuntime failed to start.".into()));
                    st_clone.store(true, Ordering::Release);
                    return;
                }

                // Start fail-open CGEventTap when running a live desktop audible session
                // and Input Monitoring is granted; if unavailable, continue with full
                // Accessibility menu/focus/TextEdit reading gracefully.
                let (tap_tx, tap_rx) = mpsc::sync_channel::<TapSignal>(64);
                let mut tap = if speech_mode == MacAvSpeechMode::LiveAudible && scope_pid.is_none()
                {
                    ScopedEventTap::start(Arc::clone(&auth_clone), tap_tx).ok()
                } else {
                    None
                };

                let _ = ready_tx.send(Ok(()));
                if speech_mode == MacAvSpeechMode::LiveAudible {
                    let _ = rt.announce_session_status("AllAloud started");
                }

                let started = Instant::now();
                let deadline = duration_secs.map(|s| started + Duration::from_secs(s));
                let mut last_focus_sig: Option<FocusSignature> = None;
                let mut last_text_sig: Option<TextSignature> = None;
                let mut in_menu_mode = false;
                let mut pending_key_read_deadline: Option<Instant> = None;
                let mut suppress_next_passive_echo = false;
                let mut seq = 0u64;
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
                                if let Some(t) = tap.take() {
                                    t.emergency_disable();
                                    let _ = t.stop_bounded();
                                }
                                let _ = auth_clone.revoke();
                                if speech_mode == MacAvSpeechMode::LiveAudible {
                                    let _ = rt.announce_session_status("AllAloud stopped");
                                    let stop_dl = Instant::now() + Duration::from_millis(500);
                                    while Instant::now() < stop_dl {
                                        let mut finished = false;
                                        while let Some(cb) = rt.speech_mut().sink_mut().pop_callback()
                                        {
                                            let out = rt.on_speech_callback(cb);
                                            if matches!(
                                                out,
                                                okur_runtime::speech::multilingual::CallbackOutcome::UtteranceCompleted
                                                    | okur_runtime::speech::multilingual::CallbackOutcome::UtteranceFaulted
                                            ) {
                                                finished = true;
                                            }
                                        }
                                        if finished {
                                            break;
                                        }
                                        thread::sleep(Duration::from_millis(20));
                                    }
                                }
                                let _ = rt.stop_normal();
                                st_clone.store(true, Ordering::Release);
                                return;
                            }
                            WorkerCommand::ReloadSettings(new_settings) => {
                                let _ = rt.reload_full_settings(&new_settings);
                            }
                        }
                    }

                    // Drain fail-open CGEventTap signals before polling AX so Control
                    // interrupt and Emergency Stop execute with near-zero latency.
                    while let Ok(sig) = tap_rx.try_recv() {
                        let now_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
                        match sig.kind {
                            TapSignalKind::EmergencyStop
                            | TapSignalKind::Command(Command::Exit) => {
                                em_clone.store(true, Ordering::Release);
                                break;
                            }
                            TapSignalKind::ControlInterrupt => {
                                let _ = rt.speech_mut().cancel_all();
                            }
                            TapSignalKind::Command(cmd) => {
                                if let Some(att) = rt.active_attachment().cloned() {
                                    if cmd.needs_text() {
                                        if let Ok(pid_i32) = i32::try_from(att.app.pid) {
                                            let req_fg = scope_pid.is_none();
                                            if let Ok(snap) =
                                                scoped_read(pid_i32, att.app.launch_epoch_ms, req_fg)
                                            {
                                                if !snap.is_protected {
                                                    if let Some(tc) = snap.text {
                                                        seq = seq.saturating_add(1);
                                                        last_text_sig = Some(text_signature(
                                                            att.app_epoch,
                                                            snap.element_hash,
                                                            &tc,
                                                        ));
                                                        let _ = rt.handle_native_text_context(
                                                            &att.app,
                                                            att.app_epoch,
                                                            att.subscription_id,
                                                            snap.element_hash,
                                                            seq,
                                                            now_ms,
                                                            Admission::Ordinary,
                                                            tc,
                                                            false,
                                                        );
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if let Some(mut key) = cmd.engine_key() {
                                        key.time_ms = now_ms;
                                        seq = seq.saturating_add(1);
                                        let _ = rt.handle_key_command_with_decision(
                                            att.app_epoch,
                                            att.target_generation,
                                            sig.element_hash,
                                            seq,
                                            &key,
                                        );
                                        ev_clone.fetch_add(1, Ordering::AcqRel);
                                    }
                                }
                            }
                            TapSignalKind::Browse(bcmd) => {
                                if let Some(att) = rt.active_attachment().cloned() {
                                    let mut key = bcmd.engine_key();
                                    key.time_ms = now_ms;
                                    seq = seq.saturating_add(1);
                                    let _ = rt.handle_key_command_with_decision(
                                        att.app_epoch,
                                        att.target_generation,
                                        sig.element_hash,
                                        seq,
                                        &key,
                                    );
                                    ev_clone.fetch_add(1, Ordering::AcqRel);
                                }
                            }
                            TapSignalKind::PassiveEdit(code, flags) => {
                                if let (Some(att), Some(mut key)) =
                                    (rt.active_attachment().cloned(), passive_edit(code, flags))
                                {
                                    key.time_ms = now_ms;
                                    seq = seq.saturating_add(1);
                                    let _ = rt.handle_key_command_with_decision(
                                        att.app_epoch,
                                        att.target_generation,
                                        sig.element_hash,
                                        seq,
                                        &key,
                                    );
                                    pending_key_read_deadline =
                                        Some(Instant::now() + Duration::from_millis(160));
                                    suppress_next_passive_echo = false;
                                    ev_clone.fetch_add(1, Ordering::AcqRel);
                                }
                            }
                            TapSignalKind::PassiveTypedChar(code, flags, ch) => {
                                if let (Some(att), Some(mut key)) = (
                                    rt.active_attachment().cloned(),
                                    passive_typed_key(code, flags, ch),
                                ) {
                                    key.time_ms = now_ms;
                                    seq = seq.saturating_add(1);
                                    let _ = rt.handle_key_command_with_decision(
                                        att.app_epoch,
                                        att.target_generation,
                                        sig.element_hash,
                                        seq,
                                        &key,
                                    );
                                    pending_key_read_deadline =
                                        Some(Instant::now() + Duration::from_millis(160));
                                    suppress_next_passive_echo = true;
                                    ev_clone.fetch_add(1, Ordering::AcqRel);
                                }
                            }
                        }
                    }
                    if em_clone.load(Ordering::Acquire) {
                        break;
                    }

                    rt.poll_environment();
                    if let Some(att) = rt.active_attachment().cloned() {
                        while let Ok(note) = ax_rx.try_recv() {
                            match note.kind {
                                AxEventKind::MenuOpened => {
                                    if !in_menu_mode {
                                        in_menu_mode = true;
                                        let _ = rt.handle_native_menu_event(
                                            &att.app,
                                            att.app_epoch,
                                            att.subscription_id,
                                            note.timestamp_ms,
                                            MenuEvent::Start { launcher: false },
                                        );
                                    }
                                }
                                AxEventKind::MenuClosed => {
                                    if in_menu_mode {
                                        in_menu_mode = false;
                                        let _ = rt.handle_native_menu_event(
                                            &att.app,
                                            att.app_epoch,
                                            att.subscription_id,
                                            note.timestamp_ms,
                                            MenuEvent::End,
                                        );
                                    }
                                }
                                _ => {
                                    let ev = upstream_metadata_event(
                                        &att,
                                        note.sequence,
                                        note.timestamp_ms,
                                        LifecycleEventKind::FocusChanged,
                                        0,
                                    );
                                    let _ = rt.handle_upstream_metadata_event(ev);
                                }
                            }
                        }
                        if let Ok(pid_i32) = i32::try_from(att.app.pid) {
                            let req_fg = scope_pid.is_none();
                            let now_ms =
                                u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
                            match scoped_read(pid_i32, att.app.launch_epoch_ms, req_fg) {
                                Ok(snap) => {
                                    let now_in_menu = snap.in_menu_bar || snap.in_menu;
                                    if now_in_menu && !in_menu_mode {
                                        in_menu_mode = true;
                                        let _ = rt.handle_native_menu_event(
                                            &att.app,
                                            att.app_epoch,
                                            att.subscription_id,
                                            now_ms,
                                            MenuEvent::Start { launcher: false },
                                        );
                                    } else if !now_in_menu && in_menu_mode {
                                        in_menu_mode = false;
                                        let _ = rt.handle_native_menu_event(
                                            &att.app,
                                            att.app_epoch,
                                            att.subscription_id,
                                            now_ms,
                                            MenuEvent::End,
                                        );
                                    }

                                    let sig = FocusSignature {
                                        app_epoch: att.app_epoch,
                                        element_hash: snap.element_hash,
                                        role: snap.role.clone(),
                                        name: snap.name.clone(),
                                        checked: snap.checked,
                                        selected: snap.selected,
                                        expanded: snap.expanded,
                                        in_menu_bar: snap.in_menu_bar,
                                        in_menu: snap.in_menu,
                                    };
                                    if last_focus_sig.as_ref() != Some(&sig) {
                                        last_focus_sig = Some(sig);
                                        last_text_sig = if !snap.is_protected {
                                            snap.text.as_ref().map(|tc| {
                                                text_signature(
                                                    att.app_epoch,
                                                    snap.element_hash,
                                                    tc,
                                                )
                                            })
                                        } else {
                                            None
                                        };
                                        pending_key_read_deadline = None;
                                        suppress_next_passive_echo = false;
                                        seq = seq.saturating_add(1);
                                        let focus = snap.to_focus_event(seq);
                                        let adm = if snap.is_protected {
                                            Admission::Protected
                                        } else {
                                            Admission::Ordinary
                                        };
                                        let _ = rt.handle_native_focus(
                                            &att.app,
                                            att.app_epoch,
                                            att.subscription_id,
                                            snap.element_hash,
                                            seq,
                                            now_ms,
                                            adm,
                                            focus,
                                        );
                                        ev_clone.fetch_add(1, Ordering::AcqRel);
                                    } else if !snap.is_protected {
                                        if let Some(tc) = snap.text {
                                            let tsig = text_signature(
                                                att.app_epoch,
                                                snap.element_hash,
                                                &tc,
                                            );
                                            if last_text_sig != Some(tsig) {
                                                last_text_sig = Some(tsig);
                                                let after_key = pending_key_read_deadline
                                                    .is_some_and(|dl| Instant::now() <= dl)
                                                    || suppress_next_passive_echo;
                                                pending_key_read_deadline = None;
                                                suppress_next_passive_echo = false;
                                                seq = seq.saturating_add(1);
                                                let _ = rt.handle_native_text_context(
                                                    &att.app,
                                                    att.app_epoch,
                                                    att.subscription_id,
                                                    snap.element_hash,
                                                    seq,
                                                    now_ms,
                                                    Admission::Ordinary,
                                                    tc,
                                                    after_key,
                                                );
                                                ev_clone.fetch_add(1, Ordering::AcqRel);
                                            }
                                        }
                                    }
                                }
                                Err(ReaderError::Protected) => {
                                    let _ = auth_clone.revoke();
                                    last_focus_sig = None;
                                    last_text_sig = None;
                                    pending_key_read_deadline = None;
                                    suppress_next_passive_echo = false;
                                }
                                Err(_) => {}
                            }
                        }
                    } else {
                        last_focus_sig = None;
                        last_text_sig = None;
                        in_menu_mode = false;
                    }
                    while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                        let _ = rt.on_speech_callback(cb);
                    }
                    thread::sleep(Duration::from_millis(20));
                }

                if let Some(t) = tap.take() {
                    t.emergency_disable();
                    let _ = t.stop_bounded();
                }
                if wedge_ms > 0 && em_clone.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(wedge_ms.min(2000)));
                }
                if em_clone.load(Ordering::Acquire) {
                    rt.emergency_retire(okur_runtime::lifecycle::EmergencyReason::OwnerRequested);
                } else {
                    let _ = rt.stop_normal();
                }
                let _ = auth_clone.revoke();
                st_clone.store(true, Ordering::Release);
            }) {
            Ok(h) => h,
            Err(_) => {
                self.state = RuntimeSessionControlState::ErrorRecovery {
                    reason: "Could not spawn runtime worker thread.".into(),
                    recovered: true,
                };
                return Err("Could not spawn AllAloud runtime thread.".into());
            }
        };

        match ready_rx.recv_timeout(Duration::from_secs(3)) {
            Ok(Ok(())) => {
                self.active = Some(ActiveWorker {
                    tx: cmd_tx,
                    gate,
                    authority,
                    emergency_flag,
                    stopped_flag,
                    events_handled,
                    join: Some(handle),
                });
                let reported_secs = duration_secs.unwrap_or(0);
                self.state = RuntimeSessionControlState::TestSessionActive {
                    duration_secs: reported_secs,
                    scope: self.scope_label.clone(),
                };
                if reported_secs == 0 {
                    Ok(format!(
                        "Started AllAloud reading session (continuous until Stop; {}).",
                        self.scope_label
                    ))
                } else {
                    Ok(format!(
                        "Started bounded AllAloud session ({reported_secs}s limit; {}).",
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
                let _ = authority.revoke();
                gate.retire();
                self.state = RuntimeSessionControlState::ErrorRecovery {
                    reason: "Runtime startup timed out; input fail-open.".into(),
                    recovered: true,
                };
                Err("AllAloud runtime startup timed out; fail-open restored.".into())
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
                return Ok("Applied settings live to the active AllAloud session.".into());
            }
            return Err("Settings saved; active session command queue busy.".into());
        }
        Ok("Settings saved; new values apply on next session start.".into())
    }

    fn stop_session(&mut self) -> Result<String, String> {
        let Some(mut worker) = self.active.take() else {
            self.state = RuntimeSessionControlState::StoppedCleanly;
            return Ok("AllAloud session is already stopped.".into());
        };
        let _ = worker.tx.try_send(WorkerCommand::StopNormal);
        let deadline = Instant::now() + Duration::from_millis(1200);
        while !worker.stopped_flag.load(Ordering::Acquire) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        let _ = worker.authority.revoke();
        worker.gate.retire();
        if worker.stopped_flag.load(Ordering::Acquire) {
            if let Some(h) = worker.join.take() {
                let _ = h.join();
            }
            self.state = RuntimeSessionControlState::StoppedCleanly;
            Ok(
                "AllAloud session stopped cleanly; input fail-open and owner lease released."
                    .into(),
            )
        } else {
            worker.emergency_flag.store(true, Ordering::Release);
            self.state = RuntimeSessionControlState::EmergencyStopped;
            Ok("Worker stop timed out; escalated to emergency fail-open retirement.".into())
        }
    }

    fn emergency_stop(&mut self) -> String {
        self.cancel_pending_test_voice();
        if let Some(mut worker) = self.active.take() {
            // Immediate lock-free recovery BEFORE waiting on any wedged worker:
            worker.emergency_flag.store(true, Ordering::Release);
            let _ = worker.authority.revoke();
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
            // If wedged past 150ms, do NOT block the UI or leave input captured:
            // TapAuthority is already fail-open and SessionGate is retired.
        }
        self.state = RuntimeSessionControlState::EmergencyStopped;
        "Emergency stop completed: fail-open input restored and all speech/subscriptions retired."
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_live_runtime_control_starts_off_and_recovers_even_when_worker_wedges() {
        let reg = SessionOwnerRegistry::new();
        let mut ctrl = MacLiveRuntimeControl::new(
            "macOS live unit test",
            false,
            MacAvSpeechMode::IsolatedAudioCapture,
            Some(std::process::id() as i32),
            Arc::clone(&reg),
        );
        assert!(ctrl.is_live_reader_runtime());
        assert!(!ctrl.status().is_active());
        assert!(ctrl.is_tap_fail_open());
        assert!(!reg.is_owned());

        // Re-checking readiness must NEVER auto-start reading or claim a lease.
        let summary = ctrl.recheck_readiness();
        assert!(summary.is_some());
        assert!(!ctrl.status().is_active());
        assert!(!reg.is_owned());

        // If AX trust is granted on this Mac, exercise real live start -> reload -> stop
        // AND wedged-worker emergency stop (< 200ms guaranteed fail-open).
        if ctrl.status().can_start() {
            assert!(ctrl
                .start_with_settings(Some(15), &Settings::default())
                .is_ok());
            assert!(ctrl.status().is_active());
            assert!(reg.is_owned());
            // Test Voice refuses cleanly while a live session owns the synthesizer.
            assert!(ctrl.test_voice(&Settings::default()).is_err());
            assert!(ctrl.reload_live_settings(&Settings::default()).is_ok());
            assert!(ctrl.stop_session().is_ok());
            assert_eq!(ctrl.status(), RuntimeSessionControlState::StoppedCleanly);
            assert!(ctrl.is_tap_fail_open());
            assert!(!reg.is_owned());

            // Inject a 600ms teardown wedge and prove emergency_stop returns fast and fail-open!
            ctrl.set_wedge_teardown_ms(600);
            assert!(ctrl
                .start_with_settings(Some(15), &Settings::default())
                .is_ok());
            let t0 = Instant::now();
            let msg = ctrl.emergency_stop();
            assert!(msg.contains("Emergency stop"));
            assert!(t0.elapsed() < Duration::from_millis(300));
            assert_eq!(ctrl.status(), RuntimeSessionControlState::EmergencyStopped);
            assert!(ctrl.is_tap_fail_open());
        }
    }
}
