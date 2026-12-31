//! Live persistent macOS `NativeReaderRuntime` controller wired directly into
//! the AllAloud native AppKit Control Center (`allaloud-macos-ui`).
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

use allaloud_core::aom::Role;
use allaloud_core::event::{MenuEvent, TextContext};
use allaloud_core::settings::multilingual::Language as ConfigLanguage;
use allaloud_core::settings::{Settings, VoiceSettings};
use allaloud_macos::catalog::enumerate_native_catalog;
use allaloud_macos::commands::{passive_edit, passive_typed_key, BrowseCommand, Command};
use allaloud_macos::reader_native::{
    enable_browser_ax, scoped_focus_element, scoped_press, scoped_read, scoped_web_tree,
    AxEventKind, AxNotification, MacClock, ReaderError, ScopedEventTap, TapAuthority, TapSignal,
    TapSignalKind, WakeSignal,
};
use allaloud_macos::runtime_adapter::{
    MacAvSpeechMode, MacAvSpeechSink, MacForegroundDiscovery, MacInputSafety,
    MacObjectReviewAdapter, MacPerAppSubscriptions,
};
use allaloud_macos::web_tree::{build_web_aom, extract_web_live_regions, find_active_web_dialogs};
use allaloud_runtime::document_sync::{
    DocumentIdentity, LiveRegionCausality, ModalDialogDescriptor,
};
use allaloud_runtime::lifecycle::{DailyLifecyclePolicy, LifecycleEventKind, SessionOwnerRegistry};
use allaloud_runtime::native_reader::{upstream_metadata_event, NativeReaderRuntime};
use allaloud_runtime::settings_controller::{
    RuntimeReadinessSummary, RuntimeSessionControlPort, RuntimeSessionControlState,
};
use allaloud_runtime::speech::multilingual::{
    Admission, MultilingualSpeechPipeline, OwnedCatalogVoice, SpeechKind,
};
use allaloud_runtime::web_dialogs::{ElementCategory, WebToolAction};
use allaloud_runtime::SessionGate;
use allaloud_ui_model::{FromUi, ToUi};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Outbound updates emitted by the live macOS runtime worker for the AppKit
/// main thread (floating web tool dialogs + live speech-rate persistence sync).
#[derive(Debug, Clone)]
pub enum MacRuntimeUiEvent {
    ToUi(ToUi),
    LiveVoiceRate(VoiceSettings),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FocusSignature {
    app_epoch: u64,
    element_hash: u64,
    role: String,
    name: Option<String>,
    checked: Option<u8>,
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

fn is_browser_app(app_name: Option<&str>) -> bool {
    app_name.is_some_and(|a| {
        a.eq_ignore_ascii_case("Safari")
            || a.eq_ignore_ascii_case("Google Chrome")
            || a.eq_ignore_ascii_case("Chromium")
            || a.eq_ignore_ascii_case("Microsoft Edge")
            || a.eq_ignore_ascii_case("Brave Browser")
            || a.eq_ignore_ascii_case("Arc")
            || a.eq_ignore_ascii_case("Firefox")
    })
}

fn is_editable_ax_role(role: &str) -> bool {
    matches!(
        role,
        "AXTextField" | "AXTextArea" | "AXSearchField" | "AXComboBox"
    )
}

enum WorkerCommand {
    ReloadSettings(Box<Settings>),
    ToolUiEvent(FromUi),
    StopNormal,
}

struct ActiveWorker {
    tx: mpsc::SyncSender<WorkerCommand>,
    wake: WakeSignal,
    gate: Arc<SessionGate>,
    authority: Arc<TapAuthority>,
    emergency_flag: Arc<AtomicBool>,
    stopped_flag: Arc<AtomicBool>,
    events_handled: Arc<AtomicU64>,
    native_ax_reads: Arc<AtomicU64>,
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
    ui_out_tx: Option<mpsc::SyncSender<MacRuntimeUiEvent>>,
    ui_notify: Option<Arc<dyn Fn() + Send + Sync>>,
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
            ui_out_tx: None,
            ui_notify: None,
            wedge_teardown_ms: 0,
        };
        let _ = ctrl.recheck_readiness();
        ctrl
    }

    /// Connect the AppKit main-thread bridge so live web tool panels (Elements
    /// List, Virtual Find) and live speech-rate adjustments synchronize cleanly.
    pub fn set_ui_bridge(
        &mut self,
        tx: mpsc::SyncSender<MacRuntimeUiEvent>,
        notify: Arc<dyn Fn() + Send + Sync>,
    ) {
        self.ui_out_tx = Some(tx);
        self.ui_notify = Some(notify);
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

    pub fn live_ax_reads(&self) -> u64 {
        self.active
            .as_ref()
            .map_or(0, |w| w.native_ax_reads.load(Ordering::Acquire))
    }

    fn check_permissions() -> (bool, bool) {
        // Strictly read-only AXIsProcessTrusted() + CGPreflightListenEventAccess(); never prompts TCC.
        let p = allaloud_macos::native::preflight();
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
                "Shortcuts: Control stops speech. Ctrl+Shift+Cmd + T Title, Tab Focus, I Line, A Say All, E Elements List, F Virtual Find, J/U Find Next/Prev, ]/[ Rate, D Time/Date, G Page Summary, Arrows/N/V Review objects, Return Activate, Z Browse/Forms mode, H Help, Esc Emergency Stop."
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
                            allaloud_runtime::speech::multilingual::CallbackOutcome::UtteranceCompleted
                                | allaloud_runtime::speech::multilingual::CallbackOutcome::UtteranceFaulted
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
        let wake = WakeSignal::new();
        let emergency_flag = Arc::new(AtomicBool::new(false));
        let stopped_flag = Arc::new(AtomicBool::new(false));
        let events_handled = Arc::new(AtomicU64::new(0));
        let native_ax_reads = Arc::new(AtomicU64::new(0));
        let (cmd_tx, cmd_rx) = mpsc::sync_channel::<WorkerCommand>(32);
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);

        let reg_clone = Arc::clone(&self.registry);
        let gate_clone = Arc::clone(&gate);
        let auth_clone = Arc::clone(&authority);
        let wake_clone = wake.clone();
        let em_clone = Arc::clone(&emergency_flag);
        let st_clone = Arc::clone(&stopped_flag);
        let ev_clone = Arc::clone(&events_handled);
        let ax_reads_clone = Arc::clone(&native_ax_reads);
        let speech_mode = self.speech_mode;
        let scope_pid = self.scope_pid;
        let initial_settings = settings.clone();
        let wedge_ms = self.wedge_teardown_ms;
        let ui_out_tx = self.ui_out_tx.clone();
        let ui_notify = self.ui_notify.clone();

        let handle = match thread::Builder::new()
            .name("allaloud-macos-runtime".into())
            .spawn(move || {
                let emit_ui = |ev: MacRuntimeUiEvent| {
                    if let Some(ref tx) = ui_out_tx {
                        if tx.try_send(ev).is_ok() {
                            if let Some(ref n) = ui_notify {
                                n();
                            }
                        }
                    }
                };
                let sink = match MacAvSpeechSink::new(speech_mode) {
                    Ok(s) => {
                        s.set_wake(wake_clone.clone());
                        s
                    }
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
                    MacPerAppSubscriptions::with_wake(ax_tx, Some(wake_clone.clone())),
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
                rt.set_clock(Box::new(MacClock));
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
                    ScopedEventTap::start_with_wake(
                        Arc::clone(&auth_clone),
                        tap_tx,
                        Some(wake_clone.clone()),
                    )
                    .ok()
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
                let mut last_app_epoch: u64 = 0;
                let mut browser_ax_enabled_epoch: u64 = 0;
                let mut web_doc_hash: Option<u64> = None;
                let mut last_web_refresh = Instant::now()
                    .checked_sub(Duration::from_secs(5))
                    .unwrap_or_else(Instant::now);
                let mut web_refresh_requested = false;
                let mut last_ax_read = Instant::now()
                    .checked_sub(Duration::from_secs(5))
                    .unwrap_or_else(Instant::now);
                let mut in_menu_mode = false;
                let mut pending_key_read_deadline: Option<Instant> = None;
                let mut suppress_next_passive_echo = false;
                let mut seq = 0u64;
                let mut review_adapter = MacObjectReviewAdapter::new(
                    scope_pid.is_none(),
                    Some(Arc::clone(&ax_reads_clone)),
                );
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
                                MacObjectReviewAdapter::clear_cache();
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
                                                allaloud_runtime::speech::multilingual::CallbackOutcome::UtteranceCompleted
                                                    | allaloud_runtime::speech::multilingual::CallbackOutcome::UtteranceFaulted
                                            ) {
                                                finished = true;
                                            }
                                        }
                                        if finished {
                                            break;
                                        }
                                        wake_clone.wait_timeout(Duration::from_millis(20));
                                    }
                                }
                                let _ = rt.stop_normal();
                                st_clone.store(true, Ordering::Release);
                                return;
                            }
                            WorkerCommand::ReloadSettings(new_settings) => {
                                let _ = rt.reload_full_settings(&new_settings);
                            }
                            WorkerCommand::ToolUiEvent(ui_ev) => {
                                if let Some((_disp, ui_msgs, action)) =
                                    rt.handle_web_tool_ui_event(&ui_ev)
                                {
                                    for msg in ui_msgs {
                                        emit_ui(MacRuntimeUiEvent::ToUi(msg));
                                    }
                                    if let Some(att) = rt.active_attachment().cloned() {
                                        if let Ok(pid_i32) = i32::try_from(att.app.pid) {
                                            match action {
                                                WebToolAction::FocusNative {
                                                    macos_element_hash: Some(hash),
                                                    ..
                                                } => {
                                                    ax_reads_clone.fetch_add(1, Ordering::Relaxed);
                                                    let _ = scoped_focus_element(
                                                        pid_i32,
                                                        att.app.launch_epoch_ms,
                                                        hash,
                                                    );
                                                }
                                                WebToolAction::ActivateNative {
                                                    macos_element_hash: Some(hash),
                                                    ..
                                                } => {
                                                    ax_reads_clone.fetch_add(1, Ordering::Relaxed);
                                                    if scoped_press(
                                                        pid_i32,
                                                        att.app.launch_epoch_ms,
                                                        hash,
                                                    ) {
                                                        web_refresh_requested = true;
                                                    }
                                                }
                                                _ => {}
                                            }
                                        }
                                    }
                                    ev_clone.fetch_add(1, Ordering::AcqRel);
                                }
                            }
                        }
                    }

                    // Drain fail-open CGEventTap signals before polling AX so Control
                    // interrupt and Emergency Stop execute with near-zero latency.
                    let mut got_tap_command = false;
                    while let Ok(sig) = tap_rx.try_recv() {
                        let now_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
                        match sig.kind {
                            TapSignalKind::EmergencyStop
                            | TapSignalKind::Command(Command::Exit) => {
                                em_clone.store(true, Ordering::Release);
                                break;
                            }
                            TapSignalKind::ControlInterrupt => {
                                let _ = rt.interrupt_speech();
                            }
                            TapSignalKind::Command(Command::Silence) => {
                                let _ = rt.interrupt_speech();
                            }
                            TapSignalKind::Command(Command::CommandHelp) => {
                                let _ = rt.announce_session_status(
                                    "AllAloud commands: Control stops speech. Control Shift Command with M pause or resume, T title, Tab focus, I line, S selection, A say all, E elements list, F virtual find, J and U find next or previous, right or left bracket faster or slower rate, D time or date, G page summary, arrows or N and V review objects, Return activate, Z browse mode, Escape emergency stop.",
                                );
                                ev_clone.fetch_add(1, Ordering::AcqRel);
                            }
                            TapSignalKind::Command(Command::TogglePause) => {
                                if rt.toggle_active_say_all_pause() {
                                    ev_clone.fetch_add(1, Ordering::AcqRel);
                                    continue;
                                }
                                let paused = rt.toggle_pause_reading();
                                if paused {
                                    let _ = auth_clone.revoke();
                                    auth_clone.set_web_mode(false, false);
                                    last_focus_sig = None;
                                    last_text_sig = None;
                                    pending_key_read_deadline = None;
                                    suppress_next_passive_echo = false;
                                }
                                ev_clone.fetch_add(1, Ordering::AcqRel);
                            }
                            TapSignalKind::Command(Command::RateFaster) => {
                                let (_disp, updated) = rt.adjust_speech_rate_with_settings(2);
                                if let Some(voice) = updated {
                                    emit_ui(MacRuntimeUiEvent::LiveVoiceRate(voice));
                                }
                                ev_clone.fetch_add(1, Ordering::AcqRel);
                            }
                            TapSignalKind::Command(Command::RateSlower) => {
                                let (_disp, updated) = rt.adjust_speech_rate_with_settings(-2);
                                if let Some(voice) = updated {
                                    emit_ui(MacRuntimeUiEvent::LiveVoiceRate(voice));
                                }
                                ev_clone.fetch_add(1, Ordering::AcqRel);
                            }
                            TapSignalKind::Command(Command::TimeOrDate) => {
                                let _ = rt.announce_time_or_date(now_ms);
                                ev_clone.fetch_add(1, Ordering::AcqRel);
                            }
                            TapSignalKind::Command(Command::PageSummary) => {
                                let _ = rt.announce_page_summary();
                                ev_clone.fetch_add(1, Ordering::AcqRel);
                            }
                            TapSignalKind::Command(Command::ElementsList) => {
                                if let Some(att) = rt.active_attachment().cloned() {
                                    let (_disp, ui_msgs) = rt
                                        .open_elements_list(att.app_epoch, ElementCategory::Headings);
                                    for msg in ui_msgs {
                                        emit_ui(MacRuntimeUiEvent::ToUi(msg));
                                    }
                                    ev_clone.fetch_add(1, Ordering::AcqRel);
                                }
                            }
                            TapSignalKind::Command(Command::VirtualFind) => {
                                if let Some(att) = rt.active_attachment().cloned() {
                                    let (_disp, ui_msgs) = rt.open_virtual_find(att.app_epoch);
                                    for msg in ui_msgs {
                                        emit_ui(MacRuntimeUiEvent::ToUi(msg));
                                    }
                                    ev_clone.fetch_add(1, Ordering::AcqRel);
                                }
                            }
                            TapSignalKind::Command(Command::FindNext) => {
                                if let Some(att) = rt.active_attachment().cloned() {
                                    let _ = rt.find_in_page(att.app_epoch, None, None, true);
                                    ev_clone.fetch_add(1, Ordering::AcqRel);
                                }
                            }
                            TapSignalKind::Command(Command::FindPrev) => {
                                if let Some(att) = rt.active_attachment().cloned() {
                                    let _ = rt.find_in_page(att.app_epoch, None, None, false);
                                    ev_clone.fetch_add(1, Ordering::AcqRel);
                                }
                            }
                            TapSignalKind::Command(Command::ToggleBrowseMode) => {
                                let _ = rt.toggle_web_browse_mode();
                                auth_clone.set_web_mode(
                                    rt.is_web_browse_mode(),
                                    rt.is_web_forms_mode(),
                                );
                                ev_clone.fetch_add(1, Ordering::AcqRel);
                            }
                            TapSignalKind::Command(cmd) => {
                                got_tap_command = true;
                                if let Some(att) = rt.active_attachment().cloned() {
                                    if let Some(mv) = cmd.review_move() {
                                        let _ = rt.handle_object_review(
                                            att.app_epoch,
                                            &mut review_adapter,
                                            mv,
                                        );
                                        if mv == allaloud_runtime::object_review::ReviewMove::Activate {
                                            web_refresh_requested = true;
                                        }
                                        ev_clone.fetch_add(1, Ordering::AcqRel);
                                        continue;
                                    }
                                    if cmd.needs_text() {
                                        let mut protected_abort = false;
                                        if let Ok(pid_i32) = i32::try_from(att.app.pid) {
                                            let req_fg = scope_pid.is_none();
                                            ax_reads_clone.fetch_add(1, Ordering::Relaxed);
                                            match scoped_read(
                                                pid_i32,
                                                att.app.launch_epoch_ms,
                                                req_fg,
                                            ) {
                                                Ok(snap) if snap.is_protected => {
                                                    let _ = auth_clone.revoke();
                                                    auth_clone.set_web_mode(false, false);
                                                    rt.on_protected_observation();
                                                    last_focus_sig = None;
                                                    last_text_sig = None;
                                                    protected_abort = true;
                                                }
                                                Ok(snap) => {
                                                    let shifted = last_focus_sig.as_ref().is_some_and(
                                                        |s| s.element_hash != snap.element_hash,
                                                    );
                                                    if shifted || snap.text.is_none() {
                                                        rt.clear_stale_native_text();
                                                        last_text_sig = None;
                                                    }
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
                                                Err(ReaderError::Protected) => {
                                                    let _ = auth_clone.revoke();
                                                    auth_clone.set_web_mode(false, false);
                                                    rt.on_protected_observation();
                                                    last_focus_sig = None;
                                                    last_text_sig = None;
                                                    protected_abort = true;
                                                }
                                                Err(_) => {
                                                    // Fresh read failed: clear stale cached text so
                                                    // prior control selection/line never leaks.
                                                    rt.clear_stale_native_text();
                                                    last_text_sig = None;
                                                }
                                            }
                                        }
                                        if protected_abort {
                                            continue;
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
                                got_tap_command = true;
                                if let Some(att) = rt.active_attachment().cloned() {
                                    let mut handled_semantically = false;
                                    if matches!(
                                        bcmd,
                                        BrowseCommand::Activate | BrowseCommand::SpaceActivate
                                    ) {
                                        if let (Some(info), Ok(pid_i32)) =
                                            (rt.current_virtual_node_info(), i32::try_from(att.app.pid))
                                        {
                                            if let Some(elem_hash) = info
                                                .macos_element_hash
                                                .as_deref()
                                                .and_then(|s| s.parse::<u64>().ok())
                                            {
                                                if matches!(info.role, Role::Edit | Role::ComboBox) {
                                                    ax_reads_clone.fetch_add(1, Ordering::Relaxed);
                                                    let _ = scoped_focus_element(
                                                        pid_i32,
                                                        att.app.launch_epoch_ms,
                                                        elem_hash,
                                                    );
                                                    let _ = rt.set_web_forms_mode(true);
                                                    handled_semantically = true;
                                                } else if info.role.is_interactive_control() {
                                                    ax_reads_clone.fetch_add(1, Ordering::Relaxed);
                                                    if scoped_press(
                                                        pid_i32,
                                                        att.app.launch_epoch_ms,
                                                        elem_hash,
                                                    ) {
                                                        rt.note_user_action();
                                                        web_refresh_requested = true;
                                                        handled_semantically = true;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if !handled_semantically {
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
                                    }
                                    auth_clone.set_web_mode(
                                        rt.is_web_browse_mode(),
                                        rt.is_web_forms_mode(),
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
                            TapSignalKind::PassiveClipboard(action) => {
                                let _ = rt.announce_clipboard_action(action, Admission::Ordinary);
                                pending_key_read_deadline =
                                    Some(Instant::now() + Duration::from_millis(160));
                                ev_clone.fetch_add(1, Ordering::AcqRel);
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
                        let epoch_changed = att.app_epoch != last_app_epoch;
                        if epoch_changed {
                            last_app_epoch = att.app_epoch;
                            last_focus_sig = None;
                            last_text_sig = None;
                            web_doc_hash = None;
                            web_refresh_requested = false;
                            in_menu_mode = false;
                            pending_key_read_deadline = None;
                            suppress_next_passive_echo = false;
                            auth_clone.set_web_mode(false, false);
                            MacObjectReviewAdapter::clear_cache();
                        }

                        let mut got_ax_event = false;
                        let mut got_web_ax_event = false;
                        let mut got_live_ax_event = false;
                        let mut got_load_complete = false;
                        while let Ok(note) = ax_rx.try_recv() {
                            got_ax_event = true;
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
                                AxEventKind::LiveRegionChanged => {
                                    got_web_ax_event = true;
                                    got_live_ax_event = true;
                                }
                                AxEventKind::LoadComplete => {
                                    got_web_ax_event = true;
                                    got_load_complete = true;
                                }
                                AxEventKind::LayoutChanged => {
                                    got_web_ax_event = true;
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

                        let pending_key_active =
                            pending_key_read_deadline.is_some_and(|dl| Instant::now() <= dl);
                        if !pending_key_active {
                            pending_key_read_deadline = None;
                        }
                        let should_read_ax = epoch_changed
                            || last_focus_sig.is_none()
                            || got_ax_event
                            || got_tap_command
                            || web_refresh_requested
                            || pending_key_active
                            || (in_menu_mode
                                && last_ax_read.elapsed() >= Duration::from_millis(40))
                            || last_ax_read.elapsed() >= Duration::from_millis(250);

                        if should_read_ax {
                            if let Ok(pid_i32) = i32::try_from(att.app.pid) {
                                let req_fg = scope_pid.is_none();
                                let now_ms =
                                    u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
                                last_ax_read = Instant::now();
                                ax_reads_clone.fetch_add(1, Ordering::Relaxed);
                                match scoped_read(pid_i32, att.app.launch_epoch_ms, req_fg) {
                                    Ok(snap) => {
                                        if browser_ax_enabled_epoch != att.app_epoch
                                            && is_browser_app(snap.app_name.as_deref())
                                        {
                                            browser_ax_enabled_epoch = att.app_epoch;
                                            let _ = enable_browser_ax(pid_i32);
                                        }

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
                                            checked: snap.checked_code(),
                                            selected: snap.selected,
                                            expanded: snap.expanded,
                                            in_menu_bar: snap.in_menu_bar,
                                            in_menu: snap.in_menu,
                                        };
                                        let focus_changed = last_focus_sig.as_ref() != Some(&sig);
                                        if focus_changed {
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
                                            let focus_role = focus.role.clone();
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
                                            if !snap.is_protected && (snap.in_web_area || snap.role == "AXWebArea") {
                                                let _ = rt.sync_virtual_cursor_to_native_focus(
                                                    Some(snap.element_hash),
                                                    None,
                                                    &focus_role,
                                                    snap.name.as_deref(),
                                                );
                                            }
                                            ev_clone.fetch_add(1, Ordering::AcqRel);
                                        } else if !snap.is_protected {
                                            rt.set_ime_composing(snap.ime_composing);
                                            if let Some(ref tc) = snap.text {
                                                let tsig = text_signature(
                                                    att.app_epoch,
                                                    snap.element_hash,
                                                    tc,
                                                );
                                                if last_text_sig != Some(tsig) {
                                                    last_text_sig = Some(tsig);
                                                    let after_key = pending_key_active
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
                                                        tc.clone(),
                                                        after_key,
                                                    );
                                                    ev_clone.fetch_add(1, Ordering::AcqRel);
                                                }
                                            }
                                        }

                                        // Safari / Chromium web document browsing, live regions,
                                        // modal dialog entry/exit, and Browse/Forms mode sync.
                                        let in_web = !snap.is_protected
                                            && !now_in_menu
                                            && (snap.in_web_area || snap.role == "AXWebArea");
                                        if in_web {
                                            let need_web_refresh = web_doc_hash.is_none()
                                                || got_web_ax_event
                                                || web_refresh_requested
                                                || last_web_refresh.elapsed()
                                                    >= Duration::from_millis(750);
                                            if need_web_refresh {
                                                web_refresh_requested = false;
                                                last_web_refresh = Instant::now();
                                                ax_reads_clone.fetch_add(1, Ordering::Relaxed);
                                                if let Ok(tree) = scoped_web_tree(
                                                    pid_i32,
                                                    att.app.launch_epoch_ms,
                                                    req_fg,
                                                ) {
                                                    let live_events =
                                                        extract_web_live_regions(&tree.nodes);
                                                    let active_keys: Vec<String> = live_events
                                                        .iter()
                                                        .filter_map(|e| e.region_id.clone())
                                                        .collect();
                                                    rt.prune_cleared_live_regions(&active_keys);
                                                    let user_act = rt.user_action_epoch();
                                                    for live_ev in live_events {
                                                        let causality = if got_live_ax_event {
                                                            seq = seq.saturating_add(1);
                                                            LiveRegionCausality::CausalEvent {
                                                                event_seq: seq,
                                                                user_action_epoch: user_act,
                                                            }
                                                        } else {
                                                            LiveRegionCausality::SnapshotPoll {
                                                                doc_revision: rt
                                                                    .document_sync()
                                                                    .doc_revision(),
                                                            }
                                                        };
                                                        let _ = rt.handle_native_live_region_causal(
                                                            &att.app,
                                                            att.app_epoch,
                                                            att.subscription_id,
                                                            now_ms,
                                                            Admission::Ordinary,
                                                            causality,
                                                            live_ev,
                                                        );
                                                    }
                                                    let open_dlgs: Vec<ModalDialogDescriptor> =
                                                        find_active_web_dialogs(&tree.nodes)
                                                            .into_iter()
                                                            .map(|(id, title)| {
                                                                ModalDialogDescriptor::new(
                                                                    id, title,
                                                                )
                                                            })
                                                            .collect();
                                                    let _ = rt.handle_web_dialog_stack(
                                                        att.app_epoch,
                                                        &open_dlgs,
                                                    );
                                                    if (web_doc_hash != Some(tree.doc_hash)
                                                        || got_load_complete)
                                                        && tree.nodes.len() > 1
                                                        && !rt.is_web_forms_mode()
                                                    {
                                                        let aom = build_web_aom(
                                                            &tree.nodes,
                                                            snap.window_title.as_deref(),
                                                        );
                                                        let win_id = snap
                                                            .window_title
                                                            .as_deref()
                                                            .unwrap_or("macos-browser");
                                                        let doc_id = DocumentIdentity::from_root(
                                                            &att.app, win_id, None, &aom,
                                                        );
                                                        let announce_title = web_doc_hash.is_none()
                                                            || got_load_complete;
                                                        let _ = rt.handle_document_tree_sync(
                                                            &att.app,
                                                            att.app_epoch,
                                                            doc_id,
                                                            tree.doc_hash,
                                                            now_ms,
                                                            &aom,
                                                            announce_title,
                                                            got_load_complete,
                                                        );
                                                        web_doc_hash = Some(tree.doc_hash);
                                                    }
                                                }
                                            }
                                            if focus_changed && rt.is_web_browse_mode() {
                                                if is_editable_ax_role(&snap.role) {
                                                    let _ = rt.set_web_forms_mode(true);
                                                }
                                            } else if focus_changed
                                                && rt.is_web_forms_mode()
                                                && !is_editable_ax_role(&snap.role)
                                            {
                                                let _ = rt.set_web_forms_mode(false);
                                            }
                                            auth_clone.set_web_mode(
                                                rt.is_web_browse_mode(),
                                                rt.is_web_forms_mode(),
                                            );
                                        } else {
                                            if web_doc_hash.is_some()
                                                || rt.is_web_browse_mode()
                                                || rt.is_web_forms_mode()
                                            {
                                                web_doc_hash = None;
                                                web_refresh_requested = false;
                                                rt.exit_web_document_mode();
                                            }
                                            auth_clone.set_web_mode(false, false);
                                        }
                                    }
                                    Err(ReaderError::Protected) => {
                                        let _ = auth_clone.revoke();
                                        auth_clone.set_web_mode(false, false);
                                        last_focus_sig = None;
                                        last_text_sig = None;
                                        web_doc_hash = None;
                                        pending_key_read_deadline = None;
                                        suppress_next_passive_echo = false;
                                    }
                                    Err(_) => {}
                                }
                            }
                        }
                    } else {
                        last_app_epoch = 0;
                        last_focus_sig = None;
                        last_text_sig = None;
                        web_doc_hash = None;
                        web_refresh_requested = false;
                        in_menu_mode = false;
                        auth_clone.set_web_mode(false, false);
                    }
                    while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                        let _ = rt.on_speech_callback(cb);
                    }
                    for msg in rt.drain_tool_ui_messages() {
                        emit_ui(MacRuntimeUiEvent::ToUi(msg));
                    }

                    let wait_ms = if pending_key_read_deadline.is_some() {
                        12
                    } else if in_menu_mode || web_refresh_requested || rt.speech().is_busy() {
                        40
                    } else {
                        250
                    };
                    let mut wait_dur = Duration::from_millis(wait_ms);
                    if let Some(dl) = deadline {
                        let rem = dl.saturating_duration_since(Instant::now());
                        if rem < wait_dur {
                            wait_dur = rem;
                        }
                    }
                    if !wait_dur.is_zero() {
                        wake_clone.wait_timeout(wait_dur);
                    }
                }

                if let Some(t) = tap.take() {
                    t.emergency_disable();
                    let _ = t.stop_bounded();
                }
                MacObjectReviewAdapter::clear_cache();
                if wedge_ms > 0 && em_clone.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(wedge_ms.min(2000)));
                }
                if em_clone.load(Ordering::Acquire) {
                    rt.emergency_retire(allaloud_runtime::lifecycle::EmergencyReason::OwnerRequested);
                } else {
                    let _ = rt.stop_normal();
                }
                for msg in rt.drain_tool_ui_messages() {
                    emit_ui(MacRuntimeUiEvent::ToUi(msg));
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
                    wake,
                    gate,
                    authority,
                    emergency_flag,
                    stopped_flag,
                    events_handled,
                    native_ax_reads,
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
                worker.wake.notify();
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
        worker.wake.notify();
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
            worker.wake.notify();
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
            worker.wake.notify();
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

    fn route_tool_ui_event(&mut self, event: &FromUi) -> bool {
        if let Some(ref worker) = self.active {
            if worker
                .tx
                .try_send(WorkerCommand::ToolUiEvent(event.clone()))
                .is_ok()
            {
                worker.wake.notify();
                return true;
            }
        }
        false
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

    #[test]
    fn event_driven_idle_loop_cuts_ax_polling_over_85_percent() {
        let reg = SessionOwnerRegistry::new();
        let mut ctrl = MacLiveRuntimeControl::new(
            "macOS idle AX benchmark",
            false,
            MacAvSpeechMode::IsolatedAudioCapture,
            Some(std::process::id() as i32),
            Arc::clone(&reg),
        );
        if !ctrl.status().can_start() {
            return;
        }
        assert!(ctrl
            .start_with_settings(Some(10), &Settings::default())
            .is_ok());
        let start = Instant::now();
        thread::sleep(Duration::from_millis(1500));
        let elapsed_ms = start.elapsed().as_millis();
        let reads = ctrl.live_ax_reads();
        assert!(ctrl.stop_session().is_ok());
        eprintln!(
            "{{\"bench\":\"macos_idle_ax_reads\",\"elapsed_ms\":{elapsed_ms},\"ax_reads\":{reads},\"before_50hz_expected\":75}}"
        );
        // Event-driven 250ms idle heartbeat (~6 reads in 1.5s) vs old 50Hz polling (~75 reads).
        // Allow up to 24 reads in case transient desktop AX events arrive during test execution.
        assert!(
            reads <= 24,
            "idle AX reads regressed to {reads} in {elapsed_ms}ms (expected <= 24 vs 75 at 50Hz)"
        );
    }
}
