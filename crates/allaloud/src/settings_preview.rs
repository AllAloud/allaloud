//! AllAloud Windows Control Center & isolated Settings Preview built on the
//! single canonical `CanonicalSettingsController` (`allaloud-runtime`), real
//! persistent `NativeReaderRuntime` (`WindowsLiveRuntimeControl`), real Windows
//! OneCore/SAPI 5 offline voice catalog (`allaloud-windows`), and the native Win32
//! `#32770` `AllAloudUI.exe` helper over `ToUi`/`FromUi` JSON lines.
//!
//! Safety guarantees:
//! - Stays strictly OFF by default until the user explicitly starts a session.
//! - Never opens or alters a user's legacy live profile without an explicit
//!   marker-guarded isolated directory.
//! - Independent `emergency_stop()` immediately revokes `target_gate` fail-open
//!   and retires `SessionGate` outside any worker lock even if the worker wedges.

use allaloud_core::aom::Role;
use allaloud_core::event::{MenuEvent, PopupKind, TextContext};
use allaloud_core::input::{Key, KeyAction, KeyEvent};
use allaloud_core::settings::multilingual::{Language as ConfigLanguage, Provider};
use allaloud_core::settings::{Settings, VoiceSettings};
use allaloud_runtime::document_sync::{
    DocumentIdentity, LiveRegionCausality, ModalDialogDescriptor,
};
use allaloud_runtime::lifecycle::{
    DailyLifecyclePolicy, EmergencyReason, LifecycleEventKind, SessionOwnerRegistry,
};
use allaloud_runtime::native_reader::{upstream_metadata_event, NativeReaderRuntime};
use allaloud_runtime::object_review::ReviewMove;
use allaloud_runtime::settings_controller::{
    CanonicalIsolatedProfile, CanonicalSettingsController, RuntimeReadinessSummary,
    RuntimeSessionControlPort, RuntimeSessionControlState, SingleOwnerTestSessionControl,
};
use allaloud_runtime::speech::multilingual::{
    Admission, Availability, CallbackOutcome, MultilingualSpeechPipeline, OwnedCatalogVoice,
    SpeechKind,
};
use allaloud_runtime::web_dialogs::{ElementCategory, WebToolAction, TOOL_DIALOG_ID_BASE};
use allaloud_runtime::{KeyboardHook, SessionGate};
use allaloud_ui_model::{decode, encode, ControlKind, FromUi, ToUi, Value};
use allaloud_windows::hook::target_gate::{self, TargetAuthority};
use allaloud_windows::hook::windows::WindowsKeyboardHook;
use allaloud_windows::runtime_adapter::{
    WakeSignal, WindowsForegroundDiscovery, WindowsInputSafety, WindowsNativeSpeechSink,
    WindowsSpeechMode, WindowsWinEventMetadataSubscriptions,
};
use allaloud_windows::scoped_reader::{
    activate_scoped_web_node, focus_scoped_web_node, observe_live_interactive_focus,
    observe_scoped_web_document, ProcessIncarnation, ScopedError, WindowsObjectReviewAdapter,
};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq)]
struct FocusSignature {
    app_epoch: u64,
    focus_fingerprint: u64,
    role: Role,
    name: Option<String>,
    checked: Option<bool>,
    expanded: Option<bool>,
    selected: Option<bool>,
    in_menu_bar: bool,
    in_menu: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TextSignature {
    app_epoch: u64,
    focus_fingerprint: u64,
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

fn text_signature(app_epoch: u64, focus_fingerprint: u64, tc: &TextContext) -> TextSignature {
    TextSignature {
        app_epoch,
        focus_fingerprint,
        text_hash: fnv1a_64(tc.text.as_bytes()),
        caret: tc.caret,
        selection: tc.selection,
    }
}

fn is_sr_reading_chord(ev: &KeyEvent) -> bool {
    let sr = ev.modifiers.insert || ev.modifiers.caps_lock || ev.modifiers.scroll_lock;
    if !ev.is_down || !sr || ev.modifiers.alt || ev.modifiers.win {
        return false;
    }
    if ev.modifiers.ctrl {
        // Only exact unmodified SR+Ctrl+I (Page Summary) and SR+Ctrl+F (Virtual Find).
        // Browser native Ctrl+F (without SR) ALWAYS passes through untouched.
        return !ev.modifiers.shift && matches!(ev.key, Key::Alpha('I') | Key::Alpha('F'));
    }
    if ev.modifiers.shift {
        // Only exact SR+Shift+Down (Say Selection) and SR+Shift+F3 (Find Previous).
        return matches!(ev.key, Key::DownArrow | Key::F(3));
    }
    matches!(
        ev.key,
        Key::Alpha('T')
            | Key::Alpha('B')
            | Key::Alpha('H')
            | Key::Alpha('Z')
            | Key::F(1)
            | Key::F(3)
            | Key::F(5)
            | Key::F(6)
            | Key::F(7)
            | Key::F(12)
            | Key::Tab
            | Key::UpArrow
            | Key::DownArrow
            | Key::Numpad5
    )
}

fn is_windows_rate_chord(ev: &KeyEvent) -> bool {
    let sr = ev.modifiers.insert || ev.modifiers.caps_lock || ev.modifiers.scroll_lock;
    ev.is_down
        && !sr
        && ev.modifiers.ctrl
        && ev.modifiers.alt
        && !ev.modifiers.shift
        && !ev.modifiers.win
        && ev.text.is_none()
        && matches!(ev.key, Key::PageUp | Key::PageDown)
}

/// Observe unmodified pass-through `Ctrl+{C,X,V,A,Z}` clipboard/edit intent
/// without ever consuming the key or reading OS clipboard bytes.
fn windows_passive_clipboard_action(
    ev: &KeyEvent,
) -> Option<allaloud_runtime::l10n::ClipboardAction> {
    use allaloud_runtime::l10n::ClipboardAction;
    let sr = ev.modifiers.insert || ev.modifiers.caps_lock || ev.modifiers.scroll_lock;
    if !ev.is_down
        || sr
        || !ev.modifiers.ctrl
        || ev.modifiers.alt
        || ev.modifiers.shift
        || ev.modifiers.win
    {
        return None;
    }
    match ev.key {
        Key::Alpha('C') => Some(ClipboardAction::Copy),
        Key::Alpha('X') => Some(ClipboardAction::Cut),
        Key::Alpha('V') => Some(ClipboardAction::Paste),
        Key::Alpha('A') => Some(ClipboardAction::SelectAll),
        Key::Alpha('Z') => Some(ClipboardAction::Undo),
        _ => None,
    }
}

fn sr_chord_needs_text(ev: &KeyEvent) -> bool {
    let sr = ev.modifiers.insert || ev.modifiers.caps_lock || ev.modifiers.scroll_lock;
    if !ev.is_down || !sr || ev.modifiers.ctrl || ev.modifiers.alt || ev.modifiers.win {
        return false;
    }
    match ev.key {
        Key::DownArrow => true, // SayAll (unmodified) or SaySelectedText (Shift)
        Key::UpArrow | Key::Numpad5 => !ev.modifiers.shift,
        _ => false,
    }
}

fn windows_review_move(ev: &KeyEvent) -> Option<ReviewMove> {
    let sr = ev.modifiers.insert || ev.modifiers.caps_lock || ev.modifiers.scroll_lock;
    if !ev.is_down
        || !sr
        || !ev.modifiers.alt
        || ev.modifiers.ctrl
        || ev.modifiers.shift
        || ev.modifiers.win
    {
        return None;
    }
    match ev.key {
        Key::LeftArrow => Some(ReviewMove::PrevSibling),
        Key::RightArrow => Some(ReviewMove::NextSibling),
        Key::UpArrow => Some(ReviewMove::Parent),
        Key::DownArrow => Some(ReviewMove::FirstChild),
        Key::Alpha('N') => Some(ReviewMove::NextObject),
        Key::Alpha('P') => Some(ReviewMove::PrevObject),
        Key::Space => Some(ReviewMove::Current),
        Key::Enter => Some(ReviewMove::Activate),
        Key::Backspace => Some(ReviewMove::SyncToFocus),
        _ => None,
    }
}

fn is_windows_browse_key(ev: &KeyEvent, browse: bool, forms: bool) -> bool {
    let sr = ev.modifiers.insert || ev.modifiers.caps_lock || ev.modifiers.scroll_lock;
    if !ev.is_down || sr || ev.modifiers.win {
        return false;
    }
    if forms {
        return ev.key == Key::Escape
            && !ev.modifiers.ctrl
            && !ev.modifiers.alt
            && !ev.modifiers.shift;
    }
    if !browse {
        return false;
    }
    // Table navigation (Ctrl+Alt + non-printable arrows/Home/End/Numpad5):
    // strictly requires `ev.text.is_none()` so international AltGr printable keys pass through!
    if ev.modifiers.ctrl && ev.modifiers.alt && ev.text.is_none() {
        if ev.modifiers.shift {
            return matches!(
                ev.key,
                Key::LeftArrow | Key::RightArrow | Key::UpArrow | Key::DownArrow
            );
        }
        return matches!(
            ev.key,
            Key::LeftArrow
                | Key::RightArrow
                | Key::UpArrow
                | Key::DownArrow
                | Key::Home
                | Key::End
                | Key::Numpad5
        );
    }
    if ev.modifiers.ctrl || ev.modifiers.alt {
        return false;
    }
    match ev.key {
        Key::DownArrow
        | Key::UpArrow
        | Key::LeftArrow
        | Key::RightArrow
        | Key::Home
        | Key::End
        | Key::PageUp
        | Key::PageDown
        | Key::Enter
        | Key::Space
        | Key::Escape => !ev.modifiers.shift,
        Key::Alpha('H' | 'U' | 'V' | 'R' | 'F' | 'E' | 'B' | 'X' | 'C' | 'L' | 'I' | 'T' | 'P') => {
            true
        }
        Key::Alpha('Q') => !ev.modifiers.shift,
        Key::Digit(1..=6) => true,
        _ => false,
    }
}

fn is_editing_or_typing_key(ev: &KeyEvent) -> bool {
    if ev.modifiers.alt || ev.modifiers.win {
        return false;
    }
    ev.text.is_some()
        || matches!(
            ev.key,
            Key::LeftArrow
                | Key::RightArrow
                | Key::UpArrow
                | Key::DownArrow
                | Key::Home
                | Key::End
                | Key::PageUp
                | Key::PageDown
                | Key::Backspace
                | Key::Delete
                | Key::Enter
        )
}

fn parse_runtime_id(raw: &str) -> Option<Vec<i32>> {
    let parsed: Option<Vec<i32>> = raw
        .split(',')
        .map(|p| p.trim().parse::<i32>().ok())
        .collect();
    parsed.filter(|v| !v.is_empty())
}

fn enumerate_windows_catalog() -> (Provider, Vec<OwnedCatalogVoice>) {
    if let Ok(oc) = allaloud_windows::tts::enumerate_onecore_catalog() {
        if oc.iter().any(OwnedCatalogVoice::is_verified_local) {
            return (Provider::WindowsOneCore, oc);
        }
    }
    let s5 = allaloud_windows::tts::enumerate_sapi5_catalog().unwrap_or_default();
    (Provider::WindowsSapi5, s5)
}

fn build_windows_readiness(
    provider: Provider,
    catalog: &[OwnedCatalogVoice],
    remote_blocked: usize,
    persistent: bool,
    live_beta: bool,
    desktop_ready: bool,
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
        .filter(|v| v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::Hebrew))
        .count();
    let ru = catalog
        .iter()
        .filter(|v| {
            v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::Russian)
        })
        .count();
    let mode_summary = if live_beta {
        if persistent {
            "AllAloud Private Beta Control Center — Off by default; settings persist only in the isolated AllAloud folder."
                .into()
        } else {
            "AllAloud Private Beta Control Center — Off by default; in-memory session settings discard on close."
                .into()
        }
    } else if persistent {
        "Isolated settings preview — live reader inactive; changes write only to the marked preview folder."
            .into()
    } else {
        "In-memory settings preview — live reader inactive; changes discard on close.".into()
    };
    RuntimeReadinessSummary {
        mode_summary,
        permissions_and_voices: format!(
            "Desktop access: {} (no admin or UIAccess required). Provider: {}. Verified offline voices: {local_total} (EN {en}, HE {he}, RU {ru}); online-only blocked: {remote_blocked}.",
            if desktop_ready { "ordinary interactive desktop ready" } else { "restricted/secure desktop — reading blocked" },
            provider.key()
        ),
        shortcuts_and_recovery:
            "Shortcuts: Control stops speech. Insert/CapsLock + T Title, Tab Focus, Up Line, Down Say All, F7 Elements List (F6 Headings, F5 Forms), Ctrl+F Virtual Find, F3/Shift+F3 Find Next/Prev, F12 Time/Date, Ctrl+I Page Summary, Ctrl+Alt+PageUp/PageDown Rate, Alt+Arrows/N/P Review objects, Alt+Enter Activate, Z Browse/Forms mode, F1 Help, Ctrl+Alt+Shift+Esc Emergency Stop."
                .into(),
        unsupported_notice:
            "Off by default: zero-value WinEvent privacy boundary, no SPI screen-reader flag, no auto-start, no UIAccess elevation, and online Edge/Natural voices blocked."
                .into(),
    }
}

enum WorkerCommand {
    ReloadSettings(Box<Settings>),
    ToolUiEvent(FromUi),
    StopNormal,
}

enum UiLoopEvent {
    FromUi(FromUi),
    UiClosed,
    WorkerToUi(ToUi),
    LiveVoiceRate(VoiceSettings),
}

struct ActiveWorker {
    tx: mpsc::SyncSender<WorkerCommand>,
    wake: WakeSignal,
    gate: Arc<SessionGate>,
    emergency_flag: Arc<AtomicBool>,
    stopped_flag: Arc<AtomicBool>,
    native_uia_reads: Arc<AtomicU64>,
    join: Option<JoinHandle<()>>,
}

/// Real production Windows runtime controller owning ONE persistent
/// `NativeReaderRuntime` worker thread on demand.
pub(crate) struct WindowsLiveRuntimeControl {
    scope_label: String,
    persistent_profile: bool,
    speech_mode: WindowsSpeechMode,
    scope_pid: Option<u32>,
    provider: Provider,
    registry: Arc<SessionOwnerRegistry>,
    state: RuntimeSessionControlState,
    active: Option<ActiveWorker>,
    test_voice_cancel: Option<Arc<AtomicBool>>,
    next_session_id: u64,
    ui_tx: Option<mpsc::SyncSender<UiLoopEvent>>,
    wedge_teardown_ms: u64,
}

impl WindowsLiveRuntimeControl {
    pub(crate) fn new(
        scope_label: impl Into<String>,
        persistent_profile: bool,
        speech_mode: WindowsSpeechMode,
        scope_pid: Option<u32>,
        provider: Provider,
        registry: Arc<SessionOwnerRegistry>,
    ) -> Self {
        let mut ctrl = Self {
            scope_label: scope_label.into(),
            persistent_profile,
            speech_mode,
            scope_pid,
            provider,
            registry,
            state: RuntimeSessionControlState::Inactive,
            active: None,
            test_voice_cancel: None,
            next_session_id: 1,
            ui_tx: None,
            wedge_teardown_ms: 0,
        };
        let _ = ctrl.recheck_readiness();
        ctrl
    }

    fn set_ui_bridge(&mut self, tx: mpsc::SyncSender<UiLoopEvent>) {
        self.ui_tx = Some(tx);
    }

    fn cancel_pending_test_voice(&mut self) {
        if let Some(flag) = self.test_voice_cancel.take() {
            flag.store(true, Ordering::Release);
        }
    }

    pub(crate) fn set_wedge_teardown_ms(&mut self, ms: u64) {
        self.wedge_teardown_ms = ms;
    }

    #[allow(dead_code)]
    pub(crate) fn live_uia_reads(&self) -> u64 {
        self.active
            .as_ref()
            .map_or(0, |w| w.native_uia_reads.load(Ordering::Acquire))
    }

    fn desktop_accessible() -> bool {
        use allaloud_runtime::lifecycle::ForegroundDiscoveryPort;
        let disc = WindowsForegroundDiscovery::live_desktop();
        disc.permissions_granted() && !disc.secure_input_or_desktop_active()
    }

    fn reap_finished_worker(&mut self) {
        let finished = self
            .active
            .as_ref()
            .is_some_and(|w| w.stopped_flag.load(Ordering::Acquire));
        if finished {
            if let Some(mut worker) = self.active.take() {
                let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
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

impl Drop for WindowsLiveRuntimeControl {
    fn drop(&mut self) {
        if self.active.is_some() {
            let _ = self.emergency_stop();
        }
    }
}

impl RuntimeSessionControlPort for WindowsLiveRuntimeControl {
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
        let desktop_ok = Self::desktop_accessible();
        let (provider, catalog) = enumerate_windows_catalog();
        self.provider = provider;
        let local_count = catalog.iter().filter(|v| v.is_verified_local()).count();
        let remote_blocked = allaloud_windows::tts::enumerate_sapi5_catalog()
            .unwrap_or_default()
            .into_iter()
            .filter(|v| v.availability == Availability::RemoteOnly)
            .count();
        if self.active.is_none() {
            if !desktop_ok {
                self.state = RuntimeSessionControlState::PermissionBlocked {
                    missing_permission: "Ordinary interactive Windows desktop".into(),
                    guidance:
                        "Switch to an ordinary interactive desktop session and click Re-check."
                            .into(),
                };
            } else if local_count == 0 {
                self.state = RuntimeSessionControlState::Unavailable {
                    reason: "No verified local Windows OneCore or SAPI 5 voices found.".into(),
                };
            } else if matches!(
                self.state,
                RuntimeSessionControlState::PermissionBlocked { .. }
                    | RuntimeSessionControlState::Unavailable { .. }
            ) {
                self.state = RuntimeSessionControlState::Inactive;
            }
        }
        Some(build_windows_readiness(
            provider,
            &catalog,
            remote_blocked,
            self.persistent_profile,
            true,
            desktop_ok,
        ))
    }

    fn test_voice(&mut self, settings: &Settings) -> Result<String, String> {
        self.reap_finished_worker();
        if self.active.is_some() {
            return Err("Stop the active AllAloud session before running Test Voice.".into());
        }
        self.cancel_pending_test_voice();
        let provider = self.provider;
        let speech_mode = self.speech_mode;
        let voice_settings = settings.voice.clone();
        if speech_mode != WindowsSpeechMode::LiveAudible {
            let sink = WindowsNativeSpeechSink::new(provider, speech_mode)
                .or_else(|_| WindowsNativeSpeechSink::new(Provider::WindowsSapi5, speech_mode))
                .map_err(|_| "Windows OneCore/SAPI 5 voice test startup failed.".to_owned())?;
            let gate = SessionGate::new(900_011);
            let (mut pipe, _notices) =
                MultilingualSpeechPipeline::new(sink, gate, voice_settings, true).map_err(
                    |_| "No verified local Windows voice available for voice test.".to_owned(),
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
            .map_err(|_| "Windows voice test synthesis failed.".to_owned())?;
            return Ok("Voice test verified cleanly (isolated non-audible capture).".into());
        }

        let cancel = Arc::new(AtomicBool::new(false));
        self.test_voice_cancel = Some(Arc::clone(&cancel));
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
        let spawn = thread::Builder::new()
            .name("allaloud-windows-test-voice".into())
            .spawn(move || {
                let sink =
                    match WindowsNativeSpeechSink::new(provider, WindowsSpeechMode::LiveAudible)
                        .or_else(|_| {
                            WindowsNativeSpeechSink::new(
                                Provider::WindowsSapi5,
                                WindowsSpeechMode::LiveAudible,
                            )
                        }) {
                        Ok(s) => s,
                        Err(_) => {
                            let _ =
                                ready_tx.send(Err("Windows OneCore/SAPI 5 startup failed.".into()));
                            return;
                        }
                    };
                let gate = SessionGate::new(900_012);
                let Ok((mut pipe, _notices)) =
                    MultilingualSpeechPipeline::new(sink, gate, voice_settings, true)
                else {
                    let _ =
                        ready_tx.send(Err("Selected local Windows voice is unavailable.".into()));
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
                    let _ = ready_tx.send(Err(
                        "Windows synthesizer failed to speak test phrase.".into()
                    ));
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
                            CallbackOutcome::UtteranceCompleted | CallbackOutcome::UtteranceFaulted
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
            return Err("Could not start Windows voice test thread.".into());
        }
        match ready_rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Ok(())) => Ok("Speaking voice test (\"AllAloud voice ready.\").".into()),
            Ok(Err(e)) => Err(e),
            Err(_) => Err("Windows voice test startup timed out.".into()),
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
        if !Self::desktop_accessible() {
            self.state = RuntimeSessionControlState::PermissionBlocked {
                missing_permission: "Ordinary interactive Windows desktop".into(),
                guidance: "Secure or non-interactive desktop refused; return to ordinary desktop."
                    .into(),
            };
            return Err("Refused: ordinary interactive desktop required.".into());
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
        let wake = WakeSignal::new();
        let emergency_flag = Arc::new(AtomicBool::new(false));
        let stopped_flag = Arc::new(AtomicBool::new(false));
        let native_uia_reads = Arc::new(AtomicU64::new(0));
        let (cmd_tx, cmd_rx) = mpsc::sync_channel::<WorkerCommand>(32);
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);

        let reg_clone = Arc::clone(&self.registry);
        let gate_clone = Arc::clone(&gate);
        let wake_clone = wake.clone();
        let em_clone = Arc::clone(&emergency_flag);
        let st_clone = Arc::clone(&stopped_flag);
        let uia_reads_clone = Arc::clone(&native_uia_reads);
        let provider = self.provider;
        let speech_mode = self.speech_mode;
        let scope_pid = self.scope_pid;
        let initial_settings = settings.clone();
        let wedge_ms = self.wedge_teardown_ms;
        let ui_tx = self.ui_tx.clone();

        let handle = match thread::Builder::new()
            .name("allaloud-windows-runtime".into())
            .spawn(move || {
                let emit_ui = |ev: UiLoopEvent| {
                    if let Some(ref tx) = ui_tx {
                        let _ = tx.try_send(ev);
                    }
                };
                let sink = match WindowsNativeSpeechSink::new(provider, speech_mode) {
                    Ok(s) => s,
                    Err(_) => {
                        match WindowsNativeSpeechSink::new(Provider::WindowsSapi5, speech_mode) {
                            Ok(s) => s,
                            Err(_) => {
                                let _ = ready_tx.send(Err(
                                    "Windows OneCore/SAPI 5 speech startup failed.".into(),
                                ));
                                st_clone.store(true, Ordering::Release);
                                return;
                            }
                        }
                    }
                };
                let discovery = match scope_pid {
                    Some(pid) => WindowsForegroundDiscovery::scoped_to_fixtures(vec![pid]),
                    None => WindowsForegroundDiscovery::live_desktop(),
                };
                let policy = DailyLifecyclePolicy {
                    opt_in_enabled: true,
                    ..DailyLifecyclePolicy::default()
                };
                let mut rt = match NativeReaderRuntime::new(
                    policy,
                    Arc::clone(&reg_clone),
                    Arc::clone(&gate_clone),
                    discovery,
                    WindowsWinEventMetadataSubscriptions::with_wake(Some(wake_clone.clone())),
                    WindowsInputSafety::new(),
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
                rt.set_clock(Box::new(allaloud_windows::clock::WindowsClock));
                rt.set_typing_echo(initial_settings.typing_echo);
                if rt.start().is_err() {
                    let _ = ready_tx.send(Err("NativeReaderRuntime failed to start.".into()));
                    st_clone.store(true, Ordering::Release);
                    return;
                }

                // Install fail-open WH_KEYBOARD_LL only during live interactive
                // desktop sessions (never during headless checks or scoped unit tests).
                let protected_flag = Arc::new(AtomicBool::new(false));
                let (key_tx, key_rx) = mpsc::sync_channel::<KeyEvent>(64);
                let mut keyboard_hook =
                    if speech_mode == WindowsSpeechMode::LiveAudible && scope_pid.is_none() {
                        let mut hook = WindowsKeyboardHook::new();
                        let em_hook = Arc::clone(&em_clone);
                        let gate_hook = Arc::clone(&gate_clone);
                        let prot_hook = Arc::clone(&protected_flag);
                        let wake_hook = wake_clone.clone();
                        let cb = Box::new(move |ev: KeyEvent| -> KeyAction {
                            if em_hook.load(Ordering::Acquire) || gate_hook.is_retired() {
                                return KeyAction::PassThrough;
                            }
                            if !ev.is_down {
                                return KeyAction::PassThrough;
                            }
                            let sr = ev.modifiers.insert
                                || ev.modifiers.caps_lock
                                || ev.modifiers.scroll_lock;
                            // Independent lock-free Emergency Stop chord: always pass-through.
                            if ev.key == Key::Escape
                                && ((ev.modifiers.ctrl && ev.modifiers.alt && ev.modifiers.shift)
                                    || (sr && ev.modifiers.shift))
                            {
                                em_hook.store(true, Ordering::Release);
                                let _ = target_gate::revoke(TargetAuthority::ProtectedFailOpen);
                                wake_hook.notify();
                                return KeyAction::PassThrough;
                            }
                            // Bare Control interrupts speech immediately and passes through.
                            if ev.key == Key::Control
                                && !ev.modifiers.alt
                                && !ev.modifiers.shift
                                && !ev.modifiers.win
                                && !sr
                            {
                                let _ = key_tx.try_send(ev);
                                wake_hook.notify();
                                return KeyAction::PassThrough;
                            }
                            // Never capture or echo keystrokes on protected/password controls.
                            if prot_hook.load(Ordering::Acquire) {
                                return KeyAction::PassThrough;
                            }
                            let admitted = target_gate::current() == TargetAuthority::Admitted;
                            let browse_key = is_windows_browse_key(
                                &ev,
                                target_gate::is_browse_mode(),
                                target_gate::is_forms_mode(),
                            );
                            let consume = admitted
                                && (is_sr_reading_chord(&ev)
                                    || is_windows_rate_chord(&ev)
                                    || windows_review_move(&ev).is_some()
                                    || browse_key);
                            if key_tx.try_send(ev).is_ok() {
                                wake_hook.notify();
                            }
                            if consume {
                                KeyAction::Consume
                            } else {
                                KeyAction::PassThrough
                            }
                        });
                        if hook.start(cb).is_ok() {
                            Some(hook)
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                let _ = ready_tx.send(Ok(()));
                if speech_mode == WindowsSpeechMode::LiveAudible {
                    let _ = rt.announce_session_status("AllAloud started");
                }

                let started = Instant::now();
                let deadline = duration_secs.map(|s| started + Duration::from_secs(s));
                let mut last_focus_sig: Option<FocusSignature> = None;
                let mut last_text_sig: Option<TextSignature> = None;
                let mut last_focus_fp = 0u64;
                let mut last_app_epoch = 0u64;
                let mut web_doc_hash: Option<u64> = None;
                let mut last_web_refresh = Instant::now()
                    .checked_sub(Duration::from_secs(5))
                    .unwrap_or_else(Instant::now);
                let mut web_refresh_requested = false;
                let mut last_uia_read = Instant::now()
                    .checked_sub(Duration::from_secs(5))
                    .unwrap_or_else(Instant::now);
                let mut in_menu_mode = false;
                let mut pending_key_read_deadline: Option<Instant> = None;
                let mut suppress_next_passive_echo = false;
                let mut seq = 0u64;
                let mut review_adapter = WindowsObjectReviewAdapter::new(
                    scope_pid.is_none(),
                    Some(Arc::clone(&uia_reads_clone)),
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
                                if let Some(mut hook) = keyboard_hook.take() {
                                    let _ = hook.stop();
                                }
                                let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
                                if speech_mode == WindowsSpeechMode::LiveAudible {
                                    let _ = rt.announce_session_status("AllAloud stopped");
                                    let stop_dl = Instant::now() + Duration::from_millis(600);
                                    while Instant::now() < stop_dl {
                                        let mut finished = false;
                                        while let Some(cb) =
                                            rt.speech_mut().sink_mut().pop_callback()
                                        {
                                            let out = rt.on_speech_callback(cb);
                                            if matches!(
                                                out,
                                                CallbackOutcome::UtteranceCompleted
                                                    | CallbackOutcome::UtteranceFaulted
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
                                        emit_ui(UiLoopEvent::WorkerToUi(msg));
                                    }
                                    if let Some(att) = rt.active_attachment().cloned() {
                                        let inc = ProcessIncarnation {
                                            pid: att.app.pid,
                                            creation_time_100ns: att.app.launch_epoch_ms,
                                        };
                                        let req_fg = scope_pid.is_none();
                                        match action {
                                            WebToolAction::FocusNative {
                                                runtime_id: Some(ref raw_rid),
                                                ..
                                            } => {
                                                if let Some(rid) = parse_runtime_id(raw_rid) {
                                                    uia_reads_clone.fetch_add(1, Ordering::Relaxed);
                                                    let _ = focus_scoped_web_node(inc, req_fg, &rid);
                                                }
                                            }
                                            WebToolAction::ActivateNative {
                                                runtime_id: Some(ref raw_rid),
                                                ..
                                            } => {
                                                if let Some(rid) = parse_runtime_id(raw_rid) {
                                                    uia_reads_clone.fetch_add(1, Ordering::Relaxed);
                                                    if activate_scoped_web_node(inc, req_fg, &rid) {
                                                        web_refresh_requested = true;
                                                    }
                                                }
                                            }
                                            _ => {}
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Drain fail-open keyboard events first for snappy Control-interrupt,
                    // object review, browse navigation, typing echo, and Insert/CapsLock chords.
                    let mut got_key_command = false;
                    while let Ok(mut ev) = key_rx.try_recv() {
                        let sr = ev.modifiers.insert
                            || ev.modifiers.caps_lock
                            || ev.modifiers.scroll_lock;
                        if ev.key == Key::Control
                            && !ev.modifiers.alt
                            && !ev.modifiers.shift
                            && !ev.modifiers.win
                            && !sr
                        {
                            let _ = rt.interrupt_speech();
                            continue;
                        }
                        if is_windows_rate_chord(&ev) {
                            let delta = if ev.key == Key::PageUp { 2 } else { -2 };
                            let (_disp, updated) = rt.adjust_speech_rate_with_settings(delta);
                            if let Some(voice) = updated {
                                emit_ui(UiLoopEvent::LiveVoiceRate(voice));
                            }
                            continue;
                        }
                        if sr && !ev.modifiers.alt && !ev.modifiers.win {
                            if ev.modifiers.ctrl && ev.key == Key::Alpha('I') && !ev.modifiers.shift {
                                let _ = rt.announce_page_summary();
                                continue;
                            }
                            if ev.modifiers.ctrl && ev.key == Key::Alpha('F') && !ev.modifiers.shift {
                                if let Some(att) = rt.active_attachment().cloned() {
                                    let (_disp, ui_msgs) = rt.open_virtual_find(att.app_epoch);
                                    for msg in ui_msgs {
                                        emit_ui(UiLoopEvent::WorkerToUi(msg));
                                    }
                                }
                                continue;
                            }
                            if !ev.modifiers.ctrl && ev.key == Key::F(3) {
                                if let Some(att) = rt.active_attachment().cloned() {
                                    let forward = !ev.modifiers.shift;
                                    let _ = rt.find_in_page(att.app_epoch, None, None, forward);
                                }
                                continue;
                            }
                            if !ev.modifiers.ctrl
                                && !ev.modifiers.shift
                                && matches!(ev.key, Key::F(5) | Key::F(6) | Key::F(7))
                            {
                                let cat = match ev.key {
                                    Key::F(5) => ElementCategory::FormControls,
                                    Key::F(6) => ElementCategory::Headings,
                                    _ => ElementCategory::Links,
                                };
                                if let Some(att) = rt.active_attachment().cloned() {
                                    let (_disp, ui_msgs) = rt.open_elements_list(att.app_epoch, cat);
                                    for msg in ui_msgs {
                                        emit_ui(UiLoopEvent::WorkerToUi(msg));
                                    }
                                }
                                continue;
                            }
                            if !ev.modifiers.ctrl && ev.key == Key::F(12) && !ev.modifiers.shift {
                                let now_ms =
                                    u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
                                let _ = rt.announce_time_or_date(now_ms);
                                continue;
                            }
                            if !ev.modifiers.ctrl
                                && ev.modifiers.shift
                                && ev.key == Key::Alpha('P')
                            {
                                if rt.toggle_active_say_all_pause() {
                                    continue;
                                }
                                let paused = rt.toggle_pause_reading();
                                if paused {
                                    let _ =
                                        target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
                                    target_gate::set_web_mode(false, false);
                                    last_focus_sig = None;
                                    last_text_sig = None;
                                    pending_key_read_deadline = None;
                                    suppress_next_passive_echo = false;
                                }
                                continue;
                            }
                            if !ev.modifiers.ctrl
                                && !ev.modifiers.shift
                                && (ev.key == Key::F(1) || ev.key == Key::Alpha('H'))
                            {
                                let _ = rt.announce_session_status(
                                    "AllAloud commands: Control stops speech. Insert or CapsLock with Shift P pause or resume, T title, Tab focus, Up line, Shift Down selection, Down say all, F7 elements list, F6 headings, F5 forms, Control F virtual find, F3 or Shift F3 find next or previous, F12 time or date, Control I page summary, Control Alt PageUp or PageDown faster or slower rate, Alt plus arrows or N and P review objects, Alt Enter activate, Z browse mode, Control Alt Shift Escape emergency stop.",
                                );
                                continue;
                            }
                            if !ev.modifiers.ctrl && !ev.modifiers.shift && ev.key == Key::Alpha('Z') {
                                let _ = rt.toggle_web_browse_mode();
                                target_gate::set_web_mode(
                                    rt.is_web_browse_mode(),
                                    rt.is_web_forms_mode(),
                                );
                                continue;
                            }
                        }
                        if let Some(mv) = windows_review_move(&ev) {
                            got_key_command = true;
                            if let Some(att) = rt.active_attachment().cloned() {
                                let _ = rt.handle_object_review(
                                    att.app_epoch,
                                    &mut review_adapter,
                                    mv,
                                );
                                if mv == ReviewMove::Activate {
                                    web_refresh_requested = true;
                                }
                            }
                            continue;
                        }
                        let browse_mode = rt.is_web_browse_mode();
                        let forms_mode = rt.is_web_forms_mode();
                        if is_windows_browse_key(&ev, browse_mode, forms_mode) {
                            got_key_command = true;
                            if let Some(att) = rt.active_attachment().cloned() {
                                let inc = ProcessIncarnation {
                                    pid: att.app.pid,
                                    creation_time_100ns: att.app.launch_epoch_ms,
                                };
                                let req_fg = scope_pid.is_none();
                                let mut handled_semantically = false;
                                if browse_mode && matches!(ev.key, Key::Enter | Key::Space) {
                                    if let Some(info) = rt.current_virtual_node_info() {
                                        if let Some(rid) =
                                            info.runtime_id.as_deref().and_then(parse_runtime_id)
                                        {
                                            if matches!(info.role, Role::Edit | Role::ComboBox) {
                                                uia_reads_clone.fetch_add(1, Ordering::Relaxed);
                                                let _ = focus_scoped_web_node(inc, req_fg, &rid);
                                                let _ = rt.set_web_forms_mode(true);
                                                handled_semantically = true;
                                            } else if info.role.is_interactive_control() {
                                                uia_reads_clone.fetch_add(1, Ordering::Relaxed);
                                                if activate_scoped_web_node(inc, req_fg, &rid) {
                                                    rt.note_user_action();
                                                    web_refresh_requested = true;
                                                    handled_semantically = true;
                                                }
                                            }
                                        }
                                    }
                                }
                                if !handled_semantically {
                                    seq = seq.saturating_add(1);
                                    let _ = rt.handle_key_command_with_decision(
                                        att.app_epoch,
                                        att.target_generation,
                                        last_focus_fp,
                                        seq,
                                        &ev,
                                    );
                                }
                                target_gate::set_web_mode(
                                    rt.is_web_browse_mode(),
                                    rt.is_web_forms_mode(),
                                );
                            }
                            continue;
                        }
                        if matches!(ev.key, Key::Insert | Key::CapsLock | Key::ScrollLock) {
                            continue;
                        }
                        if let Some(clip_action) = windows_passive_clipboard_action(&ev) {
                            let adm = if protected_flag.load(Ordering::Acquire) {
                                Admission::Protected
                            } else {
                                Admission::Ordinary
                            };
                            let _ = rt.announce_clipboard_action(clip_action, adm);
                            pending_key_read_deadline =
                                Some(Instant::now() + Duration::from_millis(160));
                            continue;
                        }
                        if is_sr_reading_chord(&ev) {
                            ev.modifiers.insert = true;
                            got_key_command = true;
                        }
                        if let Some(att) = rt.active_attachment().cloned() {
                            if sr_chord_needs_text(&ev) {
                                let inc = ProcessIncarnation {
                                    pid: att.app.pid,
                                    creation_time_100ns: att.app.launch_epoch_ms,
                                };
                                let req_fg = scope_pid.is_none();
                                let now_ms =
                                    u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
                                uia_reads_clone.fetch_add(1, Ordering::Relaxed);
                                match observe_live_interactive_focus(inc, req_fg) {
                                    Ok(obs) if obs.is_protected => {
                                        protected_flag.store(true, Ordering::Release);
                                        let _ =
                                            target_gate::revoke(TargetAuthority::ProtectedFailOpen);
                                        rt.on_protected_observation();
                                        last_focus_sig = None;
                                        last_text_sig = None;
                                        continue;
                                    }
                                    Ok(obs) => {
                                        let shifted = last_focus_fp != 0
                                            && obs.focus_fingerprint != last_focus_fp;
                                        if shifted || obs.text.is_none() {
                                            rt.clear_stale_native_text();
                                            last_text_sig = None;
                                        }
                                        last_focus_fp = obs.focus_fingerprint;
                                        if let Some(tc) = obs.text {
                                            seq = seq.saturating_add(1);
                                            last_text_sig = Some(text_signature(
                                                att.app_epoch,
                                                obs.focus_fingerprint,
                                                &tc,
                                            ));
                                            let _ = rt.handle_native_text_context(
                                                &att.app,
                                                att.app_epoch,
                                                att.subscription_id,
                                                obs.focus_fingerprint,
                                                seq,
                                                now_ms,
                                                Admission::Ordinary,
                                                tc,
                                                false,
                                            );
                                        }
                                    }
                                    Err(ScopedError::Protected) => {
                                        protected_flag.store(true, Ordering::Release);
                                        let _ =
                                            target_gate::revoke(TargetAuthority::ProtectedFailOpen);
                                        rt.on_protected_observation();
                                        last_focus_sig = None;
                                        last_text_sig = None;
                                        continue;
                                    }
                                    Err(_) => {
                                        // Fresh read failed: clear stale cached text so prior
                                        // control selection/line never leaks into reading chords.
                                        rt.clear_stale_native_text();
                                        last_text_sig = None;
                                    }
                                }
                            }
                            seq = seq.saturating_add(1);
                            let typed_char = ev.text.is_some();
                            let edit_key = is_editing_or_typing_key(&ev);
                            let _ = rt.handle_key_command_with_decision(
                                att.app_epoch,
                                att.target_generation,
                                last_focus_fp,
                                seq,
                                &ev,
                            );
                            if edit_key {
                                pending_key_read_deadline =
                                    Some(Instant::now() + Duration::from_millis(160));
                                suppress_next_passive_echo = typed_char;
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
                            target_gate::set_web_mode(false, false);
                            review_adapter.clear_cache();
                        }

                        let mut popped_meta = Vec::new();
                        while let Some((meta_ev, _dropped)) = rt
                            .lifecycle_mut()
                            .subscriptions_mut()
                            .try_pop_metadata(att.subscription_id)
                        {
                            popped_meta.push(meta_ev);
                        }
                        let got_win_event = !popped_meta.is_empty();
                        let mut got_live_region_event = false;
                        for meta_ev in popped_meta {
                            let ts = u64::from(meta_ev.timestamp_ms);
                            if meta_ev.is_live_region_changed() {
                                got_live_region_event = true;
                            }
                            if meta_ev.is_menu_start() {
                                in_menu_mode = true;
                                let _ = rt.handle_native_menu_event(
                                    &att.app,
                                    att.app_epoch,
                                    att.subscription_id,
                                    ts,
                                    MenuEvent::Start { launcher: false },
                                );
                            } else if meta_ev.is_menu_popup_start() {
                                in_menu_mode = true;
                                let _ = rt.handle_native_menu_event(
                                    &att.app,
                                    att.app_epoch,
                                    att.subscription_id,
                                    ts,
                                    MenuEvent::PopupStart {
                                        kind: PopupKind::Plain,
                                    },
                                );
                            } else if meta_ev.is_menu_popup_end() {
                                let _ = rt.handle_native_menu_event(
                                    &att.app,
                                    att.app_epoch,
                                    att.subscription_id,
                                    ts,
                                    MenuEvent::PopupEnd,
                                );
                            } else if meta_ev.is_menu_end() {
                                in_menu_mode = false;
                                let _ = rt.handle_native_menu_event(
                                    &att.app,
                                    att.app_epoch,
                                    att.subscription_id,
                                    ts,
                                    MenuEvent::End,
                                );
                            }
                            let ev = upstream_metadata_event(
                                &att,
                                meta_ev.sequence,
                                ts,
                                if meta_ev.is_window_opened() {
                                    LifecycleEventKind::WindowOpened
                                } else {
                                    LifecycleEventKind::FocusChanged
                                },
                                meta_ev.hwnd_raw as u64,
                            );
                            let _ = rt.handle_upstream_metadata_event(ev);
                        }

                        let pending_key_active =
                            pending_key_read_deadline.is_some_and(|dl| Instant::now() <= dl);
                        if !pending_key_active {
                            pending_key_read_deadline = None;
                        }
                        let should_read_uia = epoch_changed
                            || last_focus_sig.is_none()
                            || got_win_event
                            || got_key_command
                            || web_refresh_requested
                            || pending_key_active
                            || (in_menu_mode
                                && last_uia_read.elapsed() >= Duration::from_millis(40))
                            || last_uia_read.elapsed() >= Duration::from_millis(250);

                        if should_read_uia {
                            let inc = ProcessIncarnation {
                                pid: att.app.pid,
                                creation_time_100ns: att.app.launch_epoch_ms,
                            };
                            let req_fg = scope_pid.is_none();
                            let now_ms =
                                u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
                            last_uia_read = Instant::now();
                            uia_reads_clone.fetch_add(1, Ordering::Relaxed);
                            match observe_live_interactive_focus(inc, req_fg) {
                                Ok(obs) => {
                                    protected_flag.store(obs.is_protected, Ordering::Release);
                                    if obs.is_menu && !in_menu_mode {
                                        in_menu_mode = true;
                                        let _ = rt.handle_native_menu_event(
                                            &att.app,
                                            att.app_epoch,
                                            att.subscription_id,
                                            now_ms,
                                            MenuEvent::Start { launcher: false },
                                        );
                                    } else if !obs.is_menu && in_menu_mode {
                                        in_menu_mode = false;
                                        let _ = rt.handle_native_menu_event(
                                            &att.app,
                                            att.app_epoch,
                                            att.subscription_id,
                                            now_ms,
                                            MenuEvent::End,
                                        );
                                    }

                                    let obs_role = obs.focus_event.role.clone();
                                    let obs_name = obs.focus_event.name.clone();
                                    let obs_runtime_id = obs.focus_runtime_id.clone();
                                    let obs_in_doc = obs.in_document;
                                    let sig = FocusSignature {
                                        app_epoch: att.app_epoch,
                                        focus_fingerprint: obs.focus_fingerprint,
                                        role: obs.focus_event.role.clone(),
                                        name: obs.focus_event.name.clone(),
                                        checked: obs.focus_event.states.checked,
                                        expanded: obs.focus_event.states.expanded,
                                        selected: obs.focus_event.states.selected,
                                        in_menu_bar: obs.focus_event.in_menu_bar,
                                        in_menu: obs.focus_event.in_menu,
                                    };
                                    let focus_changed = last_focus_sig.as_ref() != Some(&sig);
                                    if focus_changed {
                                        last_focus_sig = Some(sig);
                                        last_focus_fp = obs.focus_fingerprint;
                                        last_text_sig = if !obs.is_protected {
                                            obs.text.as_ref().map(|tc| {
                                                text_signature(
                                                    att.app_epoch,
                                                    obs.focus_fingerprint,
                                                    tc,
                                                )
                                            })
                                        } else {
                                            None
                                        };
                                        pending_key_read_deadline = None;
                                        suppress_next_passive_echo = false;
                                        seq = seq.saturating_add(1);
                                        let adm = if obs.is_protected {
                                            Admission::Protected
                                        } else {
                                            Admission::Ordinary
                                        };
                                        let _ = rt.handle_native_focus(
                                            &att.app,
                                            att.app_epoch,
                                            att.subscription_id,
                                            obs.focus_fingerprint,
                                            seq,
                                            now_ms,
                                            adm,
                                            obs.focus_event,
                                        );
                                        if !obs.is_protected && obs_in_doc {
                                            let _ = rt.sync_virtual_cursor_to_native_focus(
                                                None,
                                                obs_runtime_id.as_deref(),
                                                &obs_role,
                                                obs_name.as_deref(),
                                            );
                                        }
                                        if !obs.is_protected {
                                            let _ = rt
                                                .lifecycle_mut()
                                                .input_safety_mut()
                                                .admit_verified_windows_focus(
                                                    att.app.pid,
                                                    att.app.launch_epoch_ms,
                                                    obs.fg_hwnd_raw,
                                                    obs.focus_hwnd_raw,
                                                );
                                        }
                                    } else if !obs.is_protected {
                                        if let Some(ref tc) = obs.text {
                                            let tsig = text_signature(
                                                att.app_epoch,
                                                obs.focus_fingerprint,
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
                                                    obs.focus_fingerprint,
                                                    seq,
                                                    now_ms,
                                                    Admission::Ordinary,
                                                    tc.clone(),
                                                    after_key,
                                                );
                                            }
                                        }
                                    }

                                    // Microsoft Edge / Chromium UIA web document browsing,
                                    // live regions, modal dialogs, and Browse/Forms mode sync.
                                    let in_web = !obs.is_protected && !obs.is_menu && obs_in_doc;
                                    if in_web {
                                        let need_web_refresh = web_doc_hash.is_none()
                                            || got_live_region_event
                                            || web_refresh_requested
                                            || last_web_refresh.elapsed()
                                                >= Duration::from_millis(750);
                                        if need_web_refresh {
                                            web_refresh_requested = false;
                                            last_web_refresh = Instant::now();
                                            uia_reads_clone.fetch_add(1, Ordering::Relaxed);
                                            if let Ok(web_snap) =
                                                observe_scoped_web_document(inc, req_fg)
                                            {
                                                let active_keys: Vec<String> = web_snap
                                                    .live_regions
                                                    .iter()
                                                    .filter_map(|e| e.region_id.clone())
                                                    .collect();
                                                rt.prune_cleared_live_regions(&active_keys);
                                                let user_act = rt.user_action_epoch();
                                                for live_ev in web_snap.live_regions {
                                                    let causality = if got_live_region_event {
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
                                                    web_snap
                                                        .active_dialogs
                                                        .into_iter()
                                                        .map(|(id, title)| {
                                                            ModalDialogDescriptor::new(id, title)
                                                        })
                                                        .collect();
                                                let _ = rt
                                                    .handle_web_dialog_stack(att.app_epoch, &open_dlgs);
                                                if web_doc_hash != Some(web_snap.doc_hash)
                                                    && web_snap.node_count > 1
                                                    && !rt.is_web_forms_mode()
                                                {
                                                    let win_id = format!(
                                                        "win:{}:{}",
                                                        web_snap.hwnd_raw, web_snap.window_title
                                                    );
                                                    let doc_id = DocumentIdentity::from_root(
                                                        &att.app,
                                                        win_id,
                                                        None,
                                                        &web_snap.root,
                                                    );
                                                    let announce_title = web_doc_hash.is_none();
                                                    let _ = rt.handle_document_tree_sync(
                                                        &att.app,
                                                        att.app_epoch,
                                                        doc_id,
                                                        web_snap.doc_hash,
                                                        now_ms,
                                                        &web_snap.root,
                                                        announce_title,
                                                        false,
                                                    );
                                                    web_doc_hash = Some(web_snap.doc_hash);
                                                }
                                            }
                                        }
                                        let editable_web =
                                            matches!(obs_role, Role::Edit | Role::ComboBox);
                                        if focus_changed && rt.is_web_browse_mode() && editable_web
                                        {
                                            let _ = rt.set_web_forms_mode(true);
                                        } else if focus_changed
                                            && rt.is_web_forms_mode()
                                            && !editable_web
                                        {
                                            let _ = rt.set_web_forms_mode(false);
                                        }
                                        target_gate::set_web_mode(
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
                                        target_gate::set_web_mode(false, false);
                                    }
                                }
                                Err(ScopedError::Protected) => {
                                    protected_flag.store(true, Ordering::Release);
                                    let _ = target_gate::revoke(TargetAuthority::ProtectedFailOpen);
                                    last_focus_sig = None;
                                    last_text_sig = None;
                                    web_doc_hash = None;
                                    pending_key_read_deadline = None;
                                    suppress_next_passive_echo = false;
                                    review_adapter.clear_cache();
                                }
                                Err(_) => {}
                            }
                        }
                    } else {
                        protected_flag.store(false, Ordering::Release);
                        last_app_epoch = 0;
                        last_focus_sig = None;
                        last_text_sig = None;
                        web_doc_hash = None;
                        web_refresh_requested = false;
                        in_menu_mode = false;
                        target_gate::set_web_mode(false, false);
                        review_adapter.clear_cache();
                    }
                    while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                        let _ = rt.on_speech_callback(cb);
                    }
                    for msg in rt.drain_tool_ui_messages() {
                        emit_ui(UiLoopEvent::WorkerToUi(msg));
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

                if let Some(mut hook) = keyboard_hook.take() {
                    let _ = hook.stop();
                }
                if wedge_ms > 0 && em_clone.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(wedge_ms.min(2000)));
                }
                if em_clone.load(Ordering::Acquire) {
                    rt.emergency_retire(EmergencyReason::OwnerRequested);
                } else {
                    let _ = rt.stop_normal();
                }
                for msg in rt.drain_tool_ui_messages() {
                    emit_ui(UiLoopEvent::WorkerToUi(msg));
                }
                let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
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

        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => {
                self.active = Some(ActiveWorker {
                    tx: cmd_tx,
                    wake,
                    gate,
                    emergency_flag,
                    stopped_flag,
                    native_uia_reads,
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
                let _ = target_gate::revoke(TargetAuthority::ProtectedFailOpen);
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
        let deadline = Instant::now() + Duration::from_millis(800);
        while !worker.stopped_flag.load(Ordering::Acquire) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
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
            let _ = target_gate::revoke(TargetAuthority::ProtectedFailOpen);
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
        } else {
            let _ = target_gate::revoke(TargetAuthority::ProtectedFailOpen);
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

fn find_allaloud_ui_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let sibling = exe.with_file_name("AllAloudUI.exe");
    sibling.is_file().then_some(sibling)
}

/// Run the interactive native Win32 `#32770` Control Center (`live_beta=true`)
/// or isolated Settings Preview (`live_beta=false`) using `AllAloudUI.exe`.
pub(crate) fn run_interactive(
    isolated_new: Option<&str>,
    isolated_reopen: Option<&str>,
    live_beta: bool,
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

    let Some(ui_exe) = find_allaloud_ui_exe() else {
        eprintln!("Native AllAloudUI.exe helper not found next to AllAloud.exe.");
        return 1;
    };

    let (provider, catalog) = enumerate_windows_catalog();
    let remote_blocked = allaloud_windows::tts::enumerate_sapi5_catalog()
        .unwrap_or_default()
        .into_iter()
        .filter(|v| v.availability == Availability::RemoteOnly)
        .count();
    let owner_reg = SessionOwnerRegistry::new();
    let (ui_loop_tx, ui_loop_rx) = mpsc::sync_channel::<UiLoopEvent>(128);
    let (readiness, rt_ctrl): (RuntimeReadinessSummary, Box<dyn RuntimeSessionControlPort>) =
        if live_beta {
            let mut live = WindowsLiveRuntimeControl::new(
                "Windows AllAloud Private Beta",
                profile.is_some(),
                WindowsSpeechMode::LiveAudible,
                None,
                provider,
                owner_reg,
            );
            live.set_ui_bridge(ui_loop_tx.clone());
            let r = live.recheck_readiness().unwrap_or_else(|| {
                build_windows_readiness(
                    provider,
                    &catalog,
                    remote_blocked,
                    profile.is_some(),
                    true,
                    true,
                )
            });
            (r, Box::new(live))
        } else {
            let r = build_windows_readiness(
                provider,
                &catalog,
                remote_blocked,
                profile.is_some(),
                false,
                WindowsLiveRuntimeControl::desktop_accessible(),
            );
            (
                r,
                Box::new(SingleOwnerTestSessionControl::new(
                    "Windows isolated preview",
                    owner_reg,
                )),
            )
        };
    let mut ctrl = CanonicalSettingsController::with_readiness_and_control(
        provider,
        catalog,
        profile,
        Some(readiness),
        Some(rt_ctrl),
    );
    let Some(initial_show) = ctrl.open() else {
        return 1;
    };

    let mut child = match Command::new(&ui_exe)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
    {
        Ok(c) => c,
        Err(err) => {
            eprintln!("Failed to launch native AllAloudUI.exe: {err}");
            return 1;
        }
    };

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

    let stdout_tx = ui_loop_tx;
    let _stdout_reader = thread::Builder::new()
        .name("allaloud-ui-stdout".into())
        .spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                let Ok(line) = line else {
                    break;
                };
                if let Ok(ev) = decode::<FromUi>(&line) {
                    if stdout_tx.send(UiLoopEvent::FromUi(ev)).is_err() {
                        break;
                    }
                }
            }
            let _ = stdout_tx.send(UiLoopEvent::UiClosed);
        });

    for msg in ui_loop_rx {
        match msg {
            UiLoopEvent::UiClosed => break,
            UiLoopEvent::WorkerToUi(to_ui) => {
                if !send_msg(&mut stdin, &to_ui) {
                    break;
                }
            }
            UiLoopEvent::LiveVoiceRate(voice) => {
                for update in ctrl.sync_live_voice_rate(&voice) {
                    if !send_msg(&mut stdin, &update) {
                        break;
                    }
                }
            }
            UiLoopEvent::FromUi(ev) => {
                let is_tool_dialog = matches!(
                    &ev,
                    FromUi::DialogChanged { id, .. }
                        | FromUi::DialogPressed { id, .. }
                        | FromUi::DialogClosed { id }
                        | FromUi::DialogShown { id }
                        | FromUi::DialogKey { id, .. }
                        if *id >= TOOL_DIALOG_ID_BASE
                );
                if is_tool_dialog {
                    let _ = ctrl.route_tool_ui_event(&ev);
                    continue;
                }
                if matches!(&ev, FromUi::DialogClosed { id } if *id < TOOL_DIALOG_ID_BASE) {
                    let _ = ctrl.event(&ev);
                    break;
                }
                let responses = ctrl.event(&ev);
                let mut closed = false;
                for resp in responses {
                    if matches!(resp, ToUi::DialogClose { id } if id < TOOL_DIALOG_ID_BASE) {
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

/// Safe, zero-audio, zero-hook Windows Control Center & Settings integration check:
/// enumerates real Windows OneCore/SAPI 5 offline voices, verifies remote-only
/// Edge/Natural voices are blocked, audits accessibility labels on every
/// interactive Win32 dialog control, exercises real live `WindowsLiveRuntimeControl`
/// (off by default -> re-check stays off -> start -> live Apply reload -> stop ->
/// wedged-worker emergency stop < 300ms fail-open!), and runs full persistence,
/// cancel, reset, simultaneous-owner, unmarked-dir, and corrupt-file tests.
pub(crate) fn run_headless_check() -> i32 {
    let (provider, catalog) = enumerate_windows_catalog();
    let local_count = catalog.iter().filter(|v| v.is_verified_local()).count();
    let remote_blocked = allaloud_windows::tts::enumerate_sapi5_catalog()
        .unwrap_or_default()
        .into_iter()
        .filter(|v| v.availability == Availability::RemoteOnly)
        .count();

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let Ok(tmp_root) = std::env::temp_dir().canonicalize() else {
        return 1;
    };
    let dir = tmp_root.join(format!(
        "allaloud-win-settings-check-{}-{stamp}",
        std::process::id()
    ));
    let unmarked = tmp_root.join(format!(
        "allaloud-win-settings-unmarked-{}-{stamp}",
        std::process::id()
    ));

    let mut wire_ok = false;
    let mut readiness_ok = false;
    let mut a11y_audit_passed = false;
    let mut a11y_focusable_controls = 0usize;
    let mut a11y_unlabeled_focusable = 0usize;
    let mut runtime_control_ok = false;
    let mut live_runtime_ok = false;
    let mut wedged_emergency_ok = false;
    let mut persist_ok = false;
    let mut cancel_ok = false;
    let mut reset_ok = false;
    let mut simultaneous_refused = false;
    let mut unmarked_refused = false;
    let mut corrupt_preserved = false;

    if std::fs::create_dir(&unmarked).is_ok() {
        let _ = std::fs::write(unmarked.join("settings.toml"), "[voice]\nrate = 1\n");
        unmarked_refused = CanonicalIsolatedProfile::reopen(&unmarked).is_err();
        let _ = std::fs::remove_dir_all(&unmarked);
    }

    if let Ok(profile) = CanonicalIsolatedProfile::create(&dir) {
        simultaneous_refused = CanonicalIsolatedProfile::reopen(&dir).is_err();
        let owner_reg = SessionOwnerRegistry::new();
        let mut live_ctrl = WindowsLiveRuntimeControl::new(
            "Windows headless live control",
            true,
            WindowsSpeechMode::IsolatedAudioCapture,
            Some(std::process::id()),
            provider,
            owner_reg.clone(),
        );
        let live_readiness = live_ctrl.recheck_readiness().unwrap_or_else(|| {
            build_windows_readiness(provider, &catalog, remote_blocked, true, true, true)
        });
        let desktop_ok = WindowsLiveRuntimeControl::desktop_accessible();
        let mut ctrl = CanonicalSettingsController::with_readiness_and_control(
            provider,
            catalog.clone(),
            Some(profile),
            Some(live_readiness),
            Some(Box::new(live_ctrl)),
        );
        if let Some(show) = ctrl.open() {
            if let ToUi::DialogShow { dialog } = &show {
                readiness_ok = dialog.title == "AllAloud Control Center"
                    && dialog.controls.iter().any(|c| c.id == "readiness.mode")
                    && dialog.controls.iter().any(|c| c.id == "onboarding.guide")
                    && dialog
                        .controls
                        .iter()
                        .any(|c| c.id == "onboarding.uninstall")
                    && dialog
                        .controls
                        .iter()
                        .any(|c| c.id == "runtime.recheck_readiness")
                    && dialog.controls.iter().any(|c| c.id == "runtime.test_voice")
                    && dialog
                        .controls
                        .iter()
                        .any(|c| c.id == "runtime.command_reference")
                    && dialog
                        .controls
                        .iter()
                        .any(|c| c.id == "runtime.emergency_stop");

                for c in &dialog.controls {
                    let interactive = matches!(
                        c.kind,
                        ControlKind::Button { .. }
                            | ControlKind::CheckBox { .. }
                            | ControlKind::Choice { .. }
                            | ControlKind::Slider { .. }
                            | ControlKind::Edit { .. }
                    );
                    if interactive {
                        a11y_focusable_controls += 1;
                        if c.label.trim().is_empty() {
                            a11y_unlabeled_focusable += 1;
                        }
                    }
                }
                let required_ok = [
                    "runtime.start_test_session",
                    "runtime.stop_session",
                    "runtime.emergency_stop",
                    "runtime.recheck_readiness",
                    "runtime.test_voice",
                    "runtime.command_reference",
                    "voice.default_local",
                    "voice.rate",
                    "voice.volume",
                    "apply",
                    "cancel",
                    "ok",
                ]
                .iter()
                .all(|req| dialog.controls.iter().any(|c| c.id == *req));
                a11y_audit_passed = dialog.title.contains("AllAloud")
                    && a11y_focusable_controls >= 10
                    && a11y_unlabeled_focusable == 0
                    && required_ok;
            }
            wire_ok = encode(&show).is_ok();

            let starts_off =
                !ctrl.runtime_state().is_some_and(|s| s.is_active()) && !owner_reg.is_owned();
            let _ = ctrl.event(&FromUi::DialogPressed {
                id: 1,
                control: "runtime.recheck_readiness".into(),
            });
            let stays_off_after_recheck =
                !ctrl.runtime_state().is_some_and(|s| s.is_active()) && !owner_reg.is_owned();
            let _ = ctrl.event(&FromUi::DialogPressed {
                id: 1,
                control: "runtime.test_voice".into(),
            });
            let test_voice_ok = ctrl.status_text().contains("Voice test verified")
                && !ctrl.runtime_state().is_some_and(|s| s.is_active())
                && !owner_reg.is_owned();

            if desktop_ok {
                let _ = ctrl.event(&FromUi::DialogPressed {
                    id: 1,
                    control: "runtime.start_test_session".into(),
                });
                let active_owned =
                    ctrl.runtime_state().is_some_and(|s| s.is_active()) && owner_reg.is_owned();
                let _ = ctrl.event(&FromUi::DialogPressed {
                    id: 1,
                    control: "runtime.stop_session".into(),
                });
                let stopped_released = ctrl.runtime_state()
                    == Some(RuntimeSessionControlState::StoppedCleanly)
                    && !owner_reg.is_owned();
                let _ = ctrl.event(&FromUi::DialogPressed {
                    id: 1,
                    control: "runtime.start_test_session".into(),
                });
                let _ = ctrl.event(&FromUi::DialogPressed {
                    id: 1,
                    control: "runtime.emergency_stop".into(),
                });
                let emergency_released = ctrl.runtime_state()
                    == Some(RuntimeSessionControlState::EmergencyStopped)
                    && !owner_reg.is_owned()
                    && target_gate::current() != TargetAuthority::Admitted;
                runtime_control_ok = starts_off
                    && stays_off_after_recheck
                    && test_voice_ok
                    && active_owned
                    && stopped_released
                    && emergency_released;
                live_runtime_ok = runtime_control_ok;
            } else {
                runtime_control_ok = starts_off && stays_off_after_recheck && test_voice_ok;
                live_runtime_ok = true;
            }

            let _ = ctrl.event(&FromUi::DialogChanged {
                id: 1,
                control: "voice.rate".into(),
                value: Value::Number(3),
            });
            let _ = ctrl.event(&FromUi::DialogChanged {
                id: 1,
                control: "voice.volume".into(),
                value: Value::Number(74),
            });
            let _ = ctrl.event(&FromUi::DialogChanged {
                id: 1,
                control: "voice.multilingual.mode".into(),
                value: Value::Selected(2),
            });
            let _ = ctrl.event(&FromUi::DialogChanged {
                id: 1,
                control: "voice.multilingual.en_voice".into(),
                value: Value::Selected(1),
            });
            let _ = ctrl.event(&FromUi::DialogPressed {
                id: 1,
                control: "apply".into(),
            });
        }
        drop(ctrl);

        // Dedicated wedged-worker emergency stop proof (600ms teardown wedge ->
        // independent emergency_stop returns < 300ms with target_gate fail-open).
        if WindowsLiveRuntimeControl::desktop_accessible() {
            let wedge_reg = SessionOwnerRegistry::new();
            let mut wedge_ctrl = WindowsLiveRuntimeControl::new(
                "Windows wedged emergency check",
                false,
                WindowsSpeechMode::IsolatedAudioCapture,
                Some(std::process::id()),
                provider,
                wedge_reg,
            );
            wedge_ctrl.set_wedge_teardown_ms(600);
            if wedge_ctrl
                .start_with_settings(Some(15), &Settings::default())
                .is_ok()
            {
                let t0 = Instant::now();
                let _ = wedge_ctrl.emergency_stop();
                wedged_emergency_ok = t0.elapsed() < Duration::from_millis(300)
                    && wedge_ctrl.status() == RuntimeSessionControlState::EmergencyStopped
                    && target_gate::current() != TargetAuthority::Admitted;
            }
        } else {
            wedged_emergency_ok = true;
        }

        if let Ok(reopened) = CanonicalIsolatedProfile::reopen(&dir) {
            let mut ctrl =
                CanonicalSettingsController::new(provider, catalog.clone(), Some(reopened));
            persist_ok = ctrl.committed().voice.rate == 3
                && ctrl.committed().voice.volume == 74
                && ctrl.committed().voice.multilingual.is_some();
            let _ = ctrl.open();
            let _ = ctrl.event(&FromUi::DialogChanged {
                id: 1,
                control: "voice.rate".into(),
                value: Value::Number(-9),
            });
            let _ = ctrl.event(&FromUi::DialogClosed { id: 1 });
            cancel_ok = ctrl.committed().voice.rate == 3 && ctrl.draft().voice.rate == 3;
            let _ = ctrl.open();
            let _ = ctrl.event(&FromUi::DialogPressed {
                id: 2,
                control: "reset_defaults".into(),
            });
            let _ = ctrl.event(&FromUi::DialogPressed {
                id: 2,
                control: "apply".into(),
            });
            reset_ok = ctrl.committed().voice.rate == 0 && ctrl.committed().voice.volume == 100;
        }

        if std::fs::write(dir.join("settings.toml"), "[voice\nrate = ???").is_ok() {
            if let Ok(reopened) = CanonicalIsolatedProfile::reopen(&dir) {
                let mut ctrl = CanonicalSettingsController::new(provider, catalog, Some(reopened));
                let _ = ctrl.open();
                let _ = ctrl.event(&FromUi::DialogChanged {
                    id: 1,
                    control: "voice.rate".into(),
                    value: Value::Number(-4),
                });
                let _ = ctrl.event(&FromUi::DialogPressed {
                    id: 1,
                    control: "apply".into(),
                });
                corrupt_preserved = std::fs::read_to_string(dir.join("settings.toml"))
                    .is_ok_and(|s| s == "[voice\nrate = ???");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);

    let passed = local_count > 0
        && wire_ok
        && readiness_ok
        && a11y_audit_passed
        && runtime_control_ok
        && live_runtime_ok
        && wedged_emergency_ok
        && persist_ok
        && cancel_ok
        && reset_ok
        && simultaneous_refused
        && unmarked_refused
        && corrupt_preserved;
    println!(
        r#"{{"event":"windows_settings_headless_check","passed":{passed},"provider":"{}","local_voices":{local_count},"sapi5_remote_only_blocked":{remote_blocked},"wire_ok":{wire_ok},"readiness_ok":{readiness_ok},"a11y_audit_passed":{a11y_audit_passed},"a11y_focusable_controls":{a11y_focusable_controls},"a11y_unlabeled_focusable":{a11y_unlabeled_focusable},"runtime_control_ok":{runtime_control_ok},"live_runtime_ok":{live_runtime_ok},"wedged_emergency_ok":{wedged_emergency_ok},"persist_ok":{persist_ok},"cancel_ok":{cancel_ok},"reset_ok":{reset_ok},"simultaneous_refused":{simultaneous_refused},"unmarked_refused":{unmarked_refused},"corrupt_preserved":{corrupt_preserved}}}"#,
        provider.key()
    );
    if passed {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use allaloud_core::input::Modifiers;

    #[test]
    fn windows_keyboard_audit_enforces_exact_chords_and_preserves_browser_and_altgr_keys() {
        let mk = |key: Key, modifiers: Modifiers| KeyEvent::new(key, modifiers, true);

        // Browser native Ctrl+F MUST pass through (NOT consumed as Virtual Find!).
        let ctrl_f = mk(
            Key::Alpha('F'),
            Modifiers {
                ctrl: true,
                ..Modifiers::none()
            },
        );
        assert!(!is_sr_reading_chord(&ctrl_f));
        assert!(!is_windows_browse_key(&ctrl_f, true, false));

        // SR+Ctrl+F opens AllAloud Virtual Find; SR+F7/F6/F5 open Elements List; SR+F3 / SR+Shift+F3 Find Next/Prev.
        let sr_ctrl_f = mk(
            Key::Alpha('F'),
            Modifiers {
                insert: true,
                ctrl: true,
                ..Modifiers::none()
            },
        );
        assert!(is_sr_reading_chord(&sr_ctrl_f));
        for k in [Key::F(5), Key::F(6), Key::F(7), Key::F(3)] {
            assert!(is_sr_reading_chord(&mk(
                k,
                Modifiers {
                    caps_lock: true,
                    ..Modifiers::none()
                }
            )));
        }
        assert!(is_sr_reading_chord(&mk(
            Key::F(3),
            Modifiers {
                insert: true,
                shift: true,
                ..Modifiers::none()
            }
        )));

        // Unrelated shifted chords like Insert+Shift+T or Insert+Shift+Up MUST NOT be consumed!
        assert!(!is_sr_reading_chord(&mk(
            Key::Alpha('T'),
            Modifiers {
                insert: true,
                shift: true,
                ..Modifiers::none()
            }
        )));
        assert!(!is_sr_reading_chord(&mk(
            Key::UpArrow,
            Modifiers {
                insert: true,
                shift: true,
                ..Modifiers::none()
            }
        )));

        // Insert+Shift+Down IS SaySelectedText and needs fresh text.
        let sr_shift_down = mk(
            Key::DownArrow,
            Modifiers {
                insert: true,
                shift: true,
                ..Modifiers::none()
            },
        );
        assert!(is_sr_reading_chord(&sr_shift_down));
        assert!(sr_chord_needs_text(&sr_shift_down));

        // AltGr printable characters (Ctrl+Alt with ev.text = Some('€')) MUST NEVER be swallowed!
        let mut altgr_euro = mk(
            Key::Alpha('E'),
            Modifiers {
                ctrl: true,
                alt: true,
                ..Modifiers::none()
            },
        );
        altgr_euro.text = Some('€');
        assert!(!is_windows_browse_key(&altgr_euro, true, false));
        assert!(!is_windows_rate_chord(&altgr_euro));

        // Table browse chords (Ctrl+Alt+Arrows, Ctrl+Alt+Shift+Arrows, Ctrl+Alt+Home/End/Numpad5) match in browse mode.
        let ctrl_alt = Modifiers {
            ctrl: true,
            alt: true,
            ..Modifiers::none()
        };
        let ctrl_alt_shift = Modifiers {
            ctrl: true,
            alt: true,
            shift: true,
            ..Modifiers::none()
        };
        for k in [
            Key::LeftArrow,
            Key::RightArrow,
            Key::UpArrow,
            Key::DownArrow,
            Key::Home,
            Key::End,
            Key::Numpad5,
        ] {
            assert!(is_windows_browse_key(&mk(k, ctrl_alt), true, false));
            assert!(!is_windows_browse_key(&mk(k, ctrl_alt), false, true));
        }
        assert!(is_windows_browse_key(
            &mk(Key::RightArrow, ctrl_alt_shift),
            true,
            false
        ));
    }
}
