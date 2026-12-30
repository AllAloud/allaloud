//! Bounded, independently stoppable macOS native reader session.
//! Ties scoped AX acquisition, strict AXObserver, shared ScreenReaderEngine,
//! strict-voice generation-fenced AVSpeechSynthesizer, and generation-stamped
//! opt-in fail-open CGEventTap.
use std::collections::VecDeque;
use std::io::Read;

const SESSION_FRAME_PREFIX: &str = "AllAloud-macos-session-v1";
const UTF8_BOM: &[u8] = b"\xef\xbb\xbf";

/// Validate a 32-lowercase-hex supervisor lease ID.
pub fn valid_lease_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

/// Build the exact closed-pipe supervisor frame required for active macOS sessions.
pub fn session_frame_for(id: &str) -> Option<Vec<u8>> {
    valid_lease_id(id).then(|| format!("{SESSION_FRAME_PREFIX} {id}\n").into_bytes())
}

/// Verify exact closed-pipe frame match (optional single UTF-8 BOM, no extra data).
pub fn verify_session_frame(input: impl Read, expected: &[u8]) -> bool {
    let mut observed = Vec::with_capacity(UTF8_BOM.len() + expected.len() + 1);
    input
        .take((UTF8_BOM.len() + expected.len() + 1) as u64)
        .read_to_end(&mut observed)
        .is_ok()
        && (observed == expected || observed.strip_prefix(UTF8_BOM) == Some(expected))
}

/// Content-free latency distribution summary in milliseconds.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LatencySummary {
    pub count: usize,
    pub p50_ms: u64,
    pub p95_ms: u64,
    pub p99_ms: u64,
    pub max_ms: u64,
}

impl LatencySummary {
    pub fn from_samples(samples: &[u64]) -> Self {
        if samples.is_empty() {
            return Self::default();
        }
        let mut sorted = samples.to_vec();
        sorted.sort_unstable();
        let n = sorted.len();
        let at = |pct: usize| -> u64 {
            let idx = (n.saturating_mul(pct)).saturating_sub(1) / 100;
            sorted.get(idx).copied().unwrap_or(0)
        };
        Self {
            count: n,
            p50_ms: at(50),
            p95_ms: at(95),
            p99_ms: at(99),
            max_ms: sorted.last().copied().unwrap_or(0),
        }
    }
}

/// Bounded ring of latency samples.
#[derive(Clone, Debug)]
pub struct BoundedSamples {
    max: usize,
    values: VecDeque<u64>,
}

impl BoundedSamples {
    pub fn new(max: usize) -> Self {
        Self {
            max: max.max(1),
            values: VecDeque::with_capacity(max.min(1024)),
        }
    }

    pub fn push(&mut self, value: u64) {
        if self.values.len() >= self.max {
            self.values.pop_front();
        }
        self.values.push_back(value);
    }

    pub fn summary(&self) -> LatencySummary {
        let slice: Vec<u64> = self.values.iter().copied().collect();
        LatencySummary::from_samples(&slice)
    }
}

/// Pure qualification predicate for CLI speech delivery: fails explicitly on
/// missing start callback, missing completion, timeout, speech errors, or
/// non-idle retirement rather than treating post-cancel idle as success.
pub fn speech_delivery_qualified(
    logical_utterances: u64,
    started: u64,
    finished: u64,
    cancelled: u64,
    errors: u64,
    timeouts: u64,
    idle_on_exit: bool,
) -> bool {
    if errors > 0 || timeouts > 0 || !idle_on_exit {
        return false;
    }
    if logical_utterances == 0 {
        return true;
    }
    started > 0 && finished > 0 && finished.saturating_add(cancelled) >= started
}

#[cfg(target_os = "macos")]
mod native_session {
    use super::*;
    use crate::commands::{passive_edit, BrowseCommand, Command};
    use crate::reader_native::{
        app_launch_epoch_ms, is_pid_frontmost, live_focus_identity, pump_runloop_ms, scoped_press,
        scoped_read, scoped_web_tree, AppSnapshot, AxNotification, NativeSpeechDriver, ReaderError,
        ScopedAxObserver, ScopedEventTap, ScriptVoices, SpeechTuning, TapAuthority, TapSignal,
        TapSignalKind,
    };
    use crate::web_tree::{build_web_aom, count_aom_nodes};
    use allaloud_core::event::{AccessibilityEvent, FocusEvent};
    use allaloud_core::speech::SpeechOutput;
    use allaloud_core::{AomNode, Role, ScreenReaderEngine, VirtualBuffer, VirtualCursor};
    use std::path::PathBuf;
    use std::sync::{mpsc, Arc, Mutex};
    use std::time::{Duration, Instant};

    #[derive(Clone, Debug)]
    pub struct SessionConfig {
        pub target_pid: i32,
        pub duration_ms: u64,
        pub allow_tap: bool,
        pub enable_speech: bool,
        pub voice: Option<String>,
        pub script_voices: Option<ScriptVoices>,
        pub voice_settings: Option<allaloud_core::settings::VoiceSettings>,
        pub rate: Option<i16>,
        pub volume: Option<u8>,
        pub require_foreground: bool,
        pub stop_file: Option<PathBuf>,
    }

    #[derive(Clone, Debug, Default)]
    pub struct SessionReceipt {
        pub status: &'static str,
        pub exit_reason: &'static str,
        pub target_pid: i32,
        pub observer_started: bool,
        pub tap_started: bool,
        pub speech_started: bool,
        pub speech_idle_on_exit: bool,
        pub speech_errors: u64,
        pub ax_reads: u64,
        pub ax_events_received: u64,
        pub ax_events_dropped: u64,
        pub synthetic_probes: u64,
        pub interactive_commands: u64,
        pub stale_signals_dropped: u64,
        pub logical_utterances: u64,
        pub protected_refusals: u64,
        pub stale_rejections: u64,
        pub permission_denials: u64,
        pub ax_latency: LatencySummary,
        pub web_refresh_latency: LatencySummary,
        pub web_buffer_refreshes: u64,
        pub native_activations: u64,
        pub speech_onset: LatencySummary,
        pub speech_started_callbacks: u64,
        pub speech_finished_callbacks: u64,
        pub speech_cancelled_callbacks: u64,
        pub speech_step_timeouts: u64,
        pub stale_speech_callbacks_ignored: u64,
        pub applied_rate_milli: Option<u32>,
        pub applied_volume_milli: Option<u32>,
    }

    #[derive(Clone, Default)]
    struct EngineSpeechBridge {
        driver: Arc<Mutex<Option<NativeSpeechDriver>>>,
        utterance_count: Arc<Mutex<u64>>,
    }

    impl SpeechOutput for EngineSpeechBridge {
        fn speak(&mut self, text: &str, interrupt: bool) {
            if let Ok(mut n) = self.utterance_count.lock() {
                *n = n.saturating_add(1);
            }
            if let Ok(mut guard) = self.driver.lock() {
                if let Some(drv) = guard.as_mut() {
                    let _ = drv.speak(text, interrupt);
                }
            }
        }

        fn stop(&mut self) {
            if let Ok(mut guard) = self.driver.lock() {
                if let Some(drv) = guard.as_mut() {
                    let _ = drv.stop();
                }
            }
        }
    }

    /// One-shot safe read + shared-engine synthetic probes (Focus, Title,
    /// Character, Word, Line) for an explicitly targeted PID, without a tap.
    pub fn evaluate_app_once(
        pid: i32,
        require_foreground: bool,
        speak: bool,
        voice: Option<String>,
    ) -> Result<SessionReceipt, ReaderError> {
        if speak && !require_foreground {
            return Err(ReaderError::WrongTarget);
        }
        let launch_ms = app_launch_epoch_ms(pid).ok_or(ReaderError::WrongTarget)?;
        let t0 = Instant::now();
        let snap = scoped_read(pid, launch_ms, require_foreground)?;
        let read_ms = t0.elapsed().as_millis() as u64;

        let mut receipt = SessionReceipt {
            status: "ok",
            exit_reason: "completed",
            target_pid: pid,
            ax_reads: 1,
            ax_latency: LatencySummary::from_samples(&[read_ms]),
            ..SessionReceipt::default()
        };

        let driver = if speak {
            let drv = NativeSpeechDriver::start(voice)?;
            receipt.speech_started = true;
            Arc::new(Mutex::new(Some(drv)))
        } else {
            Arc::new(Mutex::new(None))
        };
        let utterance_count = Arc::new(Mutex::new(0u64));
        let bridge = EngineSpeechBridge {
            driver: Arc::clone(&driver),
            utterance_count: Arc::clone(&utterance_count),
        };

        let root = AomNode::new(0, Role::Document);
        let mut engine = ScreenReaderEngine::new(
            VirtualCursor::new(VirtualBuffer::from_aom(&root)),
            Box::new(bridge),
        );
        engine.app_mode = allaloud_core::engine::AppMode::NativeControl;

        let wait_speech_step = |drv_lock: &Mutex<Option<NativeSpeechDriver>>| -> bool {
            let step_deadline = Instant::now() + Duration::from_secs(8);
            while Instant::now() < step_deadline {
                pump_runloop_ms(20);
                let active = drv_lock
                    .lock()
                    .ok()
                    .and_then(|mut g| {
                        g.as_mut().map(|d| {
                            let _ = d.pump();
                            d.has_pending_or_active()
                        })
                    })
                    .unwrap_or(false);
                if !active {
                    return true;
                }
            }
            false
        };

        let focus = snap.to_focus_event(1);
        engine.handle_accessibility_event(&AccessibilityEvent::Focus(focus));
        if speak && !wait_speech_step(&driver) {
            receipt.speech_step_timeouts = receipt.speech_step_timeouts.saturating_add(1);
        }

        let commands: &[Command] = if snap.text.is_some() {
            &[
                Command::Title,
                Command::Character,
                Command::Word,
                Command::Line,
            ]
        } else {
            &[Command::Title]
        };
        for (idx, cmd) in commands.iter().enumerate() {
            if let Some(mut key) = cmd.engine_key() {
                key.time_ms = 1000 * (idx as u64 + 1);
                engine.handle_key_event(&key);
                receipt.synthetic_probes = receipt.synthetic_probes.saturating_add(1);
                if speak && !wait_speech_step(&driver) {
                    receipt.speech_step_timeouts = receipt.speech_step_timeouts.saturating_add(1);
                }
            }
        }

        if let Ok(n) = utterance_count.lock() {
            receipt.logical_utterances = *n;
        }
        if let Ok(mut guard) = driver.lock() {
            if let Some(drv) = guard.take() {
                let m = drv.metrics();
                receipt.speech_started_callbacks = m.started;
                receipt.speech_finished_callbacks = m.finished;
                receipt.speech_cancelled_callbacks = m.cancelled;
                receipt.speech_errors = m.errors;
                receipt.stale_speech_callbacks_ignored = m.stale_callbacks_ignored;
                receipt.applied_rate_milli = m.applied_rate_milli;
                receipt.applied_volume_milli = m.applied_volume_milli;
                receipt.speech_onset = LatencySummary::from_samples(&m.onset_ms_samples);
                receipt.speech_idle_on_exit = drv.shutdown();
            } else {
                receipt.speech_idle_on_exit = true;
            }
        } else {
            receipt.speech_idle_on_exit = true;
        }
        if speak
            && !speech_delivery_qualified(
                receipt.logical_utterances,
                receipt.speech_started_callbacks,
                receipt.speech_finished_callbacks,
                receipt.speech_cancelled_callbacks,
                receipt.speech_errors,
                receipt.speech_step_timeouts,
                receipt.speech_idle_on_exit,
            )
        {
            receipt.status = "speech-delivery-failed";
        } else if receipt.speech_errors > 0 || !receipt.speech_idle_on_exit {
            receipt.status = "retirement-failed";
        }
        Ok(receipt)
    }

    fn revoke_session_state(
        authority: &TapAuthority,
        engine: &mut ScreenReaderEngine,
        driver: &Mutex<Option<NativeSpeechDriver>>,
        last_snapshot: &mut Option<AppSnapshot>,
        web_doc_hash: &mut Option<u64>,
        tap_rx: &mpsc::Receiver<TapSignal>,
        receipt: &mut SessionReceipt,
    ) {
        let _ = authority.revoke();
        *last_snapshot = None;
        *web_doc_hash = None;
        engine.forms_mode = false;
        engine.app_mode = allaloud_core::engine::AppMode::NativeControl;
        engine.cursor =
            VirtualCursor::new(VirtualBuffer::from_aom(&AomNode::new(0, Role::Document)));
        if let Ok(mut guard) = driver.lock() {
            if let Some(drv) = guard.as_mut() {
                let _ = drv.stop();
            }
        }
        let mut cleared = FocusEvent::new(Role::Generic);
        cleared.content_denied = true;
        engine.handle_accessibility_event(&AccessibilityEvent::Focus(cleared));
        while tap_rx.try_recv().is_ok() {
            receipt.stale_signals_dropped = receipt.stale_signals_dropped.saturating_add(1);
        }
    }

    /// Run a bounded, independently stoppable live macOS reader session scoped to `target_pid`.
    pub fn run_session(config: SessionConfig) -> Result<SessionReceipt, ReaderError> {
        // Active speech or keyboard tap sessions MUST require foreground target.
        if (config.enable_speech || config.allow_tap) && !config.require_foreground {
            return Err(ReaderError::WrongTarget);
        }
        let launch_ms = app_launch_epoch_ms(config.target_pid).ok_or(ReaderError::WrongTarget)?;
        let duration = Duration::from_millis(config.duration_ms.clamp(100, 120_000));
        let deadline = Instant::now() + duration;

        let mut receipt = SessionReceipt {
            status: "ok",
            exit_reason: "deadline",
            target_pid: config.target_pid,
            ..SessionReceipt::default()
        };

        let driver = if config.enable_speech {
            let mut drv = if let Some(ref vs) = config.voice_settings {
                let (d, _) = NativeSpeechDriver::start_from_settings(vs, true)?;
                d
            } else if let Some(sv) = config.script_voices.clone() {
                NativeSpeechDriver::start_multilingual(sv)?
            } else {
                NativeSpeechDriver::start(config.voice.clone())?
            };
            if config.rate.is_some() || config.volume.is_some() {
                drv.set_tuning(SpeechTuning {
                    rate: config.rate.unwrap_or(0),
                    volume: config.volume.unwrap_or(100),
                });
            }
            receipt.speech_started = true;
            Arc::new(Mutex::new(Some(drv)))
        } else {
            Arc::new(Mutex::new(None))
        };
        let utterance_count = Arc::new(Mutex::new(0u64));
        let bridge = EngineSpeechBridge {
            driver: Arc::clone(&driver),
            utterance_count: Arc::clone(&utterance_count),
        };

        let root = AomNode::new(0, Role::Document);
        let mut engine = ScreenReaderEngine::new(
            VirtualCursor::new(VirtualBuffer::from_aom(&root)),
            Box::new(bridge),
        );
        engine.app_mode = allaloud_core::engine::AppMode::NativeControl;

        let (ax_tx, ax_rx) = mpsc::sync_channel::<AxNotification>(64);
        let observer = ScopedAxObserver::start(config.target_pid, ax_tx)?;
        receipt.observer_started = true;

        let authority = Arc::new(TapAuthority::new());
        let (tap_tx, tap_rx) = mpsc::sync_channel::<TapSignal>(32);
        let tap = if config.allow_tap {
            let t = ScopedEventTap::start(Arc::clone(&authority), tap_tx)?;
            receipt.tap_started = true;
            Some(t)
        } else {
            None
        };

        let mut ax_samples = BoundedSamples::new(512);
        let mut web_samples = BoundedSamples::new(256);
        let mut generation: u64 = 1;
        let mut last_snapshot: Option<AppSnapshot> = None;
        let mut web_doc_hash: Option<u64> = None;

        let refresh = |eng: &mut ScreenReaderEngine,
                       rcpt: &mut SessionReceipt,
                       samples: &mut BoundedSamples,
                       web_lat: &mut BoundedSamples,
                       gen: &mut u64,
                       last: &mut Option<AppSnapshot>,
                       doc_hash: &mut Option<u64>,
                       auth: &TapAuthority|
         -> bool {
            let t0 = Instant::now();
            match scoped_read(config.target_pid, launch_ms, config.require_foreground) {
                Ok(snap) => {
                    samples.push(t0.elapsed().as_millis() as u64);
                    rcpt.ax_reads = rcpt.ax_reads.saturating_add(1);
                    if snap.is_protected {
                        revoke_session_state(auth, eng, &driver, last, doc_hash, &tap_rx, rcpt);
                        rcpt.protected_refusals = rcpt.protected_refusals.saturating_add(1);
                        return false;
                    }
                    let _ = auth.admit(snap.pid, snap.launch_epoch_ms, snap.element_hash);

                    // If target exposes an AXWebArea (e.g. Safari), refresh virtual buffer
                    // whenever document identity/hash changes (navigation, reload, tab switch).
                    let is_web_candidate = snap.role == "AXWebArea"
                        || snap.app_name.as_deref().is_some_and(|a| {
                            a.eq_ignore_ascii_case("Safari")
                                || a.eq_ignore_ascii_case("Google Chrome")
                                || a.eq_ignore_ascii_case("Firefox")
                        });
                    if is_web_candidate {
                        let tw = Instant::now();
                        if let Ok(tree) =
                            scoped_web_tree(config.target_pid, launch_ms, config.require_foreground)
                        {
                            if *doc_hash != Some(tree.doc_hash) && tree.nodes.len() > 1 {
                                web_lat.push(tw.elapsed().as_millis() as u64);
                                let aom = build_web_aom(&tree.nodes, snap.window_title.as_deref());
                                eng.cursor = VirtualCursor::new(VirtualBuffer::from_aom(&aom));
                                eng.app_mode = allaloud_core::engine::AppMode::VirtualBuffer;
                                eng.forms_mode = false;
                                *doc_hash = Some(tree.doc_hash);
                                rcpt.web_buffer_refreshes =
                                    rcpt.web_buffer_refreshes.saturating_add(1);
                                // Announce loaded page title / first line on fresh document load.
                                let title_key = allaloud_core::input::KeyEvent::new(
                                    allaloud_core::input::Key::UpArrow,
                                    allaloud_core::input::Modifiers {
                                        insert: true,
                                        ..allaloud_core::input::Modifiers::none()
                                    },
                                    true,
                                );
                                eng.handle_key_event(&title_key);
                            }
                            auth.set_web_mode(
                                eng.app_mode == allaloud_core::engine::AppMode::VirtualBuffer
                                    && !eng.forms_mode,
                                eng.forms_mode,
                            );
                            *last = Some(snap);
                            return true;
                        }
                    }

                    // Non-web control or Finder item: clear stale web buffer if we left a page.
                    if doc_hash.is_some() {
                        *doc_hash = None;
                        eng.forms_mode = false;
                        eng.app_mode = allaloud_core::engine::AppMode::NativeControl;
                        eng.cursor = VirtualCursor::new(VirtualBuffer::from_aom(&AomNode::new(
                            0,
                            Role::Document,
                        )));
                    }
                    auth.set_web_mode(false, false);

                    let same_control = last.as_ref().is_some_and(|prev| {
                        let base = prev.element_hash == snap.element_hash && prev.role == snap.role;
                        if snap.text.is_some() {
                            base
                        } else {
                            base && prev.window_title == snap.window_title
                                && prev.name == snap.name
                                && prev.selected == snap.selected
                        }
                    });
                    if same_control {
                        if let Some(ref txt) = snap.text {
                            eng.handle_accessibility_event(&AccessibilityEvent::TextContext(
                                txt.clone(),
                            ));
                        }
                    } else {
                        *gen = gen.saturating_add(1);
                        let focus = snap.to_focus_event(*gen);
                        eng.handle_accessibility_event(&AccessibilityEvent::Focus(focus));
                    }
                    *last = Some(snap);
                    true
                }
                Err(ReaderError::Protected) => {
                    revoke_session_state(auth, eng, &driver, last, doc_hash, &tap_rx, rcpt);
                    rcpt.protected_refusals = rcpt.protected_refusals.saturating_add(1);
                    false
                }
                Err(ReaderError::PermissionDenied) => {
                    revoke_session_state(auth, eng, &driver, last, doc_hash, &tap_rx, rcpt);
                    rcpt.permission_denials = rcpt.permission_denials.saturating_add(1);
                    false
                }
                Err(ReaderError::WrongTarget) => {
                    revoke_session_state(auth, eng, &driver, last, doc_hash, &tap_rx, rcpt);
                    rcpt.stale_rejections = rcpt.stale_rejections.saturating_add(1);
                    false
                }
                Err(ReaderError::Stale) => {
                    // If the target app is no longer frontmost, revoke immediately.
                    // Otherwise (transient selection/text change mid-read), drop this
                    // stale snapshot without wiping `last` so the window title is not
                    // spuriously re-announced while navigating.
                    if config.require_foreground && !is_pid_frontmost(config.target_pid) {
                        revoke_session_state(auth, eng, &driver, last, doc_hash, &tap_rx, rcpt);
                    }
                    rcpt.stale_rejections = rcpt.stale_rejections.saturating_add(1);
                    false
                }
                Err(_) => {
                    revoke_session_state(auth, eng, &driver, last, doc_hash, &tap_rx, rcpt);
                    false
                }
            }
        };

        let _ = refresh(
            &mut engine,
            &mut receipt,
            &mut ax_samples,
            &mut web_samples,
            &mut generation,
            &mut last_snapshot,
            &mut web_doc_hash,
            &authority,
        );

        let session_start = Instant::now();
        let now_ms =
            || -> u64 { 1000u64.saturating_add(session_start.elapsed().as_millis() as u64) };
        let mut last_poll = Instant::now();
        while Instant::now() < deadline {
            if let Some(ref stop_path) = config.stop_file {
                if stop_path.exists() {
                    receipt.exit_reason = "stop-file";
                    break;
                }
            }
            if !observer.is_alive() {
                receipt.exit_reason = "observer-lost";
                break;
            }
            if let Some(ref t) = tap {
                if !t.is_alive() {
                    receipt.exit_reason = "tap-lost";
                    break;
                }
            }
            if app_launch_epoch_ms(config.target_pid) != Some(launch_ms) {
                receipt.exit_reason = "target-exited";
                break;
            }
            if config.require_foreground
                && !is_pid_frontmost(config.target_pid)
                && authority.snapshot().admitted
            {
                revoke_session_state(
                    &authority,
                    &mut engine,
                    &driver,
                    &mut last_snapshot,
                    &mut web_doc_hash,
                    &tap_rx,
                    &mut receipt,
                );
            }

            let mut needs_refresh = false;
            while ax_rx.try_recv().is_ok() {
                receipt.ax_events_received = receipt.ax_events_received.saturating_add(1);
                needs_refresh = true;
            }
            // Periodic bounded poll (250ms) catches Finder selection or browser DOM/tab
            // updates that do not emit an AX notification on the application element.
            if !needs_refresh && last_poll.elapsed() >= Duration::from_millis(250) {
                needs_refresh = true;
            }
            if needs_refresh {
                last_poll = Instant::now();
                let _ = refresh(
                    &mut engine,
                    &mut receipt,
                    &mut ax_samples,
                    &mut web_samples,
                    &mut generation,
                    &mut last_snapshot,
                    &mut web_doc_hash,
                    &authority,
                );
            }

            let mut exit_requested = false;
            while let Ok(sig) = tap_rx.try_recv() {
                // Re-verify live focused AX element identity AND exact generation before execution.
                let Some(live_hash) = live_focus_identity(config.target_pid, launch_ms) else {
                    revoke_session_state(
                        &authority,
                        &mut engine,
                        &driver,
                        &mut last_snapshot,
                        &mut web_doc_hash,
                        &tap_rx,
                        &mut receipt,
                    );
                    receipt.stale_signals_dropped = receipt.stale_signals_dropped.saturating_add(1);
                    break;
                };
                if !authority.verify_exact(
                    sig.generation,
                    config.target_pid,
                    launch_ms,
                    sig.element_hash,
                ) || live_hash != sig.element_hash
                {
                    receipt.stale_signals_dropped = receipt.stale_signals_dropped.saturating_add(1);
                    continue;
                }
                match sig.kind {
                    TapSignalKind::Command(Command::Exit) => {
                        receipt.exit_reason = "command-exit";
                        exit_requested = true;
                        break;
                    }
                    TapSignalKind::Command(cmd) => {
                        if cmd.needs_text() {
                            let mut refreshed = refresh(
                                &mut engine,
                                &mut receipt,
                                &mut ax_samples,
                                &mut web_samples,
                                &mut generation,
                                &mut last_snapshot,
                                &mut web_doc_hash,
                                &authority,
                            );
                            // Single bounded retry (20 ms) ONLY for transient same-target
                            // stale reads (authority still intact and frontmost), never on
                            // protected, permission-denied, or wrong-target revocations.
                            if !refreshed
                                && authority.verify_exact(
                                    sig.generation,
                                    config.target_pid,
                                    launch_ms,
                                    sig.element_hash,
                                )
                                && (!config.require_foreground
                                    || is_pid_frontmost(config.target_pid))
                            {
                                pump_runloop_ms(20);
                                refreshed = refresh(
                                    &mut engine,
                                    &mut receipt,
                                    &mut ax_samples,
                                    &mut web_samples,
                                    &mut generation,
                                    &mut last_snapshot,
                                    &mut web_doc_hash,
                                    &authority,
                                );
                            }
                            if !refreshed {
                                receipt.stale_signals_dropped =
                                    receipt.stale_signals_dropped.saturating_add(1);
                                continue;
                            }
                            if !authority.verify_exact(
                                sig.generation,
                                config.target_pid,
                                launch_ms,
                                sig.element_hash,
                            ) {
                                receipt.stale_signals_dropped =
                                    receipt.stale_signals_dropped.saturating_add(1);
                                continue;
                            }
                        }
                        if let Some(mut key) = cmd.engine_key() {
                            key.time_ms = now_ms();
                            engine.handle_key_event(&key);
                            receipt.interactive_commands =
                                receipt.interactive_commands.saturating_add(1);
                        }
                    }
                    TapSignalKind::Browse(bcmd) => {
                        let mut key = bcmd.engine_key();
                        key.time_ms = now_ms();
                        if bcmd == BrowseCommand::Activate {
                            let target_elem = engine.cursor.current_node().and_then(|node| {
                                (node.role.is_interactive_control()
                                    && node.attributes.get("password").map(String::as_str)
                                        != Some("true"))
                                .then(|| {
                                    node.attributes
                                        .get("macos_element_hash")
                                        .and_then(|s| s.parse::<u64>().ok())
                                })
                                .flatten()
                            });
                            if let (Some(elem_hash), Some(expected_doc)) =
                                (target_elem, web_doc_hash)
                            {
                                // Revalidate live doc_hash before invoking AXPress so stale nodes
                                // from a previous page or tab are NEVER activated.
                                let live_ok = scoped_web_tree(
                                    config.target_pid,
                                    launch_ms,
                                    config.require_foreground,
                                )
                                .is_ok_and(|t| t.doc_hash == expected_doc);
                                if live_ok && scoped_press(config.target_pid, launch_ms, elem_hash)
                                {
                                    receipt.native_activations =
                                        receipt.native_activations.saturating_add(1);
                                    web_doc_hash = None;
                                } else {
                                    receipt.stale_signals_dropped =
                                        receipt.stale_signals_dropped.saturating_add(1);
                                }
                            } else {
                                engine.handle_key_event(&key);
                            }
                        } else {
                            engine.handle_key_event(&key);
                        }
                        receipt.interactive_commands =
                            receipt.interactive_commands.saturating_add(1);
                        authority.set_web_mode(
                            engine.app_mode == allaloud_core::engine::AppMode::VirtualBuffer
                                && !engine.forms_mode,
                            engine.forms_mode,
                        );
                    }
                    TapSignalKind::PassiveEdit(code, flags) => {
                        if let Some(mut key) = passive_edit(code, flags) {
                            key.time_ms = now_ms();
                            engine.handle_key_event(&key);
                        }
                    }
                    TapSignalKind::PassiveTypedChar(code, flags, ch) => {
                        if let Some(mut key) = crate::commands::passive_typed_key(code, flags, ch) {
                            key.time_ms = now_ms();
                            engine.handle_key_event(&key);
                        }
                    }
                    TapSignalKind::PassiveClipboard(_) => {}
                    TapSignalKind::ControlInterrupt => {
                        let mut key = allaloud_core::input::KeyEvent::new(
                            allaloud_core::input::Key::Control,
                            allaloud_core::input::Modifiers::none(),
                            true,
                        );
                        key.time_ms = now_ms();
                        engine.handle_key_event(&key);
                    }
                    TapSignalKind::EmergencyStop => {
                        receipt.exit_reason = "emergency-stop";
                        exit_requested = true;
                        break;
                    }
                }
            }
            if exit_requested {
                break;
            }

            if let Ok(mut guard) = driver.lock() {
                if let Some(drv) = guard.as_mut() {
                    let _ = drv.pump();
                }
            }
            pump_runloop_ms(15);
        }

        // Strict bounded teardown: revoke -> disable/stop tap -> stop observer -> retire speech.
        let _ = authority.revoke();
        let tap_retired_ok = if let Some(t) = tap {
            t.emergency_disable();
            t.stop_bounded()
        } else {
            true
        };
        receipt.ax_events_dropped = observer.dropped_events();
        let observer_retired_ok = observer.stop_bounded();

        if let Ok(n) = utterance_count.lock() {
            receipt.logical_utterances = *n;
        }
        receipt.ax_latency = ax_samples.summary();
        receipt.web_refresh_latency = web_samples.summary();

        if let Ok(mut guard) = driver.lock() {
            if let Some(drv) = guard.take() {
                let m = drv.metrics();
                receipt.speech_started_callbacks = m.started;
                receipt.speech_finished_callbacks = m.finished;
                receipt.speech_cancelled_callbacks = m.cancelled;
                receipt.speech_errors = m.errors;
                receipt.stale_speech_callbacks_ignored = m.stale_callbacks_ignored;
                receipt.applied_rate_milli = m.applied_rate_milli;
                receipt.applied_volume_milli = m.applied_volume_milli;
                receipt.speech_onset = LatencySummary::from_samples(&m.onset_ms_samples);
                receipt.speech_idle_on_exit = drv.shutdown();
            } else {
                receipt.speech_idle_on_exit = true;
            }
        }
        if !tap_retired_ok
            || !observer_retired_ok
            || receipt.speech_errors > 0
            || !receipt.speech_idle_on_exit
        {
            receipt.status = "retirement-failed";
        }
        Ok(receipt)
    }

    #[derive(Clone, Debug, Default)]
    pub struct WebReadReceipt {
        pub status: &'static str,
        pub target_pid: i32,
        pub doc_hash: u64,
        pub web_nodes: usize,
        pub protected_nodes_redacted: usize,
        pub walk_ms: u64,
        pub nav_steps: u64,
        pub entered_forms_mode: bool,
        pub exited_forms_mode: bool,
        pub logical_utterances: u64,
        pub speech_started_callbacks: u64,
        pub speech_finished_callbacks: u64,
        pub speech_step_timeouts: u64,
        pub speech_errors: u64,
        pub speech_idle_on_exit: bool,
        pub speech_onset: LatencySummary,
    }

    /// Acquire a live Safari `AXWebArea` tree, construct the portable `VirtualBuffer`,
    /// and exercise document-order line, heading (`H`), link (`U`), form (`F`),
    /// and explicit browse <-> forms mode transitions without leaking protected content.
    pub fn evaluate_web_once(
        pid: i32,
        require_foreground: bool,
        speak: bool,
        voice: Option<String>,
    ) -> Result<WebReadReceipt, ReaderError> {
        use allaloud_core::input::{Key, KeyEvent, Modifiers};
        if speak && !require_foreground {
            return Err(ReaderError::WrongTarget);
        }
        let launch_ms = app_launch_epoch_ms(pid).ok_or(ReaderError::WrongTarget)?;
        let t0 = Instant::now();
        let tree = scoped_web_tree(pid, launch_ms, require_foreground)?;
        let walk_ms = t0.elapsed().as_millis() as u64;

        let protected_nodes_redacted = tree.nodes.iter().filter(|n| n.is_protected).count();
        let aom = build_web_aom(&tree.nodes, None);
        let web_nodes = count_aom_nodes(&aom);

        let driver = if speak {
            let drv = NativeSpeechDriver::start(voice)?;
            Arc::new(Mutex::new(Some(drv)))
        } else {
            Arc::new(Mutex::new(None))
        };
        let utterance_count = Arc::new(Mutex::new(0u64));
        let bridge = EngineSpeechBridge {
            driver: Arc::clone(&driver),
            utterance_count: Arc::clone(&utterance_count),
        };

        let mut engine = ScreenReaderEngine::new(
            VirtualCursor::new(VirtualBuffer::from_aom(&aom)),
            Box::new(bridge),
        );
        engine.app_mode = allaloud_core::engine::AppMode::VirtualBuffer;

        let wait_speech_step = |drv_lock: &Mutex<Option<NativeSpeechDriver>>| -> bool {
            let step_deadline = Instant::now() + Duration::from_secs(8);
            while Instant::now() < step_deadline {
                pump_runloop_ms(20);
                let active = drv_lock
                    .lock()
                    .ok()
                    .and_then(|mut g| {
                        g.as_mut().map(|d| {
                            let _ = d.pump();
                            d.has_pending_or_active()
                        })
                    })
                    .unwrap_or(false);
                if !active {
                    return true;
                }
            }
            false
        };

        let mut receipt = WebReadReceipt {
            status: "ok",
            target_pid: pid,
            doc_hash: tree.doc_hash,
            web_nodes,
            protected_nodes_redacted,
            walk_ms,
            ..WebReadReceipt::default()
        };

        let nav_keys = [
            KeyEvent::new(Key::DownArrow, Modifiers::none(), true),
            KeyEvent::new(Key::Alpha('H'), Modifiers::none(), true),
            KeyEvent::new(Key::Alpha('U'), Modifiers::none(), true),
            KeyEvent::new(Key::Alpha('F'), Modifiers::none(), true),
            KeyEvent::new(Key::Enter, Modifiers::none(), true),
            KeyEvent::new(Key::Escape, Modifiers::none(), true),
        ];

        for (idx, mut key) in nav_keys.into_iter().enumerate() {
            key.time_ms = 1000 * (idx as u64 + 1);
            engine.handle_key_event(&key);
            receipt.nav_steps = receipt.nav_steps.saturating_add(1);
            if idx == 4 && engine.forms_mode {
                receipt.entered_forms_mode = true;
            }
            if idx == 5 && !engine.forms_mode {
                receipt.exited_forms_mode = true;
            }
            if speak && !wait_speech_step(&driver) {
                receipt.speech_step_timeouts = receipt.speech_step_timeouts.saturating_add(1);
            }
        }

        if let Ok(n) = utterance_count.lock() {
            receipt.logical_utterances = *n;
        }
        let mut cancelled = 0u64;
        if let Ok(mut guard) = driver.lock() {
            if let Some(drv) = guard.take() {
                let m = drv.metrics();
                receipt.speech_started_callbacks = m.started;
                receipt.speech_finished_callbacks = m.finished;
                cancelled = m.cancelled;
                receipt.speech_errors = m.errors;
                receipt.speech_onset = LatencySummary::from_samples(&m.onset_ms_samples);
                receipt.speech_idle_on_exit = drv.shutdown();
            } else {
                receipt.speech_idle_on_exit = true;
            }
        } else {
            receipt.speech_idle_on_exit = true;
        }
        if speak
            && !speech_delivery_qualified(
                receipt.logical_utterances,
                receipt.speech_started_callbacks,
                receipt.speech_finished_callbacks,
                cancelled,
                receipt.speech_errors,
                receipt.speech_step_timeouts,
                receipt.speech_idle_on_exit,
            )
        {
            receipt.status = "speech-delivery-failed";
        } else if receipt.speech_errors > 0 || !receipt.speech_idle_on_exit {
            receipt.status = "retirement-failed";
        }
        Ok(receipt)
    }
}

#[cfg(target_os = "macos")]
pub use native_session::{
    evaluate_app_once, evaluate_web_once, run_session, SessionConfig, SessionReceipt,
    WebReadReceipt,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Command;
    use crate::text::context;
    use allaloud_core::event::{AccessibilityEvent, FocusEvent};
    use allaloud_core::speech::SpeechOutput;
    use allaloud_core::{AomNode, Role, ScreenReaderEngine, VirtualBuffer, VirtualCursor};
    use std::io::Cursor;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct CaptureSpeech(Arc<Mutex<Vec<String>>>);

    impl SpeechOutput for CaptureSpeech {
        fn speak(&mut self, text: &str, _interrupt: bool) {
            if let Ok(mut out) = self.0.lock() {
                out.push(text.to_owned());
            }
        }
        fn stop(&mut self) {}
    }

    impl CaptureSpeech {
        fn take(&self) -> String {
            self.0
                .lock()
                .map(|mut v| std::mem::take(&mut *v).join(" "))
                .unwrap_or_default()
        }
    }

    #[test]
    fn session_framing_requires_exact_lease_and_eof() {
        let id = "0123456789abcdef0123456789abcdef";
        assert!(valid_lease_id(id));
        assert!(!valid_lease_id("short"));
        assert!(!valid_lease_id("0123456789ABCDEF0123456789ABCDEF"));
        let Some(frame) = session_frame_for(id) else {
            assert!(session_frame_for(id).is_some());
            return;
        };
        assert!(verify_session_frame(Cursor::new(frame.clone()), &frame));
        let mut extra = frame.clone();
        extra.push(b'x');
        assert!(!verify_session_frame(Cursor::new(extra), &frame));
    }

    #[test]
    fn latency_summary_computes_percentiles_and_bounds() {
        assert_eq!(LatencySummary::from_samples(&[]), LatencySummary::default());
        let mut ring = BoundedSamples::new(5);
        for v in [100, 10, 20, 30, 40, 50] {
            ring.push(v);
        }
        let s = ring.summary();
        assert_eq!(s.count, 5);
        assert_eq!(s.p50_ms, 30);
        assert_eq!(s.p95_ms, 50);
        assert_eq!(s.p99_ms, 50);
        assert_eq!(s.max_ms, 50);
    }

    #[test]
    fn multilingual_unicode_and_protected_focus_regression() {
        let speech = CaptureSpeech::default();
        let root = AomNode::new(0, Role::Document);
        let mut engine = ScreenReaderEngine::new(
            VirtualCursor::new(VirtualBuffer::from_aom(&root)),
            Box::new(speech.clone()),
        );
        engine.app_mode = allaloud_core::engine::AppMode::NativeControl;

        let doc = "Alpha beta.\nA😀e\u{0301} שלום Привет\nThird line.";
        let text = context(doc.to_owned(), 18, 0);
        assert!(text.is_some());
        let mut focus = FocusEvent::new(Role::Edit).with_name("Multilingual TextEdit");
        focus.multi_line = true;
        focus.text = text;
        engine.handle_accessibility_event(&AccessibilityEvent::Focus(focus));
        speech.take();

        if let Some(mut line_key) = Command::Line.engine_key() {
            line_key.time_ms = 1000;
            engine.handle_key_event(&line_key);
            let spoken = speech.take();
            assert!(spoken.contains("שלום"), "expected Hebrew in line: {spoken}");
            assert!(
                spoken.contains("Привет"),
                "expected Russian in line: {spoken}"
            );
            assert!(spoken.contains("😀"), "expected emoji in line: {spoken}");
        }

        let mut protected = FocusEvent::new(Role::Edit);
        protected.password = true;
        protected.content_denied = true;
        engine.handle_accessibility_event(&AccessibilityEvent::Focus(protected));
        let spoken = speech.take();
        assert!(!spoken.contains("שלום"));
        assert!(!spoken.contains("Alpha"));
    }

    #[test]
    fn cli_speech_qualification_fails_on_missing_start_completion_or_timeout() {
        // Complete delivery passes.
        assert!(speech_delivery_qualified(5, 5, 5, 0, 0, 0, true));
        // Interrupted + completed delivery passes.
        assert!(speech_delivery_qualified(5, 5, 3, 2, 0, 0, true));
        // Zero utterances (silent read) passes if idle and error-free.
        assert!(speech_delivery_qualified(0, 0, 0, 0, 0, 0, true));
        // Missing start callbacks despite idle on exit MUST FAIL.
        assert!(!speech_delivery_qualified(5, 0, 0, 0, 0, 0, true));
        // Started but never finished (only cancelled on shutdown) MUST FAIL.
        assert!(!speech_delivery_qualified(5, 2, 0, 2, 0, 0, true));
        // Started > finished + cancelled MUST FAIL.
        assert!(!speech_delivery_qualified(5, 5, 2, 1, 0, 0, true));
        // Any step timeout MUST FAIL even if idle on exit.
        assert!(!speech_delivery_qualified(5, 5, 5, 0, 0, 1, true));
        // Any speech error or non-idle exit MUST FAIL.
        assert!(!speech_delivery_qualified(5, 5, 5, 0, 1, 0, true));
        assert!(!speech_delivery_qualified(5, 5, 5, 0, 0, 0, false));
    }

    #[test]
    fn real_elapsed_timestamps_prevent_accidental_double_press_spelling() {
        let speech = CaptureSpeech::default();
        let root = AomNode::new(0, Role::Document);
        let mut engine = ScreenReaderEngine::new(
            VirtualCursor::new(VirtualBuffer::from_aom(&root)),
            Box::new(speech.clone()),
        );
        engine.app_mode = allaloud_core::engine::AppMode::NativeControl;
        let doc = "First line.\nSecond line.\nThird line.\n";
        let mut focus = FocusEvent::new(Role::Edit).with_name("Notes");
        focus.multi_line = true;
        focus.text = context(doc.to_owned(), 0, 0);
        engine.handle_accessibility_event(&AccessibilityEvent::Focus(focus));
        speech.take();

        // Consecutive Say Line commands > 350ms apart MUST read the line, never spell it.
        if let Some(mut k1) = Command::Line.engine_key() {
            k1.time_ms = 1000;
            engine.handle_key_event(&k1);
            let s1 = speech.take();
            assert!(s1.contains("First line"), "got: {s1}");
        }
        if let Some(mut k2) = Command::Line.engine_key() {
            k2.time_ms = 2500;
            engine.handle_key_event(&k2);
            let s2 = speech.take();
            assert!(
                s2.contains("First line"),
                "expected whole line (not spelled), got: {s2}"
            );
        }
    }
}
