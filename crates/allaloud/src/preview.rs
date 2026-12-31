//! Windows supervised preflight only. This does not construct the ordinary
//! System, shared live host, hook, speech, settings folder or start options.
//! No user profile, native accessibility content or SPI screen-reader flag is
//! read or written by the preflight. An actual reader launch remains gated
//! on source admission of the isolated typed runtime and supervisor package.
use crate::preview_policy::{self, Facts};
use allaloud_core::settings::{Settings, Synthesizer, TypingEcho};
use allaloud_core::settings_layers::SettingsLayers;
use allaloud_windows::{desktop, elevation, instance};
use std::io::{self, IsTerminal, Write};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

const FRAME_WAIT: Duration = Duration::from_secs(5);

/// Construct the benign profile from compiled defaults, never a file, an
/// arbitrary settings path, current user settings, or application overrides.
fn isolated_profile() -> SettingsLayers {
    let mut settings = Settings {
        typing_echo: TypingEcho::None,
        read_page_on_load: false,
        visual_tracking: false,
        confirm_exit: false,
        ..Settings::default()
    };
    settings.voice.synthesizer = Synthesizer::NoSpeech;
    settings.voice.voice = None;
    SettingsLayers::with_global(&settings)
}

fn admit_native(require_active_input: bool) -> Result<(), &'static str> {
    let token = elevation::current();
    let station = desktop::window_station();
    let thread_desktop = desktop::thread_desktop();
    // A stop helper on Default can still signal after the input desktop changes.
    let input_desktop = require_active_input.then(desktop::input_desktop).flatten();
    Facts {
        session: desktop::session_id(),
        token_session: token.session_id,
        sid: token.sid.as_deref(),
        integrity: token.integrity,
        elevated: token.elevated,
        ui_access: token.ui_access,
        station: station.as_deref(),
        thread_desktop: thread_desktop.as_deref(),
        input_desktop: input_desktop.as_deref(),
    }
    .admit(require_active_input)
}

fn await_supervisor(expected: Vec<u8>) -> bool {
    if io::stdin().is_terminal() {
        return false;
    }
    let (tx, rx) = mpsc::sync_channel(1);
    // A broken supervisor that never closes its pipe must not hang startup.
    // On timeout the console command returns an error and its process exits;
    // no native reader, lock, callback or settings ownership has been created.
    if std::thread::Builder::new()
        .name("allaloud-preview-frame".into())
        .spawn(move || {
            let _ = tx.send(preview_policy::verify_frame(io::stdin().lock(), &expected));
        })
        .is_err()
    {
        return false;
    }
    rx.recv_timeout(FRAME_WAIT) == Ok(true)
}

/// Share the ordinary reader's mutex but never take over. The type ensures
/// the preview-specific stop endpoint retires before the desktop lease.
type PreviewLease = preview_policy::OrderedLease<instance::EmergencyStop, instance::InstanceLock>;

fn acquire(stop_name: &str) -> Result<(PreviewLease, mpsc::Receiver<()>), &'static str> {
    let (tx, rx) = mpsc::sync_channel(1);
    let lease = preview_policy::acquire_ordered(
        || admit_native(true),
        || {
            let desktop_name = desktop::thread_desktop().ok_or("desktop")?;
            instance::InstanceLock::acquire(&instance::lock_name(&desktop_name), Duration::ZERO)
                .ok_or("desktop-owned")
        },
        || {
            instance::EmergencyStop::start(
                stop_name,
                Duration::from_secs(12),
                move || {
                    let _ = tx.try_send(());
                },
                allaloud_windows::process::emergency_terminate_self,
            )
            .map_err(|_| "stop-endpoint")
        },
    )?;
    Ok((lease, rx))
}

fn receipt(line: &str) -> io::Result<()> {
    let mut out = io::stdout().lock();
    writeln!(out, "{line}")?;
    out.flush()
}

fn refuse(reason: &str) -> i32 {
    // Only static reason codes, never profile/desktop names or identity details.
    let _ = receipt(&format!(
        r#"{{"event":"supervised-preview","status":"refused","reason":"{reason}"}}"#
    ));
    1
}

/// Explicit, bounded, no-activation preflight for an external supervisor.
/// The launcher must independently attest child ownership and readiness;
/// sending the frame alone is not proof that any particular supervisor exists.
pub(crate) fn check(awaited: bool, hold_ms: u64, lease_id: &str) -> i32 {
    if !awaited || !preview_policy::valid_hold(hold_ms) {
        return refuse("explicit-opt-in");
    }
    let (Some(frame), Some(stop_name)) = (
        preview_policy::frame_for(lease_id),
        preview_policy::stop_name(lease_id),
    ) else {
        return refuse("lease-id");
    };
    if !await_supervisor(frame) {
        return refuse("supervisor-frame");
    }
    let (lease, rx) = match acquire(&stop_name) {
        Ok(admitted) => admitted,
        // The reasons are static codes, not token or desktop details.
        Err(reason) => return refuse(reason),
    };
    let _profile = isolated_profile();
    if receipt(r#"{"event":"supervised-preview","status":"ready","profile":"memory-only","hooks":false,"speech":false,"global_flag_touched":false}"#).is_err() {
        return 1;
    }
    let reason = match rx.recv_timeout(Duration::from_millis(hold_ms)) {
        Ok(()) => "stop-request",
        Err(RecvTimeoutError::Timeout) => "hold-deadline",
        Err(RecvTimeoutError::Disconnected) => return refuse("stop-lost"),
    };
    drop(lease);
    if receipt(&format!(
        r#"{{"event":"supervised-preview","status":"retired","reason":"{reason}"}}"#
    ))
    .is_err()
    {
        return 1;
    }
    0
}

/// Never falls back to the ordinary reader or a PID-based path.
pub(crate) fn stop(lease_id: &str) -> i32 {
    let Some(stop_name) = preview_policy::stop_name(lease_id) else {
        return refuse("lease-id");
    };
    if admit_native(false).is_err() {
        return refuse("stop-admission");
    }
    if instance::signal_stop(&stop_name).is_err() {
        return refuse("no-preview-endpoint");
    }
    if receipt(r#"{"event":"supervised-preview","status":"stop-requested"}"#).is_err() {
        return 1;
    }
    0
}

/// Safe, zero-audio, zero-hook native Windows catalog & multilingual planning
/// qualification printing a content-free JSON receipt.
pub(crate) fn qualify_multilingual_catalog() -> i32 {
    let r = allaloud_windows::tts::qualify_windows_multilingual_catalog();
    let line = format!(
        r#"{{"event":"qualify_multilingual_catalog","passed":{},"onecore_total":{},"onecore_verified_local":{},"onecore_en":{},"onecore_he":{},"onecore_ru":{},"sapi5_total":{},"sapi5_verified_local":{},"sapi5_remote_only_blocked":{},"planned_mixed_runs":{},"exact_reconstruction":{},"disappeared_voice_safe_fallback":{},"remote_voice_refused":{},"onecore_rate_readback_ok":{},"onecore_volume_readback_ok":{},"sapi5_rate_readback_ok":{},"sapi5_volume_readback_ok":{},"protected_refused":{},"audible_verified":false}}"#,
        r.passed,
        r.onecore_total,
        r.onecore_verified_local,
        r.onecore_en,
        r.onecore_he,
        r.onecore_ru,
        r.sapi5_total,
        r.sapi5_verified_local,
        r.sapi5_remote_only_blocked,
        r.planned_mixed_runs,
        r.exact_reconstruction,
        r.disappeared_voice_safe_fallback,
        r.remote_voice_refused,
        r.onecore_rate_readback_ok,
        r.onecore_volume_readback_ok,
        r.sapi5_rate_readback_ok,
        r.sapi5_volume_readback_ok,
        r.protected_refused
    );
    if receipt(&line).is_err() {
        return 1;
    }
    if r.passed {
        0
    } else {
        1
    }
}

pub(crate) struct SessionArgs<'a> {
    pub awaited: bool,
    pub lease_id: &'a str,
    pub target_pid: u32,
    pub hold_ms: u64,
    pub speak: bool,
    pub voice: Option<&'a str>,
    pub voice_en: Option<&'a str>,
    pub voice_he: Option<&'a str>,
    pub voice_ru: Option<&'a str>,
    pub isolated_profile: Option<&'a str>,
    pub rate: Option<i32>,
    pub volume: Option<u16>,
    pub allow_hook: bool,
    pub require_foreground: bool,
}

#[derive(Clone, Default)]
struct SupervisedSpeechBridge {
    sapi: std::sync::Arc<std::sync::Mutex<Option<allaloud_windows::VerifiedSapi5>>>,
    logical_count: std::sync::Arc<std::sync::Mutex<u64>>,
}

impl allaloud_core::speech::SpeechOutput for SupervisedSpeechBridge {
    fn speak(&mut self, text: &str, interrupt: bool) {
        if let Ok(mut n) = self.logical_count.lock() {
            *n = n.saturating_add(1);
        }
        if let Ok(mut guard) = self.sapi.lock() {
            if let Some(sapi) = guard.as_mut() {
                let _ = sapi.enqueue(text, interrupt);
                let _ = sapi.pump();
            }
        }
    }

    fn stop(&mut self) {
        if let Ok(mut guard) = self.sapi.lock() {
            if let Some(sapi) = guard.as_mut() {
                let _ = sapi.cancel_all();
            }
        }
    }
}

/// Explicitly authorized, independently stoppable scoped native reader session.
/// Uses the exact same PreviewLease (no SPI flag mutation, no disk profile writes,
/// no incumbent takeover), scoped to `target_pid` incarnation with live-foreground
/// verified TargetAuthority, real safely scoped command admission when `--allow-hook`
/// is set, and verified local SAPI 5 speech with COM token readback.
pub(crate) fn session(args: SessionArgs<'_>) -> i32 {
    use allaloud_core::event::{AccessibilityEvent, FocusEvent, Role};
    use allaloud_core::input::{Key, KeyAction, KeyEvent, Modifiers};
    use allaloud_core::{AomNode, ScreenReaderEngine, VirtualBuffer, VirtualCursor};
    use allaloud_runtime::KeyboardHook;
    use allaloud_windows::hook::target_gate::{self, TargetAuthority};
    use allaloud_windows::scoped_reader::{process_incarnation, ScopedSessionHarness};
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    if !args.awaited || !preview_policy::valid_session_hold(args.hold_ms) || args.target_pid == 0 {
        return refuse("explicit-opt-in");
    }
    let (Some(frame), Some(stop_name)) = (
        preview_policy::session_frame_for(args.lease_id),
        preview_policy::stop_name(args.lease_id),
    ) else {
        return refuse("lease-id");
    };
    if !await_supervisor(frame) {
        return refuse("supervisor-frame");
    }
    let Some(incarnation) = process_incarnation(args.target_pid) else {
        return refuse("target-unavailable");
    };
    let (lease, stop_rx) = match acquire(&stop_name) {
        Ok(admitted) => admitted,
        Err(reason) => return refuse(reason),
    };

    let mut harness = ScopedSessionHarness::new(u64::from(std::process::id()));
    let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);

    let sapi_shared = if args.speak {
        let started = if let Some(profile_dir) = args.isolated_profile {
            let dir = std::path::Path::new(profile_dir);
            let marker_ok = std::fs::read_to_string(dir.join(".allaloud-isolated-preview"))
                .is_ok_and(|s| s == "allaloud-isolated-settings-preview-v1\n");
            if !marker_ok {
                target_gate::reset_unrestricted();
                harness.gate.retire();
                drop(lease);
                return refuse("unmarked-profile");
            }
            let loaded = allaloud_runtime::settings_file::SettingsFolder::at(dir)
                .load()
                .resolve(None, None);
            let provider = match loaded.voice.synthesizer {
                allaloud_core::settings::Synthesizer::Sapi5 => {
                    allaloud_core::settings::multilingual::Provider::WindowsSapi5
                }
                _ => allaloud_core::settings::multilingual::Provider::WindowsOneCore,
            };
            allaloud_windows::VerifiedSapi5::start_from_settings(
                Arc::clone(&harness.gate),
                &loaded.voice,
                provider,
                true,
            )
            .map(|(drv, _)| drv)
        } else {
            match (args.voice_en, args.voice_he, args.voice_ru) {
                (Some(en), Some(he), Some(ru)) => {
                    allaloud_windows::VerifiedSapi5::start_multilingual(
                        Arc::clone(&harness.gate),
                        en,
                        he,
                        ru,
                    )
                }
                (None, None, None) => {
                    allaloud_windows::VerifiedSapi5::start(Arc::clone(&harness.gate), args.voice)
                }
                _ => Err(allaloud_windows::TtsError::InitFailed(
                    "all three --voice-en, --voice-he, and --voice-ru are required together".into(),
                )),
            }
        };
        match started {
            Ok(mut sapi) => {
                if let Some(rate) = args.rate {
                    if sapi.set_rate(rate).is_err() {
                        let _ = sapi.shutdown(Duration::from_secs(1));
                        target_gate::reset_unrestricted();
                        harness.gate.retire();
                        drop(lease);
                        return refuse("speech-tuning");
                    }
                }
                if let Some(volume) = args.volume {
                    if sapi.set_volume(volume).is_err() {
                        let _ = sapi.shutdown(Duration::from_secs(1));
                        target_gate::reset_unrestricted();
                        harness.gate.retire();
                        drop(lease);
                        return refuse("speech-tuning");
                    }
                }
                Arc::new(Mutex::new(Some(sapi)))
            }
            Err(_) => {
                target_gate::reset_unrestricted();
                harness.gate.retire();
                drop(lease);
                return refuse("speech-startup");
            }
        }
    } else {
        Arc::new(Mutex::new(None))
    };

    let logical_count = Arc::new(Mutex::new(0u64));
    let bridge = SupervisedSpeechBridge {
        sapi: Arc::clone(&sapi_shared),
        logical_count: Arc::clone(&logical_count),
    };

    let root = AomNode::new(0, Role::Document);
    let mut engine = ScreenReaderEngine::new(
        VirtualCursor::new(VirtualBuffer::from_aom(&root)),
        Box::new(bridge),
    );
    engine.app_mode = allaloud_core::engine::AppMode::NativeControl;

    // Bounded generation-stamped command channel for real interactive hook input.
    let (cmd_tx, cmd_rx) = mpsc::sync_channel::<(u64, KeyEvent)>(32);
    let mut hook = if args.allow_hook {
        let mut h = allaloud_windows::hook::windows::WindowsKeyboardHook::new();
        let tx = cmd_tx.clone();
        if h.start(Box::new(move |ev: KeyEvent| {
            // Only admit explicit non-typing AllAloud chords when live target authority holds.
            // Ordinary keys ALWAYS fail open (PassThrough).
            if !ev.is_down {
                return KeyAction::PassThrough;
            }
            let is_allaloud_chord = ev.modifiers.insert
                && matches!(
                    ev.key,
                    Key::Alpha('T') | Key::UpArrow | Key::DownArrow | Key::Numpad5 | Key::Tab
                );
            let is_silence = ev.key == Key::Control && !ev.modifiers.alt && !ev.modifiers.win;
            let no_cmd_mods = !ev.modifiers.ctrl
                && !ev.modifiers.alt
                && !ev.modifiers.win
                && !ev.modifiers.insert;
            let is_browse_key = target_gate::is_browse_mode()
                && no_cmd_mods
                && matches!(
                    ev.key,
                    Key::DownArrow
                        | Key::UpArrow
                        | Key::Alpha('H' | 'U' | 'R' | 'F' | 'E' | 'B' | 'L' | 'T' | 'P')
                        | Key::Enter
                        | Key::Escape
                );
            let is_forms_escape = target_gate::is_forms_mode()
                && no_cmd_mods
                && !ev.modifiers.shift
                && ev.key == Key::Escape;
            // Non-consuming passive edit navigation observation (never printable
            // characters, never consumed — always passes through to the target app).
            let is_passive_edit = !target_gate::is_browse_mode()
                && !ev.modifiers.alt
                && !ev.modifiers.win
                && !ev.modifiers.insert
                && matches!(
                    ev.key,
                    Key::LeftArrow
                        | Key::RightArrow
                        | Key::UpArrow
                        | Key::DownArrow
                        | Key::Home
                        | Key::End
                        | Key::Backspace
                        | Key::Delete
                );
            if !is_allaloud_chord
                && !is_silence
                && !is_browse_key
                && !is_forms_escape
                && !is_passive_edit
            {
                return KeyAction::PassThrough;
            }
            // Carry the exact generation verified at the hook boundary (zero locks).
            let Some(gen) = target_gate::hook_thread_generation() else {
                return KeyAction::PassThrough;
            };
            let should_consume = is_allaloud_chord || is_browse_key || is_forms_escape;
            if tx.try_send((gen, ev)).is_ok() && should_consume {
                KeyAction::Consume
            } else {
                KeyAction::PassThrough
            }
        }))
        .is_err()
        {
            target_gate::reset_unrestricted();
            harness.gate.retire();
            if let Ok(mut g) = sapi_shared.lock() {
                if let Some(s) = g.take() {
                    let _ = s.shutdown(Duration::from_secs(2));
                }
            }
            drop(lease);
            return refuse("hook-startup");
        }
        Some(h)
    } else {
        None
    };

    if receipt(&format!(
        r#"{{"event":"supervised-session","status":"ready","target_pid":{},"hooks":{},"speech":{},"global_flag_touched":false}}"#,
        args.target_pid,
        hook.is_some(),
        args.speak
    ))
    .is_err()
    {
        if let Some(mut h) = hook.take() {
            allaloud_windows::hook::windows::emergency_disable_interception();
            let _ = h.stop();
        }
        target_gate::reset_unrestricted();
        harness.gate.retire();
        drop(lease);
        return 1;
    }

    let deadline = Instant::now() + Duration::from_millis(args.hold_ms);
    let mut initial_probes_done = false;
    let mut synthetic_probes: u64 = 0;
    let mut interactive_commands: u64 = 0;
    let mut stale_commands_dropped: u64 = 0;
    let mut web_buffer_refreshes: u64 = 0;
    let mut native_activations: u64 = 0;
    let mut web_latencies = allaloud_runtime::LatencyRing::new(128);
    let mut web_doc_hash: Option<u64> = None;
    let mut last_web_check = Instant::now() - Duration::from_secs(1);
    let mut speech_pump_errors: u64 = 0;
    let mut exit_reason = "hold-deadline";

    while Instant::now() < deadline {
        match stop_rx.try_recv() {
            Ok(()) => {
                exit_reason = "stop-request";
                break;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                exit_reason = "stop-lost";
                break;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }

        if process_incarnation(args.target_pid) != Some(incarnation) {
            exit_reason = "target-exited";
            break;
        }

        match harness.poll_once(incarnation, args.require_foreground) {
            Ok(_) => {
                let mut saw_browser_surface = false;
                while let Some(admitted) = harness.rx.try_recv_current() {
                    if let AccessibilityEvent::Focus(ref f) = admitted.event {
                        let is_browser = |c: Option<&str>| {
                            c.is_some_and(|s| {
                                s.starts_with("Chrome_")
                                    || s.eq_ignore_ascii_case("MozillaWindowClass")
                                    || s.eq_ignore_ascii_case("RootWebArea")
                            })
                        };
                        if is_browser(f.platform.element_class.as_deref())
                            || is_browser(f.platform.window_class.as_deref())
                            || is_browser(f.platform.top_window_class.as_deref())
                        {
                            saw_browser_surface = true;
                        }
                    }
                    if !saw_browser_surface {
                        engine.handle_accessibility_event(&admitted.event);
                    }
                    if !initial_probes_done && !args.allow_hook && !saw_browser_surface {
                        // Synthetic read-only probes only when no live hook is active.
                        initial_probes_done = true;
                        let m_insert = Modifiers {
                            insert: true,
                            ..Modifiers::none()
                        };
                        let probe_keys = [
                            KeyEvent::new(Key::Alpha('T'), m_insert, true),
                            KeyEvent::new(Key::Numpad5, Modifiers::none(), true),
                            KeyEvent::new(Key::Numpad5, m_insert, true),
                            KeyEvent::new(Key::UpArrow, m_insert, true),
                        ];
                        for (i, mut key) in probe_keys.into_iter().enumerate() {
                            key.time_ms = 1000 * (i as u64 + 1);
                            engine.handle_key_event(&key);
                            synthetic_probes = synthetic_probes.saturating_add(1);
                        }
                    }
                }
                if saw_browser_surface && last_web_check.elapsed() >= Duration::from_millis(250) {
                    last_web_check = Instant::now();
                    if let Ok(doc) = allaloud_windows::scoped_reader::observe_scoped_web_document(
                        incarnation,
                        args.require_foreground,
                    ) {
                        if web_doc_hash != Some(doc.doc_hash) && doc.node_count > 1 {
                            web_latencies.push(doc.walk_ms);
                            engine.cursor = VirtualCursor::new(VirtualBuffer::from_aom(&doc.root));
                            engine.app_mode = allaloud_core::engine::AppMode::VirtualBuffer;
                            engine.forms_mode = false;
                            web_doc_hash = Some(doc.doc_hash);
                            web_buffer_refreshes = web_buffer_refreshes.saturating_add(1);
                            let line_key = KeyEvent::new(
                                Key::UpArrow,
                                Modifiers {
                                    insert: true,
                                    ..Modifiers::none()
                                },
                                true,
                            );
                            engine.handle_key_event(&line_key);
                        }
                        target_gate::set_web_mode(
                            engine.app_mode == allaloud_core::engine::AppMode::VirtualBuffer
                                && !engine.forms_mode,
                            engine.forms_mode,
                        );
                    }
                } else if !saw_browser_surface && web_doc_hash.is_some() {
                    web_doc_hash = None;
                    engine.forms_mode = false;
                    engine.app_mode = allaloud_core::engine::AppMode::NativeControl;
                    engine.cursor = VirtualCursor::new(VirtualBuffer::from_aom(&AomNode::new(
                        0,
                        Role::Document,
                    )));
                    target_gate::set_web_mode(false, false);
                }
            }
            Err(_) => {
                // On any target/permission/protected loss: cancel pending speech,
                // clear prior engine text & web buffer, and discard queued commands.
                web_doc_hash = None;
                engine.forms_mode = false;
                engine.app_mode = allaloud_core::engine::AppMode::NativeControl;
                engine.cursor =
                    VirtualCursor::new(VirtualBuffer::from_aom(&AomNode::new(0, Role::Document)));
                target_gate::set_web_mode(false, false);
                if let Ok(mut guard) = sapi_shared.lock() {
                    if let Some(sapi) = guard.as_mut() {
                        if sapi.cancel_all().is_err() {
                            speech_pump_errors = speech_pump_errors.saturating_add(1);
                        }
                    }
                }
                let mut cleared = FocusEvent::new(Role::Generic);
                cleared.content_denied = true;
                engine.handle_accessibility_event(&AccessibilityEvent::Focus(cleared));
                while cmd_rx.try_recv().is_ok() {
                    stale_commands_dropped = stale_commands_dropped.saturating_add(1);
                }
            }
        }

        // Execute admitted interactive keyboard commands ONLY after revalidating
        // live focused control, incarnation, protection, and exact original generation.
        while let Ok((cmd_gen, key)) = cmd_rx.try_recv() {
            if allaloud_windows::scoped_reader::revalidate_live_command_target(
                incarnation,
                args.require_foreground,
                cmd_gen,
            ) && target_gate::verify_generation(cmd_gen)
            {
                if key.key == Key::Enter
                    && engine.app_mode == allaloud_core::engine::AppMode::VirtualBuffer
                    && !engine.forms_mode
                {
                    let rid = engine.cursor.current_node().and_then(|node| {
                        (node.role.is_interactive_control()
                            && node.attributes.get("password").map(String::as_str) != Some("true"))
                        .then(|| allaloud_windows_model::node_ids::runtime_id(node))
                        .flatten()
                    });
                    if let (Some(runtime_id), Some(expected_doc)) = (rid, web_doc_hash) {
                        let live_ok = allaloud_windows::scoped_reader::observe_scoped_web_document(
                            incarnation,
                            args.require_foreground,
                        )
                        .is_ok_and(|d| d.doc_hash == expected_doc);
                        if live_ok
                            && allaloud_windows::scoped_reader::activate_scoped_web_node(
                                incarnation,
                                args.require_foreground,
                                &runtime_id,
                            )
                        {
                            native_activations = native_activations.saturating_add(1);
                            web_doc_hash = None;
                        } else {
                            stale_commands_dropped = stale_commands_dropped.saturating_add(1);
                        }
                    } else {
                        engine.handle_key_event(&key);
                    }
                } else {
                    engine.handle_key_event(&key);
                }
                interactive_commands = interactive_commands.saturating_add(1);
                target_gate::set_web_mode(
                    engine.app_mode == allaloud_core::engine::AppMode::VirtualBuffer
                        && !engine.forms_mode,
                    engine.forms_mode,
                );
            } else {
                stale_commands_dropped = stale_commands_dropped.saturating_add(1);
            }
        }

        if let Ok(mut guard) = sapi_shared.lock() {
            if let Some(sapi) = guard.as_mut() {
                if sapi.pump().is_err() {
                    speech_pump_errors = speech_pump_errors.saturating_add(1);
                }
            }
        }

        std::thread::sleep(Duration::from_millis(20));
    }

    // Strict independent teardown: hook -> target gate -> session gate -> speech -> lease.
    let hook_retired_ok = if let Some(mut h) = hook.take() {
        allaloud_windows::hook::windows::emergency_disable_interception();
        h.stop().is_ok()
    } else {
        true
    };
    target_gate::reset_unrestricted();
    harness.gate.retire();

    let sapi_receipt = sapi_shared
        .lock()
        .ok()
        .and_then(|mut g| g.take())
        .map(|s| s.shutdown(Duration::from_secs(2)));
    let (
        speech_spoken,
        speech_idle,
        speech_errors,
        submit_p50,
        submit_p95,
        applied_rate_milli,
        applied_volume,
    ) = match sapi_receipt {
        Some(r) => (
            r.spoken_count,
            r.idle_on_exit,
            r.speech_errors.saturating_add(speech_pump_errors),
            r.submission_latency.p50_ms,
            r.submission_latency.p95_ms,
            r.applied_rate_milli,
            r.applied_volume,
        ),
        None => (0, true, speech_pump_errors, 0, 0, None, None),
    };
    let rate_json = applied_rate_milli.map_or_else(|| "null".to_string(), |v| v.to_string());
    let vol_json = applied_volume.map_or_else(|| "null".to_string(), |v| v.to_string());
    let logical_utterances = logical_count.lock().map(|n| *n).unwrap_or(0);
    let lat = harness.latency_summary();
    let web_lat = web_latencies.summary();

    drop(lease);
    let clean_retirement = hook_retired_ok && speech_idle && speech_errors == 0;
    let status = if clean_retirement {
        "retired"
    } else {
        "retirement-failed"
    };
    if receipt(&format!(
        r#"{{"event":"supervised-session","status":"{status}","reason":"{exit_reason}","reads":{},"synthetic_probes":{},"web_refreshes":{},"native_activations":{},"interactive_commands":{},"stale_commands_dropped":{},"logical_utterances":{},"protected_refusals":{},"unknown_focus_refusals":{},"wrong_target_refusals":{},"timeout_errors":{},"read_p50_ms":{},"read_p95_ms":{},"read_p99_ms":{},"web_p50_ms":{},"speech_spoken":{},"speech_errors":{},"speech_idle":{},"applied_rate_milli":{rate_json},"applied_volume":{vol_json},"hook_retired":{},"submit_p50_ms":{},"submit_p95_ms":{},"global_flag_touched":false,"audible_verified":false}}"#,
        harness.reads,
        synthetic_probes,
        web_buffer_refreshes,
        native_activations,
        interactive_commands,
        stale_commands_dropped,
        logical_utterances,
        harness.protected_refusals,
        harness.unknown_focus_refusals,
        harness.wrong_target_refusals,
        harness.timeout_errors,
        lat.p50_ms,
        lat.p95_ms,
        lat.p99_ms,
        web_lat.p50_ms,
        speech_spoken,
        speech_errors,
        speech_idle,
        hook_retired_ok,
        submit_p50,
        submit_p95
    ))
    .is_err()
    {
        return 1;
    }
    if clean_retirement {
        0
    } else {
        1
    }
}

/// Scoped UIA web-document navigation verification (e.g. Microsoft Edge):
/// acquires a verified, password-redacted UIA document tree, loads the portable
/// `VirtualBuffer`, exercises document-order reading, headings (`H`), links (`U`),
/// form controls (`F`), and explicit browse <-> forms mode transitions, with
/// optional local verified SAPI 5 speech and zero global hooks or SPI mutation.
pub(crate) fn web_session(args: SessionArgs<'_>) -> i32 {
    use allaloud_core::input::{Key, KeyEvent, Modifiers};
    use allaloud_core::{ScreenReaderEngine, VirtualBuffer, VirtualCursor};
    use allaloud_windows::scoped_reader::{observe_scoped_web_document, process_incarnation};
    use std::sync::{Arc, Mutex};

    if !args.awaited || args.target_pid == 0 {
        return refuse("explicit-opt-in");
    }
    let (Some(frame), Some(stop_name)) = (
        preview_policy::session_frame_for(args.lease_id),
        preview_policy::stop_name(args.lease_id),
    ) else {
        return refuse("lease-id");
    };
    if !await_supervisor(frame) {
        return refuse("supervisor-frame");
    }
    let Some(incarnation) = process_incarnation(args.target_pid) else {
        return refuse("target-unavailable");
    };
    let (lease, _stop_rx) = match acquire(&stop_name) {
        Ok(admitted) => admitted,
        Err(reason) => return refuse(reason),
    };

    let gate = allaloud_runtime::SessionGate::new(u64::from(std::process::id()));
    let sapi_shared = if args.speak {
        match allaloud_windows::VerifiedSapi5::start(Arc::clone(&gate), args.voice) {
            Ok(mut sapi) => {
                if let Some(rate) = args.rate {
                    if sapi.set_rate(rate).is_err() {
                        let _ = sapi.shutdown(Duration::from_secs(1));
                        gate.retire();
                        drop(lease);
                        return refuse("speech-tuning");
                    }
                }
                if let Some(volume) = args.volume {
                    if sapi.set_volume(volume).is_err() {
                        let _ = sapi.shutdown(Duration::from_secs(1));
                        gate.retire();
                        drop(lease);
                        return refuse("speech-tuning");
                    }
                }
                Arc::new(Mutex::new(Some(sapi)))
            }
            Err(_) => {
                gate.retire();
                drop(lease);
                return refuse("speech-startup");
            }
        }
    } else {
        Arc::new(Mutex::new(None))
    };

    let doc = match observe_scoped_web_document(incarnation, args.require_foreground) {
        Ok(d) => d,
        Err(_) => {
            gate.retire();
            if let Ok(mut g) = sapi_shared.lock() {
                if let Some(s) = g.take() {
                    let _ = s.shutdown(Duration::from_secs(2));
                }
            }
            drop(lease);
            return refuse("web-document-unavailable");
        }
    };

    let logical_count = Arc::new(Mutex::new(0u64));
    let bridge = SupervisedSpeechBridge {
        sapi: Arc::clone(&sapi_shared),
        logical_count: Arc::clone(&logical_count),
    };
    let mut engine = ScreenReaderEngine::new(
        VirtualCursor::new(VirtualBuffer::from_aom(&doc.root)),
        Box::new(bridge),
    );
    engine.app_mode = allaloud_core::engine::AppMode::VirtualBuffer;

    let nav_keys = [
        KeyEvent::new(Key::DownArrow, Modifiers::none(), true),
        KeyEvent::new(Key::Alpha('H'), Modifiers::none(), true),
        KeyEvent::new(Key::Alpha('U'), Modifiers::none(), true),
        KeyEvent::new(Key::Alpha('F'), Modifiers::none(), true),
        KeyEvent::new(Key::Enter, Modifiers::none(), true),
        KeyEvent::new(Key::Escape, Modifiers::none(), true),
    ];

    let mut nav_steps = 0u64;
    let mut entered_forms_mode = false;
    let mut exited_forms_mode = false;
    for (idx, mut key) in nav_keys.into_iter().enumerate() {
        key.time_ms = 1000 * (idx as u64 + 1);
        engine.handle_key_event(&key);
        nav_steps = nav_steps.saturating_add(1);
        if idx == 4 && engine.forms_mode {
            entered_forms_mode = true;
        }
        if idx == 5 && !engine.forms_mode {
            exited_forms_mode = true;
        }
        if args.speak {
            std::thread::sleep(Duration::from_millis(600));
            if let Ok(mut g) = sapi_shared.lock() {
                if let Some(s) = g.as_mut() {
                    let _ = s.pump();
                }
            }
        }
    }

    gate.retire();
    let sapi_receipt = sapi_shared
        .lock()
        .ok()
        .and_then(|mut g| g.take())
        .map(|s| s.shutdown(Duration::from_secs(2)));
    let (speech_spoken, speech_idle, speech_errors, submit_p50) = match sapi_receipt {
        Some(r) => (
            r.spoken_count,
            r.idle_on_exit,
            r.speech_errors,
            r.submission_latency.p50_ms,
        ),
        None => (0, true, 0, 0),
    };
    let logical_utterances = logical_count.lock().map(|n| *n).unwrap_or(0);
    drop(lease);

    let clean = speech_idle && speech_errors == 0 && doc.node_count > 0;
    let status = if clean { "ok" } else { "retirement-failed" };
    if receipt(&format!(
        r#"{{"event":"supervised-web","status":"{status}","target_pid":{},"web_nodes":{},"protected_redacted":{},"walk_ms":{},"nav_steps":{},"entered_forms_mode":{},"exited_forms_mode":{},"logical_utterances":{},"speech_spoken":{},"speech_errors":{},"speech_idle":{},"submit_p50_ms":{},"global_flag_touched":false,"audible_verified":false}}"#,
        args.target_pid,
        doc.node_count,
        doc.protected_redacted,
        doc.walk_ms,
        nav_steps,
        entered_forms_mode,
        exited_forms_mode,
        logical_utterances,
        speech_spoken,
        speech_errors,
        speech_idle,
        submit_p50
    ))
    .is_err()
    {
        return 1;
    }
    if clean {
        0
    } else {
        1
    }
}

/// Unified opt-in `NativeReaderRuntime` session on Windows wired to real
/// `WindowsForegroundDiscovery`, zero-value kernel-PID-scoped
/// `WindowsWinEventMetadataSubscriptions`, `WindowsInputSafety`, and
/// `WindowsNativeSpeechSink` (defaulting to silent-to-memory synthesis;
/// `--allow-audible` strictly requires supervisor lease handshake).
pub(crate) fn runtime_session(
    hold_ms: u64,
    scope_pid: Option<u32>,
    isolated_profile: Option<&str>,
    allow_audible: bool,
    await_supervisor_flag: bool,
    lease_id: Option<&str>,
) -> i32 {
    use allaloud_core::aom::Role;
    use allaloud_core::event::FocusEvent;
    use allaloud_core::settings::multilingual::{
        Language as ConfigLanguage, Mode as ConfigMode, Provider,
    };
    use allaloud_runtime::lifecycle::{
        DailyLifecyclePolicy, InputSafetyPort, LifecycleEventKind, SessionOwnerRegistry,
    };
    use allaloud_runtime::native_reader::{upstream_metadata_event, NativeReaderRuntime};
    use allaloud_runtime::settings_controller::CanonicalIsolatedProfile;
    use allaloud_runtime::speech::multilingual::{
        canonical_multilingual_settings, Admission, NativeSpeechSink,
    };
    use allaloud_windows::runtime_adapter::{
        WindowsForegroundDiscovery, WindowsInputSafety, WindowsNativeSpeechSink, WindowsSpeechMode,
        WindowsWinEventMetadataSubscriptions,
    };
    use allaloud_windows::scoped_reader::{observe_scoped, ProcessIncarnation};
    use std::path::Path;
    use std::sync::Arc;
    use std::time::Instant;

    if !(1..=60_000).contains(&hold_ms) {
        return refuse("bounded-duration");
    }
    let mut supervisor_lease = None;
    let mut stop_rx = None;
    if allow_audible {
        if !await_supervisor_flag {
            return refuse("audible-requires-supervisor");
        }
        let Some(lid) = lease_id else {
            return refuse("lease-id");
        };
        let (Some(frame), Some(stop_name)) = (
            preview_policy::session_frame_for(lid),
            preview_policy::stop_name(lid),
        ) else {
            return refuse("lease-id");
        };
        if !await_supervisor(frame) {
            return refuse("supervisor-frame");
        }
        match acquire(&stop_name) {
            Ok((lease, rx)) => {
                supervisor_lease = Some(lease);
                stop_rx = Some(rx);
            }
            Err(reason) => return refuse(reason),
        }
    }

    let mode = if allow_audible {
        WindowsSpeechMode::LiveAudible
    } else {
        WindowsSpeechMode::SilentMemorySynthesis
    };
    let sink = match WindowsNativeSpeechSink::new(Provider::WindowsOneCore, mode) {
        Ok(s) => s,
        Err(_) => match WindowsNativeSpeechSink::new(Provider::WindowsSapi5, mode) {
            Ok(s) => s,
            Err(_) => {
                drop(supervisor_lease);
                return refuse("speech-startup");
            }
        },
    };
    let provider = sink.provider();
    let catalog = sink.catalog();

    let voice_settings = if let Some(dir) = isolated_profile {
        let Ok(prof) = CanonicalIsolatedProfile::reopen(Path::new(dir)) else {
            drop(supervisor_lease);
            return refuse("unmarked-profile");
        };
        match prof.load_with_status() {
            Ok((settings, _)) => settings.voice,
            Err(_) => {
                drop(supervisor_lease);
                return refuse("profile-load");
            }
        }
    } else {
        let pick = |lang: ConfigLanguage| {
            catalog
                .iter()
                .find(|v| v.is_verified_local() && v.supported_language() == Some(lang))
                .map(|v| v.opaque_id.clone())
        };
        canonical_multilingual_settings(
            provider,
            ConfigMode::Auto,
            ConfigLanguage::English,
            Some(ConfigLanguage::English),
            pick(ConfigLanguage::English).as_deref(),
            pick(ConfigLanguage::Hebrew).as_deref(),
            pick(ConfigLanguage::Russian).as_deref(),
            0,
            0,
            0,
            80,
        )
    };

    let discovery = match scope_pid {
        Some(pid) => WindowsForegroundDiscovery::scoped_to_fixtures(vec![pid]),
        None => WindowsForegroundDiscovery::live_desktop(),
    };
    let reg = SessionOwnerRegistry::new();
    let gate = allaloud_runtime::SessionGate::new(u64::from(std::process::id()));
    let policy = DailyLifecyclePolicy {
        opt_in_enabled: true,
        ..DailyLifecyclePolicy::default()
    };
    let Ok((mut rt, _)) = NativeReaderRuntime::new(
        policy,
        Arc::clone(&reg),
        gate,
        discovery,
        WindowsWinEventMetadataSubscriptions::new(),
        WindowsInputSafety::new(),
        sink,
        voice_settings,
    ) else {
        drop(supervisor_lease);
        return refuse("runtime-init");
    };
    if rt.start().is_err() {
        drop(supervisor_lease);
        return refuse("runtime-start");
    }

    let started = Instant::now();
    let deadline = started + Duration::from_millis(hold_ms);
    let mut winevents = 0u64;
    let mut reads = 0u64;
    let mut last_focus_hwnd = 0isize;
    while Instant::now() < deadline {
        if let Some(ref rx) = stop_rx {
            if rx.try_recv().is_ok() {
                break;
            }
        }
        rt.poll_environment();
        if let Some(att) = rt.active_attachment().cloned() {
            while let Some((meta_ev, _dropped)) = rt
                .lifecycle_mut()
                .subscriptions_mut()
                .try_pop_metadata(att.subscription_id)
            {
                winevents = winevents.saturating_add(1);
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
                reads = reads.saturating_add(1);
                if obs.focus_hwnd_raw != last_focus_hwnd {
                    last_focus_hwnd = obs.focus_hwnd_raw;
                    let mut fe = obs
                        .explorer_focus
                        .unwrap_or_else(|| FocusEvent::new(Role::Edit));
                    if fe.name.is_none() && !obs.window_title.is_empty() && !obs.is_protected {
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
                        reads,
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
        std::thread::sleep(Duration::from_millis(25));
    }

    let samples = rt.speech().sink().submitted_streams();
    let pcm_bytes: usize = rt.speech().sink().samples.iter().map(|s| s.pcm_bytes).sum();
    let stopped_cleanly = rt.stop_normal().is_ok()
        && rt.lifecycle_mut().subscriptions_mut().active_count() == 0
        && rt.lifecycle().input_safety().is_fail_open()
        && !reg.is_owned();
    drop(supervisor_lease);
    let _ = receipt(&format!(
        r#"{{"event":"windows_runtime_session","passed":{stopped_cleanly},"provider":"{}","mode":"{}","hold_ms":{hold_ms},"zero_value_winevents":{winevents},"reads":{reads},"speech_samples":{samples},"pcm_bytes":{pcm_bytes},"stopped_cleanly":{stopped_cleanly},"audible_verified":false}}"#,
        provider.key(),
        if allow_audible {
            "live-audible"
        } else {
            "silent-memory"
        }
    ));
    if stopped_cleanly {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolated_profile_is_compiled_ephemeral_and_silent() {
        let profile = isolated_profile();
        assert!(profile.applications.is_empty());
        assert!(profile.sites.is_empty());
        assert!(profile.until_focus_moves.is_empty());
        assert!(profile.session.is_empty());
        let settings = profile.resolve(None, None);
        assert_eq!(settings.voice.synthesizer, Synthesizer::NoSpeech);
        assert_eq!(settings.voice.voice, None);
        assert_eq!(settings.typing_echo, TypingEcho::None);
        assert!(!settings.read_page_on_load);
        assert!(!settings.visual_tracking);
        assert!(!settings.confirm_exit);
    }

    #[test]
    fn preview_endpoint_cannot_target_ordinary_reader() {
        let name = preview_policy::stop_name("0123456789abcdef0123456789abcdef");
        assert_ne!(name, Some(instance::stop_event_name("Default")));
        assert_ne!(name, Some(instance::stop_event_name("Winlogon")));
    }
}
