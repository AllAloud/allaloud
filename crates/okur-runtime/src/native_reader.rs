//! Unified native reader runtime uniting ONE session owner
//! (`DailySessionLifecycle`), ONE semantic reading engine
//! (`okur_core::ScreenReaderEngine`), and ONE multilingual speech owner
//! (`MultilingualSpeechPipeline`).
//!
//! Every announcement produced by `ScreenReaderEngine` — focus, title,
//! object/control role & state, list/tree/table position, caret/selection/typing
//! feedback, browse/forms web navigation, Say All continuation, and concise
//! unsupported-surface guidance — routes through the exact same
//! `MultilingualSpeechPipeline`, subject to `SessionGate` + `SpeechFence`
//! generation/epoch invalidation and pre-acquisition protected-content refusal.
//!
//! Neutral crate invariant: zero OS handles, zero platform `cfg` gates, zero
//! panicking calls. Guarded OFF by default via `DailyLifecyclePolicy`.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use okur_core::aom::{AomNode, Role};
use okur_core::event::{AccessibilityEvent, FocusEvent};
use okur_core::input::KeyEvent;
use okur_core::settings::VoiceSettings;
use okur_core::speech::SpeechOutput;
use okur_core::{ScreenReaderEngine, VirtualBuffer, VirtualCursor};

use crate::lifecycle::{
    AppAttachment, AppIdentity, DailyLifecyclePolicy, DailySessionLifecycle, EmergencyReason,
    EventDisposition, EventPrivacyClass, EventSource, ForegroundDiscoveryPort, IncomingAppEvent,
    InputSafetyPort, LifecycleError, LifecycleEventKind, LifecycleState, PerAppSubscriptionPort,
    SessionOwnerRegistry, SuspendReason,
};
use crate::speech::multilingual::{
    Admission, CallbackOutcome, Hint, Literal, MultilingualSpeechPipeline, NativeCallback,
    NativeSpeechSink, SpeechKind, VoiceFallbackNotice,
};
use crate::SessionGate;

/// Maximum pending speech requests captured from one engine step before
/// flushing into the single `MultilingualSpeechPipeline`.
const MAX_ENGINE_STEP_UTTERANCES: usize = 32;

/// Bounded ring size for semantic announcement deduplication across native
/// and upstream layers.
const SEMANTIC_DEDUP_RING: usize = 32;

/// Time window (ms) within which an identical announcement for the same
/// `(app_epoch, target_fingerprint, caret_witness)` is suppressed as a
/// duplicate layer echo. Distinct caret/selection witnesses or distinct
/// causal events are NEVER suppressed.
const SEMANTIC_DEDUP_WINDOW_MS: u64 = 40;

#[derive(Debug, Clone)]
struct CapturedSpeech {
    text: String,
    interrupt: bool,
}

#[derive(Debug, Default)]
struct SpeechCaptureState {
    pending: VecDeque<CapturedSpeech>,
    stop_requested: bool,
    dropped_overflow: u64,
}

/// Synchronous bridge given to `ScreenReaderEngine` so every engine utterance
/// and stop command is captured without a second thread or second speech queue,
/// then flushed immediately into `MultilingualSpeechPipeline`.
#[derive(Clone, Default)]
struct EnginePipelineBridge {
    state: Arc<Mutex<SpeechCaptureState>>,
}

impl EnginePipelineBridge {
    fn drain_into(&self, out: &mut Vec<CapturedSpeech>) -> (bool, u64) {
        out.clear();
        let Ok(mut guard) = self.state.lock() else {
            return (false, 0);
        };
        let stop = guard.stop_requested;
        guard.stop_requested = false;
        out.extend(guard.pending.drain(..));
        let drops = guard.dropped_overflow;
        (stop, drops)
    }

    fn clear(&self) {
        if let Ok(mut guard) = self.state.lock() {
            guard.pending.clear();
            guard.stop_requested = false;
        }
    }
}

impl SpeechOutput for EnginePipelineBridge {
    fn speak(&mut self, text: &str, interrupt: bool) {
        let Ok(mut guard) = self.state.lock() else {
            return;
        };
        if interrupt {
            guard.pending.clear();
        }
        if guard.pending.len() >= MAX_ENGINE_STEP_UTTERANCES {
            guard.dropped_overflow = guard.dropped_overflow.saturating_add(1);
            return;
        }
        guard.pending.push_back(CapturedSpeech {
            text: text.to_owned(),
            interrupt,
        });
    }

    fn stop(&mut self) {
        let Ok(mut guard) = self.state.lock() else {
            return;
        };
        guard.pending.clear();
        guard.stop_requested = true;
    }
}

/// Bounded, interruptible Say All continuation state bound to exact app,
/// document, and speech output epochs. Any mismatch immediately cancels
/// remaining lines so stale multilingual segments can never resume.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SayAllCursor {
    active: bool,
    app_epoch: u64,
    document_epoch: u64,
    output_epoch: u64,
    lines: VecDeque<String>,
    lines_spoken: u64,
    lines_cancelled: u64,
}

impl SayAllCursor {
    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn remaining(&self) -> usize {
        self.lines.len()
    }

    pub fn lines_spoken(&self) -> u64 {
        self.lines_spoken
    }

    pub fn lines_cancelled(&self) -> u64 {
        self.lines_cancelled
    }

    fn start(
        &mut self,
        app_epoch: u64,
        document_epoch: u64,
        output_epoch: u64,
        lines: Vec<String>,
    ) {
        self.cancel();
        self.lines = lines.into_iter().filter(|l| !l.trim().is_empty()).collect();
        self.active = !self.lines.is_empty();
        self.app_epoch = app_epoch;
        self.document_epoch = document_epoch;
        self.output_epoch = output_epoch;
    }

    fn next_line_if_current(
        &mut self,
        app_epoch: u64,
        document_epoch: u64,
        output_epoch: u64,
    ) -> Option<String> {
        if !self.active {
            return None;
        }
        if self.app_epoch != app_epoch
            || self.document_epoch != document_epoch
            || self.output_epoch != output_epoch
        {
            self.cancel();
            return None;
        }
        let next = self.lines.pop_front();
        if next.is_some() {
            self.lines_spoken = self.lines_spoken.saturating_add(1);
        }
        if self.lines.is_empty() {
            self.active = false;
        }
        next
    }

    fn cancel(&mut self) {
        if !self.lines.is_empty() {
            self.lines_cancelled = self.lines_cancelled.saturating_add(self.lines.len() as u64);
            self.lines.clear();
        }
        self.active = false;
    }
}

#[inline]
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SemanticDedupEntry {
    app_epoch: u64,
    target_fingerprint: u64,
    caret_witness: u64,
    text_hash: u64,
    text_len: usize,
    text: String,
    timestamp_ms: u64,
}

#[derive(Debug, Default)]
struct SemanticDeduplicator {
    ring: VecDeque<SemanticDedupEntry>,
}

impl SemanticDeduplicator {
    fn is_duplicate(
        &mut self,
        app_epoch: u64,
        target_fingerprint: u64,
        caret_witness: u64,
        text: &str,
        timestamp_ms: u64,
    ) -> bool {
        let text_hash = fnv1a_64(text.as_bytes());
        let text_len = text.len();
        let dup = self.ring.iter().any(|e| {
            e.app_epoch == app_epoch
                && e.target_fingerprint == target_fingerprint
                && e.caret_witness == caret_witness
                && e.text_hash == text_hash
                && e.text_len == text_len
                && timestamp_ms.abs_diff(e.timestamp_ms) <= SEMANTIC_DEDUP_WINDOW_MS
                && e.text == text
        });
        if dup {
            return true;
        }
        // Reuse the evicted String allocation once the bounded ring is full.
        if self.ring.len() >= SEMANTIC_DEDUP_RING {
            if let Some(mut recycled) = self.ring.pop_front() {
                recycled.app_epoch = app_epoch;
                recycled.target_fingerprint = target_fingerprint;
                recycled.caret_witness = caret_witness;
                recycled.text_hash = text_hash;
                recycled.text_len = text_len;
                recycled.text.clear();
                recycled.text.push_str(text);
                recycled.timestamp_ms = timestamp_ms;
                self.ring.push_back(recycled);
                return false;
            }
        }
        self.ring.push_back(SemanticDedupEntry {
            app_epoch,
            target_fingerprint,
            caret_witness,
            text_hash,
            text_len,
            text: text.to_owned(),
            timestamp_ms,
        });
        false
    }

    fn clear(&mut self) {
        self.ring.clear();
    }
}

/// Decision returned by [`NativeReaderRuntime::handle_key_command_with_decision`]
/// pairing the lifecycle event disposition with whether the native hook/tap
/// should consume the key or pass it straight through to the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyCommandOutcome {
    pub disposition: EventDisposition,
    pub consumed: bool,
}

/// Content-free runtime metrics combining lifecycle, semantic engine, Say All,
/// and speech-owner outcomes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NativeRuntimeMetrics {
    pub focus_events_handled: u64,
    pub documents_loaded: u64,
    pub keys_handled: u64,
    pub semantic_duplicates_suppressed: u64,
    pub unsupported_guidance_spoken: u64,
    pub protected_refusals: u64,
    pub stale_inputs_rejected: u64,
    pub engine_bridge_overflows: u64,
}

/// Complete native reader runtime uniting lifecycle state machine, semantic
/// `ScreenReaderEngine`, Say All bounded continuation cursor, semantic
/// deduplicator, and single `MultilingualSpeechPipeline`.
pub struct NativeReaderRuntime<D, P, I, S>
where
    D: ForegroundDiscoveryPort,
    P: PerAppSubscriptionPort,
    I: InputSafetyPort,
    S: NativeSpeechSink,
{
    lifecycle: DailySessionLifecycle<D, P, I, S>,
    engine: ScreenReaderEngine,
    bridge: EnginePipelineBridge,
    flush_buf: Vec<CapturedSpeech>,
    say_all: SayAllCursor,
    semantic_dedup: SemanticDeduplicator,
    last_app_epoch: u64,
    last_doc_hash: Option<u64>,
    metrics: NativeRuntimeMetrics,
}

impl<D, P, I, S> NativeReaderRuntime<D, P, I, S>
where
    D: ForegroundDiscoveryPort,
    P: PerAppSubscriptionPort,
    I: InputSafetyPort,
    S: NativeSpeechSink,
{
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        policy: DailyLifecyclePolicy,
        owner_registry: Arc<SessionOwnerRegistry>,
        gate: Arc<SessionGate>,
        discovery: D,
        subscriptions: P,
        input_safety: I,
        sink: S,
        initial_settings: VoiceSettings,
    ) -> Result<(Self, Vec<VoiceFallbackNotice>), LifecycleError> {
        let (lifecycle, notices) = DailySessionLifecycle::new(
            policy,
            owner_registry,
            gate,
            discovery,
            subscriptions,
            input_safety,
            sink,
            initial_settings,
        )?;
        let bridge = EnginePipelineBridge::default();
        let root = AomNode::new(0, Role::Document);
        let mut engine = ScreenReaderEngine::new(
            VirtualCursor::new(VirtualBuffer::from_aom(&root)),
            Box::new(bridge.clone()),
        );
        engine.app_mode = okur_core::engine::AppMode::NativeControl;
        Ok((
            Self {
                lifecycle,
                engine,
                bridge,
                flush_buf: Vec::with_capacity(8),
                say_all: SayAllCursor::default(),
                semantic_dedup: SemanticDeduplicator::default(),
                last_app_epoch: 0,
                last_doc_hash: None,
                metrics: NativeRuntimeMetrics::default(),
            },
            notices,
        ))
    }

    pub fn start(&mut self) -> Result<(), LifecycleError> {
        self.lifecycle.start()?;
        self.sync_app_epoch();
        Ok(())
    }

    pub fn state(&self) -> &LifecycleState {
        self.lifecycle.state()
    }

    pub fn active_attachment(&self) -> Option<&AppAttachment> {
        self.lifecycle.active_attachment()
    }

    pub fn engine(&self) -> &ScreenReaderEngine {
        &self.engine
    }

    pub fn engine_mut(&mut self) -> &mut ScreenReaderEngine {
        &mut self.engine
    }

    pub fn lifecycle(&self) -> &DailySessionLifecycle<D, P, I, S> {
        &self.lifecycle
    }

    pub fn lifecycle_mut(&mut self) -> &mut DailySessionLifecycle<D, P, I, S> {
        &mut self.lifecycle
    }

    pub fn speech(&self) -> &MultilingualSpeechPipeline<S> {
        self.lifecycle.speech()
    }

    pub fn speech_mut(&mut self) -> &mut MultilingualSpeechPipeline<S> {
        self.lifecycle.speech_mut()
    }

    pub fn say_all(&self) -> &SayAllCursor {
        &self.say_all
    }

    pub fn runtime_metrics(&self) -> &NativeRuntimeMetrics {
        &self.metrics
    }

    /// Poll global foreground discovery, permissions, and secure-input state.
    /// When the foreground app changes or suspends, clears stale engine state,
    /// invalidates Say All, and retires old virtual buffers immediately.
    pub fn poll_environment(&mut self) {
        self.lifecycle.poll_foreground_and_environment();
        self.sync_app_epoch();
    }

    fn sync_app_epoch(&mut self) {
        let current_epoch = self.active_attachment().map_or(0, |a| a.app_epoch);
        if current_epoch != self.last_app_epoch {
            self.last_app_epoch = current_epoch;
            self.clear_reading_context();
        }
    }

    fn clear_reading_context(&mut self) {
        self.say_all.cancel();
        self.bridge.clear();
        self.semantic_dedup.clear();
        self.last_doc_hash = None;
        self.engine.forms_mode = false;
        self.engine.app_mode = okur_core::engine::AppMode::NativeControl;
        self.engine.cursor =
            VirtualCursor::new(VirtualBuffer::from_aom(&AomNode::new(0, Role::Document)));
        let mut cleared = FocusEvent::new(Role::Generic);
        cleared.content_denied = true;
        self.engine
            .handle_accessibility_event(&AccessibilityEvent::Focus(cleared));
        self.bridge.clear();
    }

    /// Handle a verified, pre-acquisition-checked native focus or editing event
    /// from the active application epoch. Protected/unknown controls fail closed
    /// immediately before any text enters `ScreenReaderEngine` or speech.
    #[allow(clippy::too_many_arguments)]
    pub fn handle_native_focus(
        &mut self,
        app: &AppIdentity,
        app_epoch: u64,
        subscription_id: u64,
        target_fingerprint: u64,
        caret_witness: u64,
        timestamp_ms: u64,
        admission: Admission,
        event: FocusEvent,
    ) -> EventDisposition {
        self.sync_app_epoch();
        let Some(att) = self.active_attachment().cloned() else {
            self.metrics.stale_inputs_rejected =
                self.metrics.stale_inputs_rejected.saturating_add(1);
            return EventDisposition::DroppedInactiveState;
        };
        if app != &att.app || app_epoch != att.app_epoch || subscription_id != att.subscription_id {
            self.metrics.stale_inputs_rejected =
                self.metrics.stale_inputs_rejected.saturating_add(1);
            return EventDisposition::DroppedStaleEpoch;
        }
        if admission != Admission::Ordinary || event.password || event.content_denied {
            self.metrics.protected_refusals = self.metrics.protected_refusals.saturating_add(1);
            self.lifecycle.input_safety_mut().revoke_focus_fail_open();
            self.clear_reading_context();
            self.lifecycle.suspend_with(SuspendReason::ProtectedFocus);
            return EventDisposition::DroppedProtected;
        }
        // Bind live input safety strictly to the verified non-zero focused control
        // identity. Unknown focus (`target_fingerprint == 0`) remains fail-open.
        let _ = self.lifecycle.input_safety_mut().admit_verified_focus(
            app,
            app_epoch,
            att.target_generation,
            target_fingerprint,
        );

        // Cancel any active Say All when focus moves to a new target.
        if self.say_all.is_active() {
            self.say_all.cancel();
            let _ = self.lifecycle.speech_mut().cancel_all();
        }
        let _ = self.lifecycle.speech_mut().advance_source_revision();
        self.metrics.focus_events_handled = self.metrics.focus_events_handled.saturating_add(1);

        self.engine
            .handle_accessibility_event(&AccessibilityEvent::Focus(event));
        self.flush_engine_speech(
            SpeechKind::Ordinary,
            app_epoch,
            target_fingerprint,
            caret_witness,
            timestamp_ms,
            &[],
            &[],
        )
    }

    /// Load or refresh a verified, password-redacted web or document AOM tree
    /// for the active application epoch. Automatically invalidates Say All and
    /// stale buffers when `doc_hash` changes while preserving browse navigation
    /// if the document identity is unchanged.
    pub fn handle_document_tree(
        &mut self,
        app: &AppIdentity,
        app_epoch: u64,
        doc_hash: u64,
        timestamp_ms: u64,
        root: &AomNode,
        announce_title: bool,
    ) -> EventDisposition {
        self.sync_app_epoch();
        let Some(att) = self.active_attachment().cloned() else {
            self.metrics.stale_inputs_rejected =
                self.metrics.stale_inputs_rejected.saturating_add(1);
            return EventDisposition::DroppedInactiveState;
        };
        if app != &att.app || app_epoch != att.app_epoch {
            self.metrics.stale_inputs_rejected =
                self.metrics.stale_inputs_rejected.saturating_add(1);
            return EventDisposition::DroppedStaleEpoch;
        }
        if self.last_doc_hash == Some(doc_hash) {
            return EventDisposition::Deduplicated;
        }

        self.say_all.cancel();
        let _ = self.lifecycle.gate().advance_document_epoch();
        let _ = self.lifecycle.speech_mut().on_target_or_app_switch();
        self.engine.cursor = VirtualCursor::new(VirtualBuffer::from_aom(root));
        self.engine.app_mode = okur_core::engine::AppMode::VirtualBuffer;
        self.engine.forms_mode = false;
        self.last_doc_hash = Some(doc_hash);
        self.metrics.documents_loaded = self.metrics.documents_loaded.saturating_add(1);

        if announce_title {
            if let Some(ref title) = root.name {
                if !title.trim().is_empty() {
                    return match self.lifecycle.speech_mut().enqueue(
                        SpeechKind::Document,
                        Admission::Ordinary,
                        title,
                        &[],
                        &[],
                        None,
                        true,
                    ) {
                        Ok(_) => EventDisposition::ProcessedSpoken,
                        Err(_) => EventDisposition::SpeechFaulted,
                    };
                }
            }
        }
        let _ = timestamp_ms;
        EventDisposition::ProcessedMetadataOnly
    }

    /// Handle a pre-read-classified text-change or selection-change signal.
    /// Any protected or unknown admission immediately revokes focus authority,
    /// clears snapshots, cancels speech, and refuses text acquisition or output
    /// (covering secrets carried in text deltas, selection ranges, or names).
    #[allow(clippy::too_many_arguments)]
    pub fn handle_text_or_selection_signal(
        &mut self,
        app: &AppIdentity,
        app_epoch: u64,
        subscription_id: u64,
        target_fingerprint: u64,
        caret_witness: u64,
        timestamp_ms: u64,
        admission: Admission,
        text_delta: Option<&str>,
    ) -> EventDisposition {
        self.sync_app_epoch();
        let Some(att) = self.active_attachment().cloned() else {
            self.metrics.stale_inputs_rejected =
                self.metrics.stale_inputs_rejected.saturating_add(1);
            return EventDisposition::DroppedInactiveState;
        };
        if app != &att.app || app_epoch != att.app_epoch || subscription_id != att.subscription_id {
            self.metrics.stale_inputs_rejected =
                self.metrics.stale_inputs_rejected.saturating_add(1);
            return EventDisposition::DroppedStaleEpoch;
        }
        if admission != Admission::Ordinary {
            self.metrics.protected_refusals = self.metrics.protected_refusals.saturating_add(1);
            self.lifecycle.input_safety_mut().revoke_focus_fail_open();
            self.clear_reading_context();
            self.lifecycle.suspend_with(SuspendReason::ProtectedFocus);
            return EventDisposition::DroppedProtected;
        }
        let Some(delta) = text_delta.filter(|t| !t.trim().is_empty()) else {
            return EventDisposition::ProcessedMetadataOnly;
        };
        if self.semantic_dedup.is_duplicate(
            app_epoch,
            target_fingerprint,
            caret_witness,
            delta,
            timestamp_ms,
        ) {
            self.metrics.semantic_duplicates_suppressed = self
                .metrics
                .semantic_duplicates_suppressed
                .saturating_add(1);
            return EventDisposition::Deduplicated;
        }
        match self.lifecycle.speech_mut().enqueue(
            SpeechKind::Ordinary,
            Admission::Ordinary,
            delta,
            &[],
            &[],
            None,
            true,
        ) {
            Ok(_) => EventDisposition::ProcessedSpoken,
            Err(_) => EventDisposition::SpeechFaulted,
        }
    }

    /// Feed a metadata-only upstream `xa11y` 0.17.2 event (e.g. `WindowOpened`)
    /// through the lifecycle privacy boundary. Any upstream event carrying
    /// content is strictly refused.
    pub fn handle_upstream_metadata_event(&mut self, event: IncomingAppEvent) -> EventDisposition {
        if event.source != EventSource::UpstreamXa11y
            || event.privacy_class != EventPrivacyClass::MetadataInvalidation
            || event.announcement.is_some()
        {
            return EventDisposition::DroppedUnsafeUpstreamContent;
        }
        if self.lifecycle.enqueue_event_nonblocking(event).is_err() {
            return EventDisposition::DroppedQueueFull;
        }
        self.lifecycle
            .step_once()
            .unwrap_or(EventDisposition::DroppedInactiveState)
    }

    /// Execute a verified, generation-stamped keyboard command through
    /// `ScreenReaderEngine`, returning both the lifecycle disposition and
    /// whether the key should be consumed (`consumed=true`) or passed straight
    /// through to the focused application (`consumed=false`).
    pub fn handle_key_command_with_decision(
        &mut self,
        app_epoch: u64,
        target_generation: u64,
        target_fingerprint: u64,
        caret_witness: u64,
        key: &KeyEvent,
    ) -> KeyCommandOutcome {
        self.sync_app_epoch();
        let Some(att) = self.active_attachment().cloned() else {
            self.metrics.stale_inputs_rejected =
                self.metrics.stale_inputs_rejected.saturating_add(1);
            return KeyCommandOutcome {
                disposition: EventDisposition::DroppedInactiveState,
                consumed: false,
            };
        };
        if app_epoch != att.app_epoch || target_generation != att.target_generation {
            self.metrics.stale_inputs_rejected =
                self.metrics.stale_inputs_rejected.saturating_add(1);
            return KeyCommandOutcome {
                disposition: EventDisposition::DroppedStaleEpoch,
                consumed: false,
            };
        }

        // Control always interrupts speech and cancels active Say All immediately,
        // while passing Control through so OS/app shortcuts remain intact.
        if key.key == okur_core::input::Key::Control && key.is_down {
            self.say_all.cancel();
            let _ = self.lifecycle.speech_mut().cancel_all();
            self.metrics.keys_handled = self.metrics.keys_handled.saturating_add(1);
            return KeyCommandOutcome {
                disposition: EventDisposition::ProcessedMetadataOnly,
                consumed: false,
            };
        }

        // Screen-reader Say All chord (Insert/SR + Down) routes through the
        // bounded epoch-fenced SayAllCursor.
        if key.is_down && key.modifiers.insert && key.key == okur_core::input::Key::DownArrow {
            let disp = self.start_say_all(app_epoch, None);
            self.metrics.keys_handled = self.metrics.keys_handled.saturating_add(1);
            return KeyCommandOutcome {
                disposition: disp,
                consumed: true,
            };
        }

        // Any explicit navigation/command cancels an active Say All cursor.
        if self.say_all.is_active() {
            self.say_all.cancel();
        }
        self.metrics.keys_handled = self.metrics.keys_handled.saturating_add(1);
        let action = self.engine.handle_key_event(key);
        let consumed = matches!(action, okur_core::input::KeyAction::Consume)
            && !self.lifecycle.input_safety().is_fail_open();
        let disposition = self.flush_engine_speech(
            SpeechKind::KeyboardFeedback,
            app_epoch,
            target_fingerprint,
            caret_witness,
            key.time_ms,
            &[],
            &[],
        );
        KeyCommandOutcome {
            disposition,
            consumed,
        }
    }

    /// Execute a verified, generation-stamped keyboard command through
    /// `ScreenReaderEngine`, routing every resulting announcement or silence
    /// interrupt through the single `MultilingualSpeechPipeline`.
    pub fn handle_key_command(
        &mut self,
        app_epoch: u64,
        target_generation: u64,
        target_fingerprint: u64,
        caret_witness: u64,
        key: &KeyEvent,
    ) -> EventDisposition {
        self.handle_key_command_with_decision(
            app_epoch,
            target_generation,
            target_fingerprint,
            caret_witness,
            key,
        )
        .disposition
    }

    /// Start bounded, interruptible Say All over the active virtual buffer
    /// (from the current cursor line forward) or provided ordinary lines.
    pub fn start_say_all(
        &mut self,
        app_epoch: u64,
        explicit_lines: Option<Vec<String>>,
    ) -> EventDisposition {
        self.sync_app_epoch();
        let Some(att) = self.active_attachment().cloned() else {
            return EventDisposition::DroppedInactiveState;
        };
        if app_epoch != att.app_epoch {
            return EventDisposition::DroppedStaleEpoch;
        }
        let lines: Vec<String> = match explicit_lines {
            Some(l) => l,
            None => {
                let offset = self.engine.cursor.offset;
                let start_idx = self
                    .engine
                    .cursor
                    .buffer
                    .lines
                    .partition_point(|l| l.end_offset < offset);
                let total = self.engine.cursor.buffer.lines.len();
                (start_idx..total)
                    .filter_map(|i| self.engine.cursor.line_text(i))
                    .filter(|t| !t.trim().is_empty())
                    .collect()
            }
        };
        if lines.is_empty() {
            return self.announce_unsupported_guidance("No text available to read continuously.");
        }
        let _ = self.lifecycle.speech_mut().cancel_all();
        let doc_epoch = self.lifecycle.gate().document_epoch();
        let out_epoch = self.lifecycle.gate().output_epoch();
        self.say_all.start(app_epoch, doc_epoch, out_epoch, lines);
        self.advance_say_all_next(true)
    }

    fn advance_say_all_next(&mut self, interrupt: bool) -> EventDisposition {
        let Some(att) = self.active_attachment().cloned() else {
            self.say_all.cancel();
            return EventDisposition::DroppedInactiveState;
        };
        let doc_epoch = self.lifecycle.gate().document_epoch();
        let out_epoch = self.lifecycle.gate().output_epoch();
        let Some(line) = self
            .say_all
            .next_line_if_current(att.app_epoch, doc_epoch, out_epoch)
        else {
            return EventDisposition::ProcessedMetadataOnly;
        };
        match self.lifecycle.speech_mut().enqueue(
            SpeechKind::SayAll,
            Admission::Ordinary,
            &line,
            &[],
            &[],
            None,
            interrupt,
        ) {
            Ok(receipt) => {
                // Keep SayAllCursor aligned with the output epoch created by interrupt.
                self.say_all.output_epoch = receipt.output_epoch;
                EventDisposition::ProcessedSpoken
            }
            Err(_) => {
                self.say_all.cancel();
                EventDisposition::SpeechFaulted
            }
        }
    }

    /// Deliver a native speech callback through the single speech owner and,
    /// ONLY if the completed utterance matches the live Say All cursor epochs,
    /// enqueue the next bounded Say All line.
    pub fn on_speech_callback(&mut self, cb: NativeCallback) -> CallbackOutcome {
        let outcome = self.lifecycle.on_speech_callback(cb);
        if outcome == CallbackOutcome::UtteranceCompleted && self.say_all.is_active() {
            let _ = self.advance_say_all_next(false);
        } else if outcome == CallbackOutcome::UtteranceFaulted && self.say_all.is_active() {
            self.say_all.cancel();
        }
        outcome
    }

    /// Emit concise, accessible guidance for an unsupported command or surface
    /// instead of silently failing (never reading protected content).
    pub fn announce_unsupported_guidance(&mut self, message: &str) -> EventDisposition {
        if self.active_attachment().is_none() {
            return EventDisposition::DroppedInactiveState;
        }
        self.metrics.unsupported_guidance_spoken =
            self.metrics.unsupported_guidance_spoken.saturating_add(1);
        match self.lifecycle.speech_mut().enqueue(
            SpeechKind::Ordinary,
            Admission::Ordinary,
            message,
            &[],
            &[],
            None,
            true,
        ) {
            Ok(_) => EventDisposition::ProcessedSpoken,
            Err(_) => EventDisposition::SpeechFaulted,
        }
    }

    /// Reload canonical `VoiceSettings` live: cancels active Say All and speech,
    /// bumps profile generation, and invalidates stale callbacks cleanly.
    pub fn reload_settings(
        &mut self,
        settings: VoiceSettings,
    ) -> Result<Vec<VoiceFallbackNotice>, LifecycleError> {
        self.say_all.cancel();
        self.lifecycle.reload_profile(settings)
    }

    pub fn suspend_speech(&mut self) -> Result<(), crate::speech::multilingual::PipelineError> {
        self.say_all.cancel();
        self.lifecycle.speech_mut().suspend()
    }

    pub fn resume_speech(&mut self) -> Result<(), crate::speech::multilingual::PipelineError> {
        self.lifecycle.speech_mut().resume()
    }

    pub fn on_audio_device_change(
        &mut self,
    ) -> Result<(), crate::speech::multilingual::PipelineError> {
        self.say_all.cancel();
        self.lifecycle.speech_mut().on_audio_device_change()
    }

    pub fn recover_speech(&mut self) -> Result<(), crate::speech::multilingual::PipelineError> {
        self.say_all.cancel();
        self.lifecycle.speech_mut().recover_sink()
    }

    pub fn stop_normal(&mut self) -> Result<(), LifecycleError> {
        self.clear_reading_context();
        self.lifecycle.stop_normal()
    }

    pub fn emergency_retire(&mut self, reason: EmergencyReason) {
        self.clear_reading_context();
        self.lifecycle.emergency_retire(reason);
    }

    #[allow(clippy::too_many_arguments)]
    fn flush_engine_speech(
        &mut self,
        kind: SpeechKind,
        app_epoch: u64,
        target_fingerprint: u64,
        caret_witness: u64,
        timestamp_ms: u64,
        hints: &[Hint],
        literals: &[Literal],
    ) -> EventDisposition {
        let (stop, drops) = self.bridge.drain_into(&mut self.flush_buf);
        self.metrics.engine_bridge_overflows = drops;
        if stop {
            let _ = self.lifecycle.speech_mut().cancel_all();
        }
        if self.flush_buf.is_empty() {
            return EventDisposition::ProcessedMetadataOnly;
        }
        let mut spoke_any = false;
        let mut faulted = false;
        let mut pending = std::mem::take(&mut self.flush_buf);
        for item in &pending {
            if item.text.trim().is_empty() {
                continue;
            }
            if self.semantic_dedup.is_duplicate(
                app_epoch,
                target_fingerprint,
                caret_witness,
                &item.text,
                timestamp_ms,
            ) {
                self.metrics.semantic_duplicates_suppressed = self
                    .metrics
                    .semantic_duplicates_suppressed
                    .saturating_add(1);
                continue;
            }
            match self.lifecycle.speech_mut().enqueue(
                kind,
                Admission::Ordinary,
                &item.text,
                hints,
                literals,
                None,
                item.interrupt,
            ) {
                Ok(_) => spoke_any = true,
                Err(_) => {
                    faulted = true;
                    break;
                }
            }
        }
        pending.clear();
        self.flush_buf = pending;
        if faulted {
            EventDisposition::SpeechFaulted
        } else if spoke_any {
            EventDisposition::ProcessedSpoken
        } else {
            EventDisposition::Deduplicated
        }
    }
}

/// Convenience helper for building an owned metadata-only upstream `xa11y` event.
pub fn upstream_metadata_event(
    att: &AppAttachment,
    source_seq: u64,
    timestamp_ms: u64,
    kind: LifecycleEventKind,
    target_fingerprint: u64,
) -> IncomingAppEvent {
    IncomingAppEvent {
        source: EventSource::UpstreamXa11y,
        privacy_class: EventPrivacyClass::MetadataInvalidation,
        admission: Admission::Ordinary,
        app: att.app.clone(),
        app_epoch: att.app_epoch,
        subscription_id: att.subscription_id,
        source_seq,
        timestamp_ms,
        kind,
        target_fingerprint,
        content_fingerprint: target_fingerprint,
        announcement: None,
        interrupt: false,
    }
}
