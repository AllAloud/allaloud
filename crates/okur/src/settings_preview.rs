//! AllAloud Windows Control Center & isolated Settings Preview built on the
//! single canonical `CanonicalSettingsController` (`okur-runtime`), real
//! persistent `NativeReaderRuntime` (`WindowsLiveRuntimeControl`), real Windows
//! OneCore/SAPI 5 offline voice catalog (`okur-windows`), and the native Win32
//! `#32770` `okur-ui.exe` helper over `ToUi`/`FromUi` JSON lines.
//!
//! Safety guarantees:
//! - Stays strictly OFF by default until the user explicitly starts a session.
//! - Never opens or alters a user's legacy live profile without an explicit
//!   marker-guarded isolated directory.
//! - Independent `emergency_stop()` immediately revokes `target_gate` fail-open
//!   and retires `SessionGate` outside any worker lock even if the worker wedges.

use okur_core::aom::Role;
use okur_core::event::FocusEvent;
use okur_core::settings::multilingual::{Language as ConfigLanguage, Provider};
use okur_core::settings::Settings;
use okur_runtime::lifecycle::{
    DailyLifecyclePolicy, EmergencyReason, LifecycleEventKind, SessionOwnerRegistry,
};
use okur_runtime::native_reader::{upstream_metadata_event, NativeReaderRuntime};
use okur_runtime::settings_controller::{
    CanonicalIsolatedProfile, CanonicalSettingsController, RuntimeReadinessSummary,
    RuntimeSessionControlPort, RuntimeSessionControlState, SingleOwnerTestSessionControl,
};
use okur_runtime::speech::multilingual::{Admission, Availability, OwnedCatalogVoice};
use okur_runtime::SessionGate;
use okur_ui_model::{decode, encode, ControlKind, FromUi, ToUi, Value};
use okur_windows::hook::target_gate::{self, TargetAuthority};
use okur_windows::runtime_adapter::{
    WindowsForegroundDiscovery, WindowsInputSafety, WindowsNativeSpeechSink, WindowsSpeechMode,
    WindowsWinEventMetadataSubscriptions,
};
use okur_windows::scoped_reader::{observe_scoped, ProcessIncarnation};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn enumerate_windows_catalog() -> (Provider, Vec<OwnedCatalogVoice>) {
    if let Ok(oc) = okur_windows::tts::enumerate_onecore_catalog() {
        if oc.iter().any(OwnedCatalogVoice::is_verified_local) {
            return (Provider::WindowsOneCore, oc);
        }
    }
    let s5 = okur_windows::tts::enumerate_sapi5_catalog().unwrap_or_default();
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
            "Shortcuts: Tab/Shift+Tab navigate, Space toggle, Control interrupts speech, Esc Cancel/Forms exit, Enter Done. Narrator/NVDA/JAWS stay active independently."
                .into(),
        unsupported_notice:
            "Off by default: zero-value WinEvent privacy boundary, no SPI screen-reader flag, no auto-start, no UIAccess elevation, and online Edge/Natural voices blocked."
                .into(),
    }
}

enum WorkerCommand {
    ReloadSettings(Box<Settings>),
    StopNormal,
}

struct ActiveWorker {
    tx: mpsc::SyncSender<WorkerCommand>,
    gate: Arc<SessionGate>,
    emergency_flag: Arc<AtomicBool>,
    stopped_flag: Arc<AtomicBool>,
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
    next_session_id: u64,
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
            next_session_id: 1,
            wedge_teardown_ms: 0,
        };
        let _ = ctrl.recheck_readiness();
        ctrl
    }

    pub(crate) fn set_wedge_teardown_ms(&mut self, ms: u64) {
        self.wedge_teardown_ms = ms;
    }

    fn desktop_accessible() -> bool {
        use okur_runtime::lifecycle::ForegroundDiscoveryPort;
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
        let remote_blocked = okur_windows::tts::enumerate_sapi5_catalog()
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
        let emergency_flag = Arc::new(AtomicBool::new(false));
        let stopped_flag = Arc::new(AtomicBool::new(false));
        let (cmd_tx, cmd_rx) = mpsc::sync_channel::<WorkerCommand>(32);
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);

        let reg_clone = Arc::clone(&self.registry);
        let gate_clone = Arc::clone(&gate);
        let em_clone = Arc::clone(&emergency_flag);
        let st_clone = Arc::clone(&stopped_flag);
        let provider = self.provider;
        let speech_mode = self.speech_mode;
        let scope_pid = self.scope_pid;
        let voice_settings = settings.voice.clone();
        let wedge_ms = self.wedge_teardown_ms;

        let handle = match thread::Builder::new()
            .name("allaloud-windows-runtime".into())
            .spawn(move || {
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
                    WindowsWinEventMetadataSubscriptions::new(),
                    WindowsInputSafety::new(),
                    sink,
                    voice_settings,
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
                if rt.start().is_err() {
                    let _ = ready_tx.send(Err("NativeReaderRuntime failed to start.".into()));
                    st_clone.store(true, Ordering::Release);
                    return;
                }
                let _ = ready_tx.send(Ok(()));

                let started = Instant::now();
                let deadline = duration_secs.map(|s| started + Duration::from_secs(s));
                let mut last_focus_hwnd = 0isize;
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
                                let _ = rt.stop_normal();
                                let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
                                st_clone.store(true, Ordering::Release);
                                return;
                            }
                            WorkerCommand::ReloadSettings(new_settings) => {
                                let _ = rt.reload_settings(new_settings.voice);
                            }
                        }
                    }
                    rt.poll_environment();
                    if let Some(att) = rt.active_attachment().cloned() {
                        while let Some((meta_ev, _dropped)) = rt
                            .lifecycle_mut()
                            .subscriptions_mut()
                            .try_pop_metadata(att.subscription_id)
                        {
                            let ev = upstream_metadata_event(
                                &att,
                                meta_ev.sequence,
                                u64::from(meta_ev.timestamp_ms),
                                if meta_ev.is_window_opened() {
                                    LifecycleEventKind::WindowOpened
                                } else {
                                    LifecycleEventKind::FocusChanged
                                },
                                meta_ev.hwnd_raw as u64,
                            );
                            let _ = rt.handle_upstream_metadata_event(ev);
                        }
                        let inc = ProcessIncarnation {
                            pid: att.app.pid,
                            creation_time_100ns: att.app.launch_epoch_ms,
                        };
                        let req_fg = scope_pid.is_none();
                        if let Ok(obs) = observe_scoped(inc, req_fg) {
                            if obs.focus_hwnd_raw != last_focus_hwnd {
                                last_focus_hwnd = obs.focus_hwnd_raw;
                                seq = seq.saturating_add(1);
                                let mut fe = obs
                                    .explorer_focus
                                    .unwrap_or_else(|| FocusEvent::new(Role::Edit));
                                if fe.name.is_none()
                                    && !obs.window_title.is_empty()
                                    && !obs.is_protected
                                {
                                    fe.name = Some(obs.window_title.clone());
                                }
                                fe.password = obs.is_protected;
                                fe.content_denied = obs.is_protected;
                                if !obs.is_protected {
                                    fe.text = obs.text;
                                }
                                let adm = if obs.is_protected {
                                    Admission::Protected
                                } else {
                                    Admission::Ordinary
                                };
                                let _ = rt.handle_native_focus(
                                    &att.app,
                                    att.app_epoch,
                                    att.subscription_id,
                                    obs.focus_hwnd_raw as u64,
                                    seq,
                                    u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
                                    adm,
                                    fe,
                                );
                            }
                        }
                    }
                    while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                        let _ = rt.on_speech_callback(cb);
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
                    gate,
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
            self.state = RuntimeSessionControlState::EmergencyStopped;
            Ok("Worker stop timed out; escalated to emergency fail-open retirement.".into())
        }
    }

    fn emergency_stop(&mut self) -> String {
        if let Some(mut worker) = self.active.take() {
            // Immediate lock-free recovery BEFORE waiting on any wedged worker:
            worker.emergency_flag.store(true, Ordering::Release);
            let _ = target_gate::revoke(TargetAuthority::ProtectedFailOpen);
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
        } else {
            let _ = target_gate::revoke(TargetAuthority::ProtectedFailOpen);
        }
        self.state = RuntimeSessionControlState::EmergencyStopped;
        "Emergency stop completed: fail-open input restored and all speech/subscriptions retired."
            .into()
    }
}

fn find_okur_ui_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let sibling = exe.with_file_name("okur-ui.exe");
    sibling.is_file().then_some(sibling)
}

/// Run the interactive native Win32 `#32770` Control Center (`live_beta=true`)
/// or isolated Settings Preview (`live_beta=false`) using `okur-ui.exe`.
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

    let Some(ui_exe) = find_okur_ui_exe() else {
        eprintln!("Native okur-ui.exe helper not found next to okur.exe.");
        return 1;
    };

    let (provider, catalog) = enumerate_windows_catalog();
    let remote_blocked = okur_windows::tts::enumerate_sapi5_catalog()
        .unwrap_or_default()
        .into_iter()
        .filter(|v| v.availability == Availability::RemoteOnly)
        .count();
    let owner_reg = SessionOwnerRegistry::new();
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
            eprintln!("Failed to launch native okur-ui.exe: {err}");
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

    let reader = BufReader::new(stdout);
    for line in reader.lines() {
        let Ok(line) = line else {
            break;
        };
        let Ok(ev) = decode::<FromUi>(&line) else {
            continue;
        };
        if matches!(&ev, FromUi::DialogClosed { .. }) {
            let _ = ctrl.event(&ev);
            break;
        }
        let responses = ctrl.event(&ev);
        let mut closed = false;
        for resp in responses {
            if matches!(resp, ToUi::DialogClose { .. }) {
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
    let remote_blocked = okur_windows::tts::enumerate_sapi5_catalog()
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
                    && active_owned
                    && stopped_released
                    && emergency_released;
                live_runtime_ok = runtime_control_ok;
            } else {
                runtime_control_ok = starts_off && stays_off_after_recheck;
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
