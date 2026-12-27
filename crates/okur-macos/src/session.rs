//! Bounded, independently stoppable macOS native reader session.
//! Ties scoped AX acquisition, AXObserver, shared ScreenReaderEngine,
//! persistent generation-fenced AVSpeechSynthesizer, and opt-in fail-open CGEventTap.
use std::collections::VecDeque;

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

/// Bounded ring of latency samples to avoid unbounded memory growth in long sessions.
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

#[cfg(target_os = "macos")]
mod native_session {
    use super::*;
    use crate::commands::{passive_edit, Command};
    use crate::reader_native::{
        app_launch_epoch_ms, frontmost_pid, scoped_read, AppSnapshot, AxNotification,
        NativeSpeechDriver, ReaderError, ScopedAxObserver, ScopedEventTap, TapSignal,
    };
    use okur_core::event::AccessibilityEvent;
    use okur_core::speech::SpeechOutput;
    use okur_core::{AomNode, Role, ScreenReaderEngine, VirtualBuffer, VirtualCursor};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc, Mutex};
    use std::time::{Duration, Instant};

    #[derive(Clone, Debug)]
    pub struct SessionConfig {
        pub target_pid: i32,
        pub duration_ms: u64,
        pub allow_tap: bool,
        pub enable_speech: bool,
        pub voice: Option<String>,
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
        pub ax_reads: u64,
        pub ax_events_received: u64,
        pub ax_events_dropped: u64,
        pub commands_executed: u64,
        pub logical_utterances: u64,
        pub protected_refusals: u64,
        pub stale_rejections: u64,
        pub permission_denials: u64,
        pub ax_latency: LatencySummary,
        pub speech_onset: LatencySummary,
        pub speech_started_callbacks: u64,
        pub speech_finished_callbacks: u64,
        pub speech_cancelled_callbacks: u64,
        pub stale_speech_callbacks_ignored: u64,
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

    /// One-shot safe read + shared-engine evaluation (Focus, Title, Character, Word, Line)
    /// for an explicitly targeted PID, without installing any keyboard tap.
    pub fn evaluate_app_once(
        pid: i32,
        require_foreground: bool,
        speak: bool,
        voice: Option<String>,
    ) -> Result<SessionReceipt, ReaderError> {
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
        engine.app_mode = okur_core::engine::AppMode::NativeControl;

        let focus = snap.to_focus_event(1);
        engine.handle_accessibility_event(&AccessibilityEvent::Focus(focus));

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
                receipt.commands_executed = receipt.commands_executed.saturating_add(1);
            }
        }

        if speak {
            // Bounded wait for speech queue to drain and finish.
            let deadline = Instant::now() + Duration::from_secs(12);
            while Instant::now() < deadline {
                let busy = driver
                    .lock()
                    .ok()
                    .and_then(|mut g| {
                        g.as_mut().map(|d| {
                            d.pump();
                            d.is_speaking()
                        })
                    })
                    .unwrap_or(false);
                if !busy {
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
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
                receipt.stale_speech_callbacks_ignored = m.stale_callbacks_ignored;
                receipt.speech_onset = LatencySummary::from_samples(&m.onset_ms_samples);
                receipt.speech_idle_on_exit = drv.shutdown();
            } else {
                receipt.speech_idle_on_exit = true;
            }
        } else {
            receipt.speech_idle_on_exit = true;
        }
        Ok(receipt)
    }

    /// Run a bounded, independently stoppable live macOS reader session scoped to `target_pid`.
    pub fn run_session(config: SessionConfig) -> Result<SessionReceipt, ReaderError> {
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
            let drv = NativeSpeechDriver::start(config.voice.clone())?;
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
        engine.app_mode = okur_core::engine::AppMode::NativeControl;

        // Bounded channels (no unbounded ingress).
        let (ax_tx, ax_rx) = mpsc::sync_channel::<AxNotification>(64);
        let observer = ScopedAxObserver::start(config.target_pid, ax_tx)?;
        receipt.observer_started = true;

        let target_admitted = Arc::new(AtomicBool::new(false));
        let (tap_tx, tap_rx) = mpsc::sync_channel::<TapSignal>(32);
        let tap = if config.allow_tap {
            let t = ScopedEventTap::start(Arc::clone(&target_admitted), tap_tx)?;
            receipt.tap_started = true;
            Some(t)
        } else {
            None
        };

        let mut ax_samples = BoundedSamples::new(512);
        let mut generation: u64 = 1;
        let mut last_snapshot: Option<AppSnapshot> = None;

        // Helper closure to perform a scoped AX read and update target admission.
        let refresh = |eng: &mut ScreenReaderEngine,
                       rcpt: &mut SessionReceipt,
                       samples: &mut BoundedSamples,
                       gen: &mut u64,
                       last: &mut Option<AppSnapshot>,
                       admitted: &AtomicBool|
         -> bool {
            let t0 = Instant::now();
            match scoped_read(config.target_pid, launch_ms, config.require_foreground) {
                Ok(snap) => {
                    samples.push(t0.elapsed().as_millis() as u64);
                    rcpt.ax_reads = rcpt.ax_reads.saturating_add(1);
                    admitted.store(!snap.is_protected, Ordering::Release);
                    let focus = snap.to_focus_event(*gen);
                    if let Some(ref prev) = last {
                        if prev.role == snap.role && prev.window_title == snap.window_title {
                            if let Some(ref txt) = snap.text {
                                eng.handle_accessibility_event(&AccessibilityEvent::TextContext(
                                    txt.clone(),
                                ));
                            } else {
                                eng.handle_accessibility_event(&AccessibilityEvent::Focus(focus));
                            }
                        } else {
                            *gen = gen.saturating_add(1);
                            eng.handle_accessibility_event(&AccessibilityEvent::Focus(focus));
                        }
                    } else {
                        eng.handle_accessibility_event(&AccessibilityEvent::Focus(focus));
                    }
                    *last = Some(snap);
                    true
                }
                Err(ReaderError::Protected) => {
                    admitted.store(false, Ordering::Release);
                    rcpt.protected_refusals = rcpt.protected_refusals.saturating_add(1);
                    false
                }
                Err(ReaderError::PermissionDenied) => {
                    admitted.store(false, Ordering::Release);
                    rcpt.permission_denials = rcpt.permission_denials.saturating_add(1);
                    false
                }
                Err(ReaderError::WrongTarget | ReaderError::Stale) => {
                    admitted.store(false, Ordering::Release);
                    rcpt.stale_rejections = rcpt.stale_rejections.saturating_add(1);
                    false
                }
                Err(_) => {
                    admitted.store(false, Ordering::Release);
                    false
                }
            }
        };

        // Initial scoped read.
        refresh(
            &mut engine,
            &mut receipt,
            &mut ax_samples,
            &mut generation,
            &mut last_snapshot,
            &target_admitted,
        );

        let mut command_clock: u64 = 1000;
        while Instant::now() < deadline {
            if let Some(ref stop_path) = config.stop_file {
                if stop_path.exists() {
                    receipt.exit_reason = "stop-file";
                    break;
                }
            }
            if app_launch_epoch_ms(config.target_pid) != Some(launch_ms) {
                receipt.exit_reason = "target-exited";
                break;
            }
            if config.require_foreground && frontmost_pid() != Some(config.target_pid) {
                target_admitted.store(false, Ordering::Release);
            }

            // Drain AXObserver notifications (bounded).
            let mut needs_refresh = false;
            while let Ok(_notif) = ax_rx.try_recv() {
                receipt.ax_events_received = receipt.ax_events_received.saturating_add(1);
                needs_refresh = true;
            }
            if needs_refresh {
                refresh(
                    &mut engine,
                    &mut receipt,
                    &mut ax_samples,
                    &mut generation,
                    &mut last_snapshot,
                    &target_admitted,
                );
            }

            // Drain admitted keyboard signals (bounded).
            let mut exit_requested = false;
            while let Ok(sig) = tap_rx.try_recv() {
                match sig {
                    TapSignal::Command(Command::Exit) => {
                        receipt.exit_reason = "command-exit";
                        exit_requested = true;
                        break;
                    }
                    TapSignal::Command(cmd) => {
                        if cmd.needs_text() {
                            refresh(
                                &mut engine,
                                &mut receipt,
                                &mut ax_samples,
                                &mut generation,
                                &mut last_snapshot,
                                &target_admitted,
                            );
                        }
                        if let Some(mut key) = cmd.engine_key() {
                            command_clock = command_clock.saturating_add(100);
                            key.time_ms = command_clock;
                            engine.handle_key_event(&key);
                            receipt.commands_executed = receipt.commands_executed.saturating_add(1);
                        }
                    }
                    TapSignal::PassiveEdit(code, flags) => {
                        if let Some(mut key) = passive_edit(code, flags) {
                            command_clock = command_clock.saturating_add(50);
                            key.time_ms = command_clock;
                            engine.handle_key_event(&key);
                        }
                    }
                }
            }
            if exit_requested {
                break;
            }

            // Pump speech queue.
            if let Ok(mut guard) = driver.lock() {
                if let Some(drv) = guard.as_mut() {
                    let _ = drv.pump();
                }
            }
            std::thread::sleep(Duration::from_millis(15));
        }

        // Independent teardown order: disable/stop tap -> stop observer -> stop/retire speech.
        target_admitted.store(false, Ordering::Release);
        if let Some(t) = tap {
            t.emergency_disable();
            drop(t);
        }
        receipt.ax_events_dropped = observer.dropped_events();
        drop(observer);

        if let Ok(n) = utterance_count.lock() {
            receipt.logical_utterances = *n;
        }
        receipt.ax_latency = ax_samples.summary();

        if let Ok(mut guard) = driver.lock() {
            if let Some(drv) = guard.take() {
                let m = drv.metrics();
                receipt.speech_started_callbacks = m.started;
                receipt.speech_finished_callbacks = m.finished;
                receipt.speech_cancelled_callbacks = m.cancelled;
                receipt.stale_speech_callbacks_ignored = m.stale_callbacks_ignored;
                receipt.speech_onset = LatencySummary::from_samples(&m.onset_ms_samples);
                receipt.speech_idle_on_exit = drv.shutdown();
            } else {
                receipt.speech_idle_on_exit = true;
            }
        }
        Ok(receipt)
    }
}

#[cfg(target_os = "macos")]
pub use native_session::{evaluate_app_once, run_session, SessionConfig, SessionReceipt};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Command;
    use crate::text::context;
    use okur_core::event::{AccessibilityEvent, FocusEvent};
    use okur_core::speech::SpeechOutput;
    use okur_core::{AomNode, Role, ScreenReaderEngine, VirtualBuffer, VirtualCursor};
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
        engine.app_mode = okur_core::engine::AppMode::NativeControl;

        // English, supplementary emoji, combining acute, Hebrew, and Russian.
        let doc = "Alpha beta.\nA😀e\u{0301} שלום Привет\nThird line.";
        // UTF-16 offset of 'ש' in "Alpha beta.\nA😀e\u{0301} שלום Привет":
        // "Alpha beta.\n" = 12, "A" = 1, "😀" = 2, "e" = 1, "\u{0301}" = 1, " " = 1 => 18.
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

        // Transition to a protected field: no leaked text or echo.
        let mut protected = FocusEvent::new(Role::Edit);
        protected.password = true;
        protected.content_denied = true;
        engine.handle_accessibility_event(&AccessibilityEvent::Focus(protected));
        let spoken = speech.take();
        assert!(!spoken.contains("שלום"));
        assert!(!spoken.contains("Alpha"));
    }
}
