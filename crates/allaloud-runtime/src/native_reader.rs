//! Unified native reader runtime uniting ONE session owner
//! (`DailySessionLifecycle`), ONE semantic reading engine
//! (`allaloud_core::ScreenReaderEngine`), and ONE multilingual speech owner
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

use allaloud_core::aom::{AomNode, Role};
use allaloud_core::clock::{say_date, say_time, Clock, FixedClock};
#[cfg(test)]
use allaloud_core::clock::{LocalDateTime, LocaleFormats};
#[cfg(test)]
use allaloud_core::event::Politeness;
use allaloud_core::event::{
    AccessibilityEvent, FocusEvent, LiveRegionEvent, MenuEvent, TextContext,
};
use allaloud_core::input::KeyEvent;
use allaloud_core::settings::multilingual::Mode as ConfigMode;
use allaloud_core::settings::{Settings, TypingEcho, VoiceSettings};
use allaloud_core::speech::SpeechOutput;
use allaloud_core::{ScreenReaderEngine, VirtualBuffer, VirtualCursor};
use allaloud_ui_model::{FromUi, ToUi};

use crate::document_sync::{
    CausalLiveRegionTracker, CursorAnchor, DocumentIdentity, DocumentSyncTracker, FallbackReason,
    FullSyncAction, LiveRegionCausality, LiveRegionDecision, ModalDialogDescriptor,
    ModalDialogStack, ModalTransition, SubtreePatchOutcome,
};
use crate::l10n::{ClipboardAction, UiLocale};
use crate::web_dialogs::{ElementCategory, WebToolAction, WebToolDialogHost};

use crate::lifecycle::{
    AppAttachment, AppIdentity, DailyLifecyclePolicy, DailySessionLifecycle, EmergencyReason,
    EventDisposition, EventPrivacyClass, EventSource, ForegroundDiscoveryPort, IncomingAppEvent,
    InputSafetyPort, LifecycleError, LifecycleEventKind, LifecycleState, PerAppSubscriptionPort,
    SessionOwnerRegistry, SuspendReason,
};
use crate::object_review::{ObjectReviewCursor, ObjectReviewPort, ReviewMove};
use crate::speech::multilingual::{
    Admission, CallbackOutcome, Hint, Literal, MultilingualSpeechPipeline, NativeCallback,
    NativeSpeechSink, PipelineError, SinkError, SpeechKind, VoiceFallbackNotice,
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

/// Maximum completed Say All lines retained for backward skipping.
const MAX_SAY_ALL_HISTORY: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SayAllEntry {
    pub text: String,
    pub buffer_offset: Option<usize>,
    pub line_index: Option<usize>,
}

/// The cursor references the already admitted document or native text. Explicit
/// lines transfer ownership to the cursor, rather than cloning into a queue.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum SayAllSource {
    #[default]
    None,
    Virtual {
        next: usize,
        end: usize,
    },
    Native {
        next_byte: usize,
        next_line: usize,
    },
    Explicit {
        lines: Vec<String>,
        next: usize,
    },
}

impl SayAllSource {
    fn remaining(&self) -> usize {
        match self {
            Self::Virtual { next, end } => end.saturating_sub(*next),
            Self::Explicit { lines, next } => lines.len().saturating_sub(*next),
            // Native text is scanned lazily; no eagerly built line index.
            Self::Native { .. } | Self::None => 0,
        }
    }

    fn next_entry(
        &mut self,
        cursor: &VirtualCursor,
        native: Option<&TextContext>,
    ) -> Option<SayAllEntry> {
        loop {
            let entry = match self {
                Self::None => return None,
                Self::Virtual { next, end } => {
                    if *next >= *end {
                        return None;
                    }
                    let i = *next;
                    *next += 1;
                    let line = cursor.buffer.lines.get(i)?;
                    SayAllEntry {
                        text: cursor.line_text(i)?,
                        buffer_offset: Some(line.start_offset),
                        line_index: Some(i),
                    }
                }
                Self::Native {
                    next_byte,
                    next_line,
                } => {
                    let (text, end) = native_line(&native?.text, *next_byte)?;
                    let i = *next_line;
                    *next_byte = end;
                    *next_line += 1;
                    SayAllEntry {
                        text: text.to_owned(),
                        buffer_offset: None,
                        line_index: Some(i),
                    }
                }
                Self::Explicit { lines, next } => {
                    let i = *next;
                    let text = lines.get(i)?.clone();
                    *next += 1;
                    SayAllEntry {
                        text,
                        buffer_offset: None,
                        line_index: Some(i),
                    }
                }
            };
            if !entry.text.trim().is_empty() {
                return Some(entry);
            }
        }
    }
}

/// One active source, one current line, and a bounded backward replay window.
/// Source revision and utterance identity are checked before advancing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SayAllCursor {
    active: bool,
    paused: bool,
    app_epoch: u64,
    document_epoch: u64,
    doc_revision: u64,
    source_revision: u64,
    output_epoch: u64,
    utterance_id: Option<u64>,
    current: Option<SayAllEntry>,
    history: VecDeque<SayAllEntry>,
    replay: VecDeque<SayAllEntry>,
    source: SayAllSource,
    lines_spoken: u64,
    lines_cancelled: u64,
}

impl SayAllCursor {
    pub fn is_active(&self) -> bool {
        self.active
    }
    pub fn is_paused(&self) -> bool {
        self.paused
    }
    /// Compatibility: streaming no longer silently truncates at a line cap.
    pub fn was_truncated(&self) -> bool {
        false
    }
    pub fn current_entry(&self) -> Option<&SayAllEntry> {
        self.current.as_ref()
    }
    /// Known remaining entries. Virtual counts include blank slots; native
    /// streams do not pre-scan their text to compute a total.
    pub fn remaining(&self) -> usize {
        self.replay.len().saturating_add(self.source.remaining())
    }
    pub fn lines_spoken(&self) -> u64 {
        self.lines_spoken
    }
    pub fn lines_cancelled(&self) -> u64 {
        self.lines_cancelled
    }

    fn next_entry(
        &mut self,
        cursor: &VirtualCursor,
        native: Option<&TextContext>,
    ) -> Option<SayAllEntry> {
        let next = self
            .replay
            .pop_front()
            .or_else(|| self.source.next_entry(cursor, native));
        if let Some(entry) = next {
            if let Some(prev) = self.current.replace(entry.clone()) {
                if self.history.len() >= MAX_SAY_ALL_HISTORY {
                    self.history.pop_front();
                }
                self.history.push_back(prev);
            }
            self.lines_spoken = self.lines_spoken.saturating_add(1);
            self.paused = false;
            Some(entry)
        } else {
            self.finish();
            None
        }
    }

    fn previous_entry(&mut self) -> Option<SayAllEntry> {
        let prev = self.history.pop_back()?;
        if let Some(cur) = self.current.replace(prev.clone()) {
            self.replay.push_front(cur);
        }
        self.paused = false;
        Some(prev)
    }

    fn finish(&mut self) {
        self.current = None;
        self.history.clear();
        self.replay.clear();
        self.source = SayAllSource::None;
        self.active = false;
        self.paused = false;
        self.utterance_id = None;
    }
    fn cancel(&mut self) {
        self.lines_cancelled = self.lines_cancelled.saturating_add(self.remaining() as u64);
        self.finish();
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

/// Outcome of attempting to synchronize the virtual cursor to a verified
/// non-protected native focus change. Ambiguous or stale identities refuse
/// rather than jumping arbitrarily.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorSyncOutcome {
    Synced { node_id: usize, offset: usize },
    NotInWebDocument,
    StaleEpochOrDocument,
    ProtectedRefused,
    AmbiguousIdentity { matches: usize },
    NotFound,
}

/// Summary of the current non-protected virtual-buffer node so native adapters
/// can focus or semantically activate it without re-walking the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VirtualNodeInfo {
    pub role: Role,
    pub name: Option<String>,
    pub macos_element_hash: Option<String>,
    pub runtime_id: Option<String>,
}

/// Content-free runtime metrics combining lifecycle, semantic engine, Say All,
/// and speech-owner outcomes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NativeRuntimeMetrics {
    pub focus_events_handled: u64,
    pub documents_loaded: u64,
    pub keys_handled: u64,
    pub object_reviews_handled: u64,
    pub live_regions_spoken: u64,
    pub live_regions_deduplicated: u64,
    pub web_dialog_transitions: u64,
    pub interrupts_handled: u64,
    pub speech_recoveries: u64,
    pub semantic_duplicates_suppressed: u64,
    pub unsupported_guidance_spoken: u64,
    pub protected_refusals: u64,
    pub stale_inputs_rejected: u64,
    pub engine_bridge_overflows: u64,
    pub audio_device_changes_handled: u64,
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
    review_cursor: ObjectReviewCursor,
    semantic_dedup: SemanticDeduplicator,
    doc_sync: DocumentSyncTracker,
    live_regions: CausalLiveRegionTracker,
    modal_stack: ModalDialogStack,
    web_tools: WebToolDialogHost,
    pending_tool_ui: Vec<ToUi>,
    ui_locale_override: Option<UiLocale>,
    user_action_epoch: u64,
    last_app_epoch: u64,
    last_audio_device_epoch: u64,
    last_doc_hash: Option<u64>,
    last_native_text: Option<TextContext>,
    clock: Option<Box<dyn Clock>>,
    last_time_announce_ms: Option<u64>,
    reading_paused: bool,
    ime_composing: bool,
    ime_commit_pending: bool,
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
        engine.app_mode = allaloud_core::engine::AppMode::NativeControl;
        let initial_audio_epoch = lifecycle.speech().sink().device_epoch();
        Ok((
            Self {
                lifecycle,
                engine,
                bridge,
                flush_buf: Vec::with_capacity(8),
                say_all: SayAllCursor::default(),
                review_cursor: ObjectReviewCursor::default(),
                semantic_dedup: SemanticDeduplicator::default(),
                doc_sync: DocumentSyncTracker::default(),
                live_regions: CausalLiveRegionTracker::default(),
                modal_stack: ModalDialogStack::default(),
                web_tools: WebToolDialogHost::default(),
                pending_tool_ui: Vec::new(),
                ui_locale_override: None,
                user_action_epoch: 1,
                last_app_epoch: 0,
                last_audio_device_epoch: initial_audio_epoch,
                last_doc_hash: None,
                last_native_text: None,
                clock: None,
                last_time_announce_ms: None,
                reading_paused: false,
                ime_composing: false,
                ime_commit_pending: false,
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

    pub fn review_cursor(&self) -> &ObjectReviewCursor {
        &self.review_cursor
    }

    pub fn document_sync(&self) -> &DocumentSyncTracker {
        &self.doc_sync
    }

    pub fn modal_dialog_stack(&self) -> &ModalDialogStack {
        &self.modal_stack
    }

    pub fn web_tools(&self) -> &WebToolDialogHost {
        &self.web_tools
    }

    /// Active runtime localization derived from canonical `VoiceSettings`
    /// unless overridden explicitly via [`Self::set_ui_locale`].
    pub fn ui_locale(&self) -> UiLocale {
        self.ui_locale_override
            .unwrap_or_else(|| UiLocale::from_voice_settings(self.lifecycle.speech().settings()))
    }

    pub fn set_ui_locale(&mut self, locale: Option<UiLocale>) {
        self.ui_locale_override = locale;
    }

    /// Drain pending UI messages (such as automatic tool-dialog closes emitted
    /// on app switch, document switch, or Emergency Stop) for the native UI host.
    pub fn drain_tool_ui_messages(&mut self) -> Vec<ToUi> {
        std::mem::take(&mut self.pending_tool_ui)
    }

    /// Clear cached native text, caret, and selection across both runtime and
    /// semantic engine without tearing down virtual-buffer state. Called before
    /// text-reading chords whenever a fresh native observation fails, shifts
    /// focus, or yields `text == None`.
    pub fn clear_stale_native_text(&mut self) {
        if matches!(self.say_all.source, SayAllSource::Native { .. }) {
            self.say_all.cancel();
            let _ = self.lifecycle.speech_mut().cancel_all();
        }
        self.last_native_text = None;
        self.engine.clear_cached_text();
    }

    /// Retire an unavailable or exited native document without reusing its
    /// virtual cursor for an unrelated editor. Native focus text remains owned
    /// by the freshly admitted focus event.
    pub fn invalidate_native_document(&mut self) {
        if self.say_all.is_active() {
            self.say_all.cancel();
            let _ = self.lifecycle.speech_mut().cancel_all();
        }
        self.doc_sync.invalidate();
        self.last_doc_hash = None;
        self.modal_stack.clear();
        self.live_regions.clear();
        self.pending_tool_ui.extend(self.web_tools.close_active());
        self.engine.cursor =
            VirtualCursor::new(VirtualBuffer::from_aom(&AomNode::new(0, Role::Document)));
        self.engine.app_mode = allaloud_core::engine::AppMode::NativeControl;
        self.engine.forms_mode = false;
    }

    /// Check an admitted editor snapshot without retaining a second document.
    pub fn native_text_changed(&self, context: &TextContext) -> bool {
        self.last_native_text.as_ref().is_none_or(|old| {
            old.text != context.text
                || old.caret != context.caret
                || old.selection != context.selection
        })
    }

    /// Whether reading is currently paused (keyboard interception fail-open,
    /// announcements silenced, session still alive for instant resume).
    pub fn is_paused(&self) -> bool {
        self.reading_paused
    }

    /// Toggle reading pause/resume without tearing down the active session.
    ///
    /// Pausing immediately stops active speech and Say All, revokes keyboard
    /// interception to fail-open, and speaks a localized pause cue. Resuming
    /// restores reading and speaks a localized resume cue. Returns the new
    /// paused state (`true` = paused, `false` = active).
    pub fn toggle_pause_reading(&mut self) -> bool {
        self.sync_app_epoch();
        if self.reading_paused {
            self.reading_paused = false;
            self.ime_composing = false;
            let msg = self.ui_locale().resumed();
            let _ = self.enqueue_with_recovery(SpeechKind::Ordinary, msg, &[], &[], true);
            false
        } else {
            self.reading_paused = true;
            self.ime_composing = false;
            self.say_all.cancel();
            self.lifecycle.input_safety_mut().revoke_focus_fail_open();
            let _ = self.lifecycle.speech_mut().cancel_all();
            let msg = self.ui_locale().paused();
            let _ = self.enqueue_with_recovery(SpeechKind::Ordinary, msg, &[], &[], true);
            true
        }
    }

    /// Record whether the focused editable control is currently inside an
    /// active IME composition session (e.g. macOS `AXMarkedTextRange`).
    /// While `true`, intermediate pre-edit text diffs are cached silently
    /// instead of emitting garbled speech.
    pub fn set_ime_composing(&mut self, composing: bool) {
        if self.ime_composing && !composing {
            self.ime_commit_pending = true;
        }
        self.ime_composing = composing;
    }

    /// Whether an active IME composition is currently suppressing pre-edit echo.
    pub fn is_ime_composing(&self) -> bool {
        self.ime_composing
    }

    /// Announce an ordinary pass-through clipboard/edit shortcut (`Copy`,
    /// `Cut`, `Paste`, `SelectAll`, `Undo`) without ever reading clipboard
    /// contents. Strictly silent on protected/password controls or when paused.
    pub fn announce_clipboard_action(
        &mut self,
        action: ClipboardAction,
        admission: Admission,
    ) -> EventDisposition {
        self.sync_app_epoch();
        if self.reading_paused {
            return EventDisposition::DroppedInactiveState;
        }
        if admission != Admission::Ordinary {
            self.metrics.protected_refusals = self.metrics.protected_refusals.saturating_add(1);
            return EventDisposition::DroppedProtected;
        }
        if self.active_attachment().is_none() {
            return EventDisposition::DroppedInactiveState;
        }
        let cue = self.ui_locale().clipboard_action(action);
        self.enqueue_with_recovery(SpeechKind::KeyboardFeedback, cue, &[], &[], true)
    }

    /// Immediately fail closed when a live native observation detects a
    /// protected/password control or secure desktop: revokes focus authority,
    /// clears all cached text/context, cancels speech, and suspends lifecycle.
    pub fn on_protected_observation(&mut self) {
        self.metrics.protected_refusals = self.metrics.protected_refusals.saturating_add(1);
        self.ime_composing = false;
        self.lifecycle.input_safety_mut().revoke_focus_fail_open();
        self.clear_reading_context();
        let _ = self.lifecycle.speech_mut().cancel_all();
        self.lifecycle.suspend_with(SuspendReason::ProtectedFocus);
    }

    pub fn user_action_epoch(&self) -> u64 {
        self.user_action_epoch
    }

    /// Advance the causal user-action epoch (called on explicit user key
    /// presses, semantic activations, or deliberate focus changes so equal-text
    /// live-region alerts caused by a new user action are never dropped).
    pub fn note_user_action(&mut self) -> u64 {
        self.user_action_epoch = self.user_action_epoch.saturating_add(1);
        self.user_action_epoch
    }

    pub fn runtime_metrics(&self) -> &NativeRuntimeMetrics {
        &self.metrics
    }

    /// Immediately interrupt active speech AND cancel any running Say All
    /// without altering keyboard pass-through state.
    pub fn interrupt_speech(&mut self) -> EventDisposition {
        self.say_all.cancel();
        self.metrics.interrupts_handled = self.metrics.interrupts_handled.saturating_add(1);
        match self.lifecycle.speech_mut().cancel_all() {
            Ok(()) => EventDisposition::ProcessedMetadataOnly,
            Err(_) => EventDisposition::SpeechFaulted,
        }
    }

    /// Whether the runtime is currently navigating a loaded web document in
    /// virtual browse mode (single-key quick navigation admitted).
    pub fn is_web_browse_mode(&self) -> bool {
        self.engine.app_mode == allaloud_core::engine::AppMode::VirtualBuffer
            && !self.engine.forms_mode
    }

    /// Whether the runtime is currently inside a web form control (Forms mode:
    /// all ordinary typing passes through to the browser).
    pub fn is_web_forms_mode(&self) -> bool {
        self.engine.app_mode == allaloud_core::engine::AppMode::VirtualBuffer
            && self.engine.forms_mode
    }

    /// Explicitly switch between web Browse mode and Forms mode when a web
    /// document is loaded, announcing the transition concisely.
    pub fn set_web_forms_mode(&mut self, forms: bool) -> EventDisposition {
        if self.engine.app_mode != allaloud_core::engine::AppMode::VirtualBuffer {
            return EventDisposition::ProcessedMetadataOnly;
        }
        if self.engine.forms_mode == forms {
            return EventDisposition::ProcessedMetadataOnly;
        }
        self.say_all.cancel();
        self.engine.forms_mode = forms;
        self.engine.cursor.forms_mode_active = forms;
        let locale = self.ui_locale();
        let cue = if forms {
            locale.forms_mode()
        } else {
            locale.virtual_cursor()
        };
        self.enqueue_with_recovery(SpeechKind::KeyboardFeedback, cue, &[], &[], true)
    }

    /// Manually toggle between web Browse mode and Forms mode (`Insert+Z` /
    /// `Ctrl+Shift+Cmd+Z`) when inside a browser document.
    pub fn toggle_web_browse_mode(&mut self) -> EventDisposition {
        if self.engine.app_mode != allaloud_core::engine::AppMode::VirtualBuffer {
            let msg = self.ui_locale().not_in_web_document();
            return self.announce_unsupported_guidance(msg);
        }
        let next_forms = !self.engine.forms_mode;
        self.set_web_forms_mode(next_forms)
    }

    /// Attach a platform-native local wall clock for Say Time / Say Date.
    pub fn set_clock(&mut self, clock: Box<dyn Clock>) {
        self.clock = Some(clock);
    }

    /// Synchronize the active web `VirtualCursor` to a verified non-protected
    /// native focus change, strictly checking `app_epoch`, optional
    /// `expected_doc_revision`, modal dialog scope, privacy, and unambiguous
    /// cardinality (`matches == 1`). Refuses colliding AX element hashes or
    /// duplicate `(role, name)` controls rather than jumping arbitrarily, and
    /// keeps both `cursor.offset` and `cursor.current_node_id` coherent.
    #[allow(clippy::too_many_arguments)]
    pub fn sync_virtual_cursor_verified(
        &mut self,
        app_epoch: u64,
        expected_doc_revision: Option<u64>,
        dom_id: Option<&str>,
        macos_element_hash: Option<u64>,
        runtime_id: Option<&str>,
        role: &Role,
        name: Option<&str>,
    ) -> CursorSyncOutcome {
        if self.engine.app_mode != allaloud_core::engine::AppMode::VirtualBuffer {
            return CursorSyncOutcome::NotInWebDocument;
        }
        self.sync_app_epoch();
        let Some(att) = self.active_attachment() else {
            return CursorSyncOutcome::StaleEpochOrDocument;
        };
        if att.app_epoch != app_epoch {
            return CursorSyncOutcome::StaleEpochOrDocument;
        }
        if let Some(want_rev) = expected_doc_revision {
            if self.doc_sync.doc_revision() != want_rev {
                return CursorSyncOutcome::StaleEpochOrDocument;
            }
        }

        let is_protected = |n: &AomNode| {
            n.attributes.get("password").is_some_and(|v| v == "true")
                || n.attributes
                    .get("content_denied")
                    .is_some_and(|v| v == "true")
        };
        let modal_range = self.engine.cursor.active_modal_range();
        let in_scope = |node_id: usize| -> Option<usize> {
            let off = self.engine.cursor.buffer.start_of(node_id)?;
            match modal_range {
                Some((start, end)) if off < start || off > end => None,
                _ => Some(off),
            }
        };

        enum MatchCheck {
            None,
            Protected,
            Unique { node_id: usize, offset: usize },
            Ambiguous { count: usize },
        }

        let evaluate = |predicate: &dyn Fn(&AomNode) -> bool| -> MatchCheck {
            let mut count = 0usize;
            let mut first: Option<(usize, usize)> = None;
            for node in self.engine.cursor.buffer.nodes() {
                if !predicate(node) {
                    continue;
                }
                if is_protected(node) {
                    return MatchCheck::Protected;
                }
                let Some(off) = in_scope(node.id) else {
                    continue;
                };
                count = count.saturating_add(1);
                if first.is_none() {
                    first = Some((node.id, off));
                }
            }
            match (count, first) {
                (0, _) => MatchCheck::None,
                (1, Some((node_id, offset))) => MatchCheck::Unique { node_id, offset },
                (n, _) => MatchCheck::Ambiguous { count: n },
            }
        };

        // Priority 1: stable DOM ID.
        if let Some(want_dom) = dom_id.map(str::trim).filter(|s| !s.is_empty()) {
            match evaluate(&|n| {
                n.attributes
                    .get("dom_id")
                    .or_else(|| n.attributes.get("id"))
                    .is_some_and(|v| v == want_dom)
            }) {
                MatchCheck::Unique { node_id, offset } => {
                    self.engine.cursor.offset = offset;
                    self.engine.cursor.current_node_id = Some(node_id);
                    return CursorSyncOutcome::Synced { node_id, offset };
                }
                MatchCheck::Protected => return CursorSyncOutcome::ProtectedRefused,
                MatchCheck::Ambiguous { count } => {
                    return CursorSyncOutcome::AmbiguousIdentity { matches: count };
                }
                MatchCheck::None => {}
            }
        }

        // Priority 2: macOS AX element hash (reject hash collisions cleanly!).
        if let Some(hash) = macos_element_hash.filter(|&h| h != 0) {
            let needle = hash.to_string();
            match evaluate(&|n| {
                n.attributes
                    .get("macos_element_hash")
                    .is_some_and(|v| v == &needle)
            }) {
                MatchCheck::Unique { node_id, offset } => {
                    self.engine.cursor.offset = offset;
                    self.engine.cursor.current_node_id = Some(node_id);
                    return CursorSyncOutcome::Synced { node_id, offset };
                }
                MatchCheck::Protected => return CursorSyncOutcome::ProtectedRefused,
                MatchCheck::Ambiguous { count } => {
                    return CursorSyncOutcome::AmbiguousIdentity { matches: count };
                }
                MatchCheck::None => {}
            }
        }

        // Priority 3: UIA / AT-SPI runtime ID.
        if let Some(rid) = runtime_id.map(str::trim).filter(|s| !s.is_empty()) {
            match evaluate(&|n| {
                n.attributes
                    .get("uia_runtime_id")
                    .or_else(|| n.attributes.get("runtime_id"))
                    .is_some_and(|v| v == rid)
            }) {
                MatchCheck::Unique { node_id, offset } => {
                    self.engine.cursor.offset = offset;
                    self.engine.cursor.current_node_id = Some(node_id);
                    return CursorSyncOutcome::Synced { node_id, offset };
                }
                MatchCheck::Protected => return CursorSyncOutcome::ProtectedRefused,
                MatchCheck::Ambiguous { count } => {
                    return CursorSyncOutcome::AmbiguousIdentity { matches: count };
                }
                MatchCheck::None => {}
            }
        }

        // Priority 4: unique (role discriminant, name) fallback ONLY when unambiguous.
        // Using role discriminant ensures a focus event's `Role::Link { href: None }`
        // matches virtual-buffer `Role::Link { href: Some(...) }` nodes accurately.
        if let Some(trimmed) = name.map(str::trim).filter(|s| !s.is_empty()) {
            let want_disc = std::mem::discriminant(role);
            match evaluate(&|n| {
                std::mem::discriminant(&n.role) == want_disc
                    && n.name.as_deref().map(str::trim) == Some(trimmed)
            }) {
                MatchCheck::Unique { node_id, offset } => {
                    self.engine.cursor.offset = offset;
                    self.engine.cursor.current_node_id = Some(node_id);
                    return CursorSyncOutcome::Synced { node_id, offset };
                }
                MatchCheck::Protected => return CursorSyncOutcome::ProtectedRefused,
                MatchCheck::Ambiguous { count } => {
                    return CursorSyncOutcome::AmbiguousIdentity { matches: count };
                }
                MatchCheck::None => {}
            }
        }

        CursorSyncOutcome::NotFound
    }

    /// Synchronize the active web `VirtualCursor` to a verified non-protected
    /// native focus change (delegates to [`Self::sync_virtual_cursor_verified`]).
    pub fn sync_virtual_cursor_to_native_focus(
        &mut self,
        macos_element_hash: Option<u64>,
        runtime_id: Option<&str>,
        role: &Role,
        name: Option<&str>,
    ) -> bool {
        let Some(app_epoch) = self.active_attachment().map(|a| a.app_epoch) else {
            return false;
        };
        matches!(
            self.sync_virtual_cursor_verified(
                app_epoch,
                None,
                None,
                macos_element_hash,
                runtime_id,
                role,
                name,
            ),
            CursorSyncOutcome::Synced { .. }
        )
    }

    /// Adjust live speech rate by `delta_step` (on AllAloud's `-10..=10` scale),
    /// updating BOTH the default voice rate AND active multilingual per-language
    /// voice rates so the change immediately reaches the native speech sink in
    /// single-voice and multilingual Auto/MetadataOnly modes alike. Returns the
    /// updated `VoiceSettings` when changed so callers can sync settings/profile.
    pub fn adjust_speech_rate_with_settings(
        &mut self,
        delta_step: i32,
    ) -> (EventDisposition, Option<VoiceSettings>) {
        if self.active_attachment().is_none() {
            return (EventDisposition::DroppedInactiveState, None);
        }
        self.say_all.cancel();
        let locale = self.ui_locale();
        let mut voice = self.lifecycle.speech().settings().clone();
        let next_default = voice.rate.saturating_add(delta_step).clamp(-10, 10);
        let mut any_changed = next_default != voice.rate;
        voice.rate = next_default;

        let delta_i16 = i16::try_from(delta_step).unwrap_or(if delta_step > 0 { 10 } else { -10 });
        if let Some(ref mut ml) = voice.multilingual {
            if ml.mode != ConfigMode::Off {
                for slot in [
                    &mut ml.voices.english,
                    &mut ml.voices.hebrew,
                    &mut ml.voices.russian,
                ] {
                    if let Some(choice) = slot.as_mut() {
                        let next_lang = choice.rate.saturating_add(delta_i16).clamp(-10, 10);
                        if next_lang != choice.rate {
                            choice.rate = next_lang;
                            any_changed = true;
                        }
                    }
                }
            }
        }

        if !any_changed {
            let msg = if delta_step >= 0 {
                locale.rate_at_max()
            } else {
                locale.rate_at_min()
            };
            return (self.announce_session_status(msg), None);
        }

        if self.reload_settings(voice.clone()).is_err() {
            return (EventDisposition::SpeechFaulted, None);
        }
        let percent = (50 + voice.rate * 5).clamp(5, 100);
        let msg = locale.speech_rate_percent(percent);
        (self.announce_session_status(&msg), Some(voice))
    }

    /// Adjust live speech rate by `delta_step` (on AllAloud's `-10..=10` scale),
    /// reload the single speech pipeline immediately, and speak a concise
    /// confirmation without ending the session.
    pub fn adjust_speech_rate(&mut self, delta_step: i32) -> EventDisposition {
        self.adjust_speech_rate_with_settings(delta_step).0
    }

    /// Speak current local time on single press, or local long date when
    /// pressed a second time within 1,500 ms. Never silently labels UTC as
    /// local time when no native local clock is attached.
    pub fn announce_time_or_date(&mut self, now_ms: u64) -> EventDisposition {
        if self.active_attachment().is_none() {
            return EventDisposition::DroppedInactiveState;
        }
        self.say_all.cancel();
        let locale = self.ui_locale();
        let Some(ref clock) = self.clock else {
            return self.announce_session_status(locale.clock_unavailable());
        };
        let double_press = self
            .last_time_announce_ms
            .is_some_and(|prev| now_ms.saturating_sub(prev) <= 1_500);
        self.last_time_announce_ms = if double_press { None } else { Some(now_ms) };
        let spoken = match locale {
            UiLocale::En => {
                if double_press {
                    say_date(clock.as_ref(), false)
                } else {
                    say_time(clock.as_ref(), false)
                }
            }
            UiLocale::He | UiLocale::Ru => {
                let localized = FixedClock::new(clock.now(), locale.clock_formats());
                if double_press {
                    say_date(&localized, false)
                } else {
                    say_time(&localized, false)
                }
            }
        };
        self.announce_session_status(&spoken)
    }

    /// Speak a concise, non-sensitive structural summary of the active web
    /// document (title, headings, links, landmarks, form controls, tables).
    pub fn announce_page_summary(&mut self) -> EventDisposition {
        if self.active_attachment().is_none() {
            return EventDisposition::DroppedInactiveState;
        }
        let locale = self.ui_locale();
        if self.engine.app_mode != allaloud_core::engine::AppMode::VirtualBuffer {
            return self.announce_unsupported_guidance(locale.not_in_web_document());
        }
        self.say_all.cancel();
        let mut title: Option<String> = None;
        let mut headings = 0usize;
        let mut links = 0usize;
        let mut landmarks = 0usize;
        let mut controls = 0usize;
        let mut tables = 0usize;
        for node in self.engine.cursor.buffer.nodes() {
            if node.attributes.get("password").is_some_and(|v| v == "true") {
                controls = controls.saturating_add(1);
                continue;
            }
            match node.role {
                Role::Document if title.is_none() => {
                    title = node
                        .name
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned);
                }
                Role::Heading { .. } => headings = headings.saturating_add(1),
                Role::Link { .. } => links = links.saturating_add(1),
                Role::Landmark { .. } => landmarks = landmarks.saturating_add(1),
                Role::Edit
                | Role::CheckBox
                | Role::RadioButton
                | Role::ComboBox
                | Role::Button
                | Role::Slider => controls = controls.saturating_add(1),
                Role::Table => tables = tables.saturating_add(1),
                _ => {}
            }
        }
        let summary = locale.page_summary(
            title.as_deref(),
            headings,
            links,
            landmarks,
            controls,
            tables,
        );
        self.announce_session_status(&summary)
    }

    /// Open the shared accessible Elements List dialog bound to the current
    /// admitted web document, epoch, and modal scope.
    pub fn open_elements_list(
        &mut self,
        app_epoch: u64,
        initial_category: ElementCategory,
    ) -> (EventDisposition, Vec<ToUi>) {
        self.sync_app_epoch();
        let Some(att) = self.active_attachment().cloned() else {
            return (EventDisposition::DroppedInactiveState, Vec::new());
        };
        if app_epoch != att.app_epoch {
            return (EventDisposition::DroppedStaleEpoch, Vec::new());
        }
        let locale = self.ui_locale();
        if self.engine.app_mode != allaloud_core::engine::AppMode::VirtualBuffer {
            return (
                self.announce_unsupported_guidance(locale.not_in_web_document()),
                Vec::new(),
            );
        }
        self.say_all.cancel();
        let doc_identity = self.doc_sync.identity().cloned();
        let doc_rev = self.doc_sync.doc_revision();
        let out = self.web_tools.open_elements_list(
            att.app,
            att.app_epoch,
            doc_identity,
            doc_rev,
            &self.engine.cursor,
            initial_category,
            locale,
        );
        let disp = match out.spoken.as_deref() {
            Some(text) => self.enqueue_with_recovery(SpeechKind::Ordinary, text, &[], &[], true),
            None => EventDisposition::ProcessedMetadataOnly,
        };
        (disp, out.ui_messages)
    }

    /// Open the shared accessible Virtual Find in Page dialog bound to the
    /// active admitted web document, epoch, and modal scope.
    pub fn open_virtual_find(&mut self, app_epoch: u64) -> (EventDisposition, Vec<ToUi>) {
        self.sync_app_epoch();
        let Some(att) = self.active_attachment().cloned() else {
            return (EventDisposition::DroppedInactiveState, Vec::new());
        };
        if app_epoch != att.app_epoch {
            return (EventDisposition::DroppedStaleEpoch, Vec::new());
        }
        let locale = self.ui_locale();
        if self.engine.app_mode != allaloud_core::engine::AppMode::VirtualBuffer {
            return (
                self.announce_unsupported_guidance(locale.not_in_web_document()),
                Vec::new(),
            );
        }
        self.say_all.cancel();
        let doc_identity = self.doc_sync.identity().cloned();
        let doc_rev = self.doc_sync.doc_revision();
        let out = self.web_tools.open_virtual_find(
            att.app,
            att.app_epoch,
            doc_identity,
            doc_rev,
            &self.engine.cursor,
            locale,
        );
        let disp = match out.spoken.as_deref() {
            Some(text) => self.enqueue_with_recovery(SpeechKind::Ordinary, text, &[], &[], true),
            None => EventDisposition::ProcessedMetadataOnly,
        };
        (disp, out.ui_messages)
    }

    /// Run direct in-page Virtual Find Next (`forward = true`) or Find Previous
    /// (`forward = false`) over the admitted virtual document lines (zero AX/UIA calls).
    pub fn find_in_page(
        &mut self,
        app_epoch: u64,
        query: Option<&str>,
        case_sensitive: Option<bool>,
        forward: bool,
    ) -> EventDisposition {
        self.sync_app_epoch();
        let Some(att) = self.active_attachment() else {
            return EventDisposition::DroppedInactiveState;
        };
        if app_epoch != att.app_epoch {
            return EventDisposition::DroppedStaleEpoch;
        }
        let locale = self.ui_locale();
        if self.engine.app_mode != allaloud_core::engine::AppMode::VirtualBuffer {
            return self.announce_unsupported_guidance(locale.not_in_web_document());
        }
        self.say_all.cancel();
        let out = self.web_tools.find_in_page(
            &mut self.engine.cursor,
            query,
            case_sensitive,
            forward,
            locale,
        );
        match out.spoken.as_deref() {
            Some(text) => {
                self.enqueue_with_recovery(SpeechKind::KeyboardFeedback, text, &[], &[], true)
            }
            None => EventDisposition::ProcessedMetadataOnly,
        }
    }

    /// Route a `FromUi` event from an active web tool dialog (Elements List or
    /// Virtual Find) through the shared controller, speaking concise feedback
    /// and returning any `ToUi` updates plus requested native focus/activate action.
    pub fn handle_web_tool_ui_event(
        &mut self,
        event: &FromUi,
    ) -> Option<(EventDisposition, Vec<ToUi>, WebToolAction)> {
        self.sync_app_epoch();
        let att = self.active_attachment().cloned();
        let app_epoch = att.as_ref().map_or(0, |a| a.app_epoch);
        let doc_identity = self.doc_sync.identity().cloned();
        let doc_rev = self.doc_sync.doc_revision();
        let in_virtual = self.engine.app_mode == allaloud_core::engine::AppMode::VirtualBuffer;
        let out = self.web_tools.handle_ui_event(
            event,
            att.as_ref().map(|a| &a.app),
            app_epoch,
            doc_identity.as_ref(),
            doc_rev,
            in_virtual,
            &mut self.engine.cursor,
        )?;
        if matches!(out.action, WebToolAction::ActivateNative { .. }) {
            self.note_user_action();
        }
        let disp = match out.spoken.as_deref() {
            Some(text) => {
                self.enqueue_with_recovery(SpeechKind::KeyboardFeedback, text, &[], &[], true)
            }
            None => EventDisposition::ProcessedMetadataOnly,
        };
        Some((disp, out.ui_messages, out.action))
    }

    /// Return from web virtual-buffer mode to native control mode (for example
    /// when focus moves from a web page into the browser toolbar or menus).
    pub fn exit_web_document_mode(&mut self) {
        if self.engine.app_mode == allaloud_core::engine::AppMode::VirtualBuffer {
            self.say_all.cancel();
            self.engine.forms_mode = false;
            self.engine.cursor.forms_mode_active = false;
            self.engine.app_mode = allaloud_core::engine::AppMode::NativeControl;
            self.last_doc_hash = None;
            self.doc_sync.invalidate();
            self.live_regions.clear();
            self.modal_stack.clear();
            let closes = self.web_tools.close_active();
            self.pending_tool_ui.extend(closes);
        }
    }

    /// Inspect an attribute on the current non-protected virtual-buffer node
    /// (e.g. `"macos_element_hash"` or `"runtime_id"` for semantic activation).
    pub fn current_virtual_node_attr(&self, attr: &str) -> Option<String> {
        let node = self.engine.cursor.current_node()?;
        if node.attributes.get("password").is_some_and(|v| v == "true") {
            return None;
        }
        node.attributes.get(attr).cloned()
    }

    /// Return summary info for the current non-protected virtual-buffer node so
    /// native adapters can focus or activate it semantically.
    pub fn current_virtual_node_info(&self) -> Option<VirtualNodeInfo> {
        let node = self.engine.cursor.current_node()?;
        if node.attributes.get("password").is_some_and(|v| v == "true") {
            return None;
        }
        Some(VirtualNodeInfo {
            role: node.role.clone(),
            name: node.name.clone(),
            macos_element_hash: node.attributes.get("macos_element_hash").cloned(),
            runtime_id: node
                .attributes
                .get("uia_runtime_id")
                .or_else(|| node.attributes.get("runtime_id"))
                .cloned(),
        })
    }

    /// Enqueue ordinary speech with bounded single-retry provider recovery on
    /// transient sink failures so a crashed or restarted speech daemon recovers
    /// cleanly without hanging.
    fn enqueue_with_recovery(
        &mut self,
        kind: SpeechKind,
        text: &str,
        hints: &[Hint],
        literals: &[Literal],
        interrupt: bool,
    ) -> EventDisposition {
        if text.trim().is_empty() {
            return EventDisposition::ProcessedMetadataOnly;
        }
        match self.lifecycle.speech_mut().enqueue(
            kind,
            Admission::Ordinary,
            text,
            hints,
            literals,
            None,
            interrupt,
        ) {
            Ok(_) => EventDisposition::ProcessedSpoken,
            Err(PipelineError::Sink(SinkError::SubmitFailed | SinkError::Unavailable)) => {
                if self.recover_speech().is_ok() {
                    self.metrics.speech_recoveries =
                        self.metrics.speech_recoveries.saturating_add(1);
                    match self.lifecycle.speech_mut().enqueue(
                        kind,
                        Admission::Ordinary,
                        text,
                        hints,
                        literals,
                        None,
                        interrupt,
                    ) {
                        Ok(_) => EventDisposition::ProcessedSpoken,
                        Err(_) => EventDisposition::SpeechFaulted,
                    }
                } else {
                    EventDisposition::SpeechFaulted
                }
            }
            Err(_) => EventDisposition::SpeechFaulted,
        }
    }

    /// Update the active typing-echo policy on the single shared engine.
    pub fn set_typing_echo(&mut self, echo: TypingEcho) {
        self.engine.settings.typing_echo = echo;
    }

    /// Speak a concise session lifecycle status cue (e.g. `"AllAloud started"`
    /// or `"AllAloud stopped"`) through the single speech owner even before a
    /// foreground application has attached.
    pub fn announce_session_status(&mut self, message: &str) -> EventDisposition {
        if message.trim().is_empty() {
            return EventDisposition::ProcessedMetadataOnly;
        }
        if self.lifecycle.gate().is_retired() {
            return EventDisposition::DroppedInactiveState;
        }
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

    /// Poll global foreground discovery, permissions, secure-input state, and
    /// default audio-output device epochs. When the foreground app changes or
    /// suspends, clears stale engine state, invalidates Say All, and retires
    /// old virtual buffers immediately. When the OS audio output device changes
    /// mid-session, triggers bounded speech-output recovery automatically.
    pub fn poll_environment(&mut self) {
        self.lifecycle.poll_foreground_and_environment();
        self.sync_app_epoch();
        if matches!(
            self.lifecycle.state(),
            LifecycleState::Active { .. } | LifecycleState::Suspended { .. }
        ) {
            let current_dev = self.lifecycle.speech().sink().device_epoch();
            if current_dev != self.last_audio_device_epoch {
                self.last_audio_device_epoch = current_dev;
                self.metrics.audio_device_changes_handled =
                    self.metrics.audio_device_changes_handled.saturating_add(1);
                let _ = self.on_audio_device_change();
            }
        }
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
        self.review_cursor.invalidate();
        self.bridge.clear();
        self.semantic_dedup.clear();
        self.doc_sync.invalidate();
        self.live_regions.clear();
        self.modal_stack.clear();
        let closes = self.web_tools.close_active();
        self.pending_tool_ui.extend(closes);
        self.last_doc_hash = None;
        self.last_native_text = None;
        self.engine.clear_cached_text();
        self.engine.forms_mode = false;
        self.engine.app_mode = allaloud_core::engine::AppMode::NativeControl;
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
        if self.reading_paused {
            return EventDisposition::DroppedInactiveState;
        }
        self.ime_composing = false;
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
        self.review_cursor
            .on_window_context(app_epoch, event.window_title.as_deref());
        let _ = self.lifecycle.speech_mut().advance_source_revision();
        self.metrics.focus_events_handled = self.metrics.focus_events_handled.saturating_add(1);
        self.last_native_text = event.text.clone();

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

    /// Execute a shared, focus-independent object review command (`Parent`,
    /// `FirstChild`, `NextSibling`, `PrevSibling`, `NextObject`, `PrevObject`,
    /// `Current`, `SyncToFocus`, `Activate`) through `port`.
    pub fn handle_object_review(
        &mut self,
        app_epoch: u64,
        port: &mut impl ObjectReviewPort,
        cmd: ReviewMove,
    ) -> EventDisposition {
        self.sync_app_epoch();
        let Some(att) = self.active_attachment().cloned() else {
            self.metrics.stale_inputs_rejected =
                self.metrics.stale_inputs_rejected.saturating_add(1);
            return EventDisposition::DroppedInactiveState;
        };
        if app_epoch != att.app_epoch {
            self.metrics.stale_inputs_rejected =
                self.metrics.stale_inputs_rejected.saturating_add(1);
            return EventDisposition::DroppedStaleEpoch;
        }
        if self.say_all.is_active() {
            self.say_all.cancel();
            let _ = self.lifecycle.speech_mut().cancel_all();
        }
        if matches!(cmd, ReviewMove::Activate) {
            self.note_user_action();
        }
        self.metrics.object_reviews_handled = self.metrics.object_reviews_handled.saturating_add(1);
        let outcome = self.review_cursor.execute(&att.app, app_epoch, port, cmd);
        if outcome.protected_refused {
            self.metrics.protected_refusals = self.metrics.protected_refusals.saturating_add(1);
            self.lifecycle.input_safety_mut().revoke_focus_fail_open();
        }
        self.enqueue_with_recovery(
            SpeechKind::KeyboardFeedback,
            &outcome.announcement,
            &[],
            &[],
            true,
        )
    }

    /// Reconcile snapshot live-region keys so any region cleared to empty resets
    /// its snapshot memory and will announce cleanly if populated with equal text later.
    pub fn prune_cleared_live_regions(&mut self, active_nonempty_keys: &[String]) {
        self.live_regions
            .prune_cleared_snapshot_regions(active_nonempty_keys);
    }

    /// Handle a verified, pre-read-checked ARIA live-region announcement with
    /// explicit causal deduplication and politeness priority:
    /// - `SnapshotPoll` deduplicates unchanged DOM text across periodic polls.
    /// - `CausalEvent` preserves equal text from genuinely distinct causal events
    ///   (new user actions or outside the 80 ms OS double-fire burst window).
    /// - `Assertive` cancels Say All and interrupts lower-priority speech;
    ///   `Polite` queues cleanly behind active focus speech.
    #[allow(clippy::too_many_arguments)]
    pub fn handle_native_live_region_causal(
        &mut self,
        app: &AppIdentity,
        app_epoch: u64,
        subscription_id: u64,
        timestamp_ms: u64,
        admission: Admission,
        causality: LiveRegionCausality,
        live: LiveRegionEvent,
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
            return EventDisposition::DroppedProtected;
        }

        match self.live_regions.evaluate(&live, causality, timestamp_ms) {
            LiveRegionDecision::IgnoredEmptyOrOff => EventDisposition::ProcessedMetadataOnly,
            LiveRegionDecision::DeduplicatedSnapshot => {
                self.metrics.live_regions_deduplicated =
                    self.metrics.live_regions_deduplicated.saturating_add(1);
                self.doc_sync.metrics_mut().snapshot_live_regions_deduped = self
                    .doc_sync
                    .metrics()
                    .snapshot_live_regions_deduped
                    .saturating_add(1);
                EventDisposition::Deduplicated
            }
            LiveRegionDecision::DeduplicatedBurst => {
                self.metrics.live_regions_deduplicated =
                    self.metrics.live_regions_deduplicated.saturating_add(1);
                self.doc_sync.metrics_mut().burst_live_regions_deduped = self
                    .doc_sync
                    .metrics()
                    .burst_live_regions_deduped
                    .saturating_add(1);
                EventDisposition::Deduplicated
            }
            LiveRegionDecision::Emit {
                spoken_text,
                interrupt,
            } => {
                if interrupt && self.say_all.is_active() {
                    self.say_all.cancel();
                    let _ = self.lifecycle.speech_mut().cancel_all();
                }
                self.metrics.live_regions_spoken =
                    self.metrics.live_regions_spoken.saturating_add(1);
                self.doc_sync.metrics_mut().causal_live_regions_spoken = self
                    .doc_sync
                    .metrics()
                    .causal_live_regions_spoken
                    .saturating_add(1);
                self.enqueue_with_recovery(SpeechKind::Ordinary, &spoken_text, &[], &[], interrupt)
            }
        }
    }

    /// Handle a verified, pre-read-checked ARIA live-region announcement from a
    /// snapshot observation (deduplicates unchanged text across polls while
    /// preserving assertive/polite priority).
    #[allow(clippy::too_many_arguments)]
    pub fn handle_native_live_region(
        &mut self,
        app: &AppIdentity,
        app_epoch: u64,
        subscription_id: u64,
        timestamp_ms: u64,
        admission: Admission,
        live: LiveRegionEvent,
    ) -> EventDisposition {
        let rev = self.doc_sync.doc_revision();
        self.handle_native_live_region_causal(
            app,
            app_epoch,
            subscription_id,
            timestamp_ms,
            admission,
            LiveRegionCausality::SnapshotPoll { doc_revision: rev },
            live,
        )
    }

    /// Reconcile a nested stack of open non-protected modal dialogs (outermost
    /// to innermost), capturing return anchors on push and restoring saved
    /// anchors step-by-step on pop (`Dialog B -> Dialog A -> original trigger`).
    pub fn handle_web_dialog_stack(
        &mut self,
        app_epoch: u64,
        open_dialogs: &[ModalDialogDescriptor],
    ) -> EventDisposition {
        self.sync_app_epoch();
        let Some(att) = self.active_attachment().cloned() else {
            return EventDisposition::DroppedInactiveState;
        };
        if app_epoch != att.app_epoch {
            return EventDisposition::DroppedStaleEpoch;
        }
        let anchor = (self.engine.app_mode == allaloud_core::engine::AppMode::VirtualBuffer)
            .then(|| CursorAnchor::capture(&self.engine.cursor))
            .flatten();
        let transitions = self.modal_stack.reconcile(open_dialogs, anchor);
        if transitions.is_empty() {
            return EventDisposition::ProcessedMetadataOnly;
        }
        if self.say_all.is_active() {
            self.say_all.cancel();
            let _ = self.lifecycle.speech_mut().cancel_all();
        }
        self.review_cursor.invalidate();
        let mut last_disp = EventDisposition::ProcessedMetadataOnly;
        for (idx, tr) in transitions.into_iter().enumerate() {
            self.metrics.web_dialog_transitions =
                self.metrics.web_dialog_transitions.saturating_add(1);
            let msg = tr.announcement();
            match tr {
                ModalTransition::Entered { .. } => {
                    self.doc_sync.metrics_mut().modal_stack_pushes =
                        self.doc_sync.metrics().modal_stack_pushes.saturating_add(1);
                }
                ModalTransition::ExitedToParent { restore_anchor, .. }
                | ModalTransition::ExitedToPage { restore_anchor, .. } => {
                    self.doc_sync.metrics_mut().modal_stack_pops =
                        self.doc_sync.metrics().modal_stack_pops.saturating_add(1);
                    if let Some(a) = restore_anchor {
                        if self.engine.app_mode == allaloud_core::engine::AppMode::VirtualBuffer {
                            let out = a.restore(&mut self.engine.cursor);
                            self.doc_sync.record_anchor_outcome(out);
                        }
                    }
                }
            }
            last_disp = self.enqueue_with_recovery(SpeechKind::Ordinary, &msg, &[], &[], idx == 0);
        }
        last_disp
    }

    /// Announce a web modal dialog entry or exit concisely while keeping the
    /// bounded modal stack, review cursor, and Say All state coherent.
    pub fn handle_web_dialog_state(
        &mut self,
        app_epoch: u64,
        dialog_title: Option<&str>,
        entered: bool,
    ) -> EventDisposition {
        self.sync_app_epoch();
        let Some(att) = self.active_attachment().cloned() else {
            return EventDisposition::DroppedInactiveState;
        };
        if app_epoch != att.app_epoch {
            return EventDisposition::DroppedStaleEpoch;
        }
        if self.say_all.is_active() {
            self.say_all.cancel();
            let _ = self.lifecycle.speech_mut().cancel_all();
        }
        self.review_cursor.invalidate();
        self.metrics.web_dialog_transitions = self.metrics.web_dialog_transitions.saturating_add(1);
        let transition = if entered {
            let title = dialog_title
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .unwrap_or("")
                .to_owned();
            let anchor = (self.engine.app_mode == allaloud_core::engine::AppMode::VirtualBuffer)
                .then(|| CursorAnchor::capture(&self.engine.cursor))
                .flatten();
            let id = if title.is_empty() {
                format!("dlg-{}", self.modal_stack.depth() + 1)
            } else {
                title.clone()
            };
            self.doc_sync.metrics_mut().modal_stack_pushes =
                self.doc_sync.metrics().modal_stack_pushes.saturating_add(1);
            self.modal_stack
                .push(ModalDialogDescriptor::new(id, title.clone()), anchor)
                .unwrap_or(ModalTransition::Entered {
                    title,
                    depth: self.modal_stack.depth().max(1),
                })
        } else {
            self.doc_sync.metrics_mut().modal_stack_pops =
                self.doc_sync.metrics().modal_stack_pops.saturating_add(1);
            let popped = self.modal_stack.pop();
            if let Some(
                ModalTransition::ExitedToParent {
                    ref restore_anchor, ..
                }
                | ModalTransition::ExitedToPage {
                    ref restore_anchor, ..
                },
            ) = popped
            {
                if let Some(ref a) = restore_anchor {
                    if self.engine.app_mode == allaloud_core::engine::AppMode::VirtualBuffer {
                        let out = a.restore(&mut self.engine.cursor);
                        self.doc_sync.record_anchor_outcome(out);
                    }
                }
            }
            popped.unwrap_or(ModalTransition::ExitedToPage {
                closed_title: String::new(),
                restore_anchor: None,
            })
        };
        let msg = transition.announcement();
        self.enqueue_with_recovery(SpeechKind::Ordinary, &msg, &[], &[], true)
    }

    /// Handle a verified native menu-mode transition (menu bar open, popup menu
    /// open/close, leaving menus) through the shared `ScreenReaderEngine`.
    pub fn handle_native_menu_event(
        &mut self,
        app: &AppIdentity,
        app_epoch: u64,
        subscription_id: u64,
        timestamp_ms: u64,
        menu: MenuEvent,
    ) -> EventDisposition {
        self.sync_app_epoch();
        if self.reading_paused {
            return EventDisposition::DroppedInactiveState;
        }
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
        if self.say_all.is_active() {
            self.say_all.cancel();
            let _ = self.lifecycle.speech_mut().cancel_all();
        }
        self.engine
            .handle_accessibility_event(&AccessibilityEvent::Menu(menu));
        self.flush_engine_speech(
            SpeechKind::Ordinary,
            app_epoch,
            0,
            timestamp_ms,
            timestamp_ms,
            &[],
            &[],
        )
    }

    /// Handle a verified, pre-acquisition-checked `TextContext` update from the
    /// currently focused native text editor (e.g. macOS TextEdit or Windows
    /// Notepad). When `after_key` is true, routes through
    /// `AccessibilityEvent::TextContext` so `ScreenReaderEngine` pairs it with
    /// the pending edit key (character/word/line/selection/Backspace/Delete).
    /// When `after_key` is false (e.g. no keyboard tap permission or mouse/IME
    /// caret move), updates `FieldText` and synthesizes a concise passive diff
    /// announcement without ever logging or speaking protected text.
    #[allow(clippy::too_many_arguments)]
    pub fn handle_native_text_context(
        &mut self,
        app: &AppIdentity,
        app_epoch: u64,
        subscription_id: u64,
        target_fingerprint: u64,
        caret_witness: u64,
        timestamp_ms: u64,
        admission: Admission,
        context: TextContext,
        after_key: bool,
    ) -> EventDisposition {
        self.sync_app_epoch();
        if self.reading_paused {
            return EventDisposition::DroppedInactiveState;
        }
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

        if self.ime_composing {
            if self.say_all.is_active() {
                self.say_all.cancel();
                let _ = self.lifecycle.speech_mut().cancel_all();
            }
            self.engine
                .handle_accessibility_event(&AccessibilityEvent::FieldText(context));
            return EventDisposition::ProcessedMetadataOnly;
        }
        if self.say_all.is_active()
            && matches!(self.say_all.source, SayAllSource::Native { .. })
            && self
                .last_native_text
                .as_ref()
                .is_none_or(|old| old.text != context.text || old.caret != context.caret)
        {
            self.say_all.cancel();
            let _ = self.lifecycle.speech_mut().cancel_all();
        }
        let prev = self.last_native_text.replace(context.clone());
        if self.ime_commit_pending {
            self.ime_commit_pending = false;
            self.engine
                .handle_accessibility_event(&AccessibilityEvent::FieldText(context.clone()));
            let committed = match prev.as_ref() {
                Some(old) if context.text.starts_with(&old.text) => {
                    context.text.get(old.text.len()..).unwrap_or(&context.text)
                }
                _ => context.text.as_str(),
            }
            .trim();
            if !committed.is_empty() {
                return self.enqueue_with_recovery(
                    SpeechKind::KeyboardFeedback,
                    committed,
                    &[],
                    &[],
                    true,
                );
            }
            return EventDisposition::ProcessedMetadataOnly;
        }
        if after_key {
            self.engine
                .handle_accessibility_event(&AccessibilityEvent::TextContext(context.clone()));
            let disp = self.flush_engine_speech(
                SpeechKind::KeyboardFeedback,
                app_epoch,
                target_fingerprint,
                caret_witness,
                timestamp_ms,
                &[],
                &[],
            );
            if disp == EventDisposition::ProcessedSpoken {
                return disp;
            }
        } else {
            self.engine
                .handle_accessibility_event(&AccessibilityEvent::FieldText(context.clone()));
        }

        let Some(passive) = passive_text_diff_announcement(
            prev.as_ref(),
            &context,
            self.engine.settings.typing_echo,
            !after_key,
        ) else {
            return EventDisposition::ProcessedMetadataOnly;
        };
        if self.semantic_dedup.is_duplicate(
            app_epoch,
            target_fingerprint,
            caret_witness,
            &passive,
            timestamp_ms,
        ) {
            self.metrics.semantic_duplicates_suppressed = self
                .metrics
                .semantic_duplicates_suppressed
                .saturating_add(1);
            return EventDisposition::Deduplicated;
        }
        match self.lifecycle.speech_mut().enqueue(
            SpeechKind::KeyboardFeedback,
            Admission::Ordinary,
            &passive,
            &[],
            &[],
            None,
            true,
        ) {
            Ok(_) => EventDisposition::ProcessedSpoken,
            Err(_) => EventDisposition::SpeechFaulted,
        }
    }

    /// Load or synchronize a verified, password-redacted web or document AOM
    /// tree using stable [`DocumentIdentity`]. Same-document mutations preserve
    /// the user's virtual browse position (and Forms mode state) without
    /// re-announcing the page title from line 0; tab switches, URL changes,
    /// window switches, or explicit reloads invalidate stale modal/live state
    /// and start cleanly at the top.
    #[allow(clippy::too_many_arguments)]
    pub fn handle_document_tree_sync(
        &mut self,
        app: &AppIdentity,
        app_epoch: u64,
        identity: DocumentIdentity,
        doc_hash: u64,
        timestamp_ms: u64,
        root: &AomNode,
        announce_title: bool,
        force_reload: bool,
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

        let prev_anchor = (self.engine.app_mode == allaloud_core::engine::AppMode::VirtualBuffer)
            .then(|| CursorAnchor::capture(&self.engine.cursor))
            .flatten();
        let prev_forms_mode = self.engine.forms_mode;

        let action = self
            .doc_sync
            .sync_full_tree(identity, doc_hash, root, force_reload);
        let _ = timestamp_ms;
        match action {
            FullSyncAction::Unchanged => EventDisposition::Deduplicated,
            FullSyncAction::SameDocumentRebuild { .. } => {
                if self.say_all.is_active() {
                    self.say_all.cancel();
                    let _ = self.lifecycle.speech_mut().cancel_all();
                }
                let effective_root = self.doc_sync.cached_tree().unwrap_or(root);
                let mut new_cursor = VirtualCursor::new(VirtualBuffer::from_aom(effective_root));
                if let Some(ref anchor) = prev_anchor {
                    let out = anchor.restore(&mut new_cursor);
                    self.doc_sync.record_anchor_outcome(out);
                }
                new_cursor.forms_mode_active = prev_forms_mode;
                self.engine.cursor = new_cursor;
                self.engine.app_mode = allaloud_core::engine::AppMode::VirtualBuffer;
                self.engine.forms_mode = prev_forms_mode;
                self.last_doc_hash = Some(doc_hash);
                self.metrics.documents_loaded = self.metrics.documents_loaded.saturating_add(1);
                EventDisposition::ProcessedMetadataOnly
            }
            FullSyncAction::NewDocument { .. } => {
                self.say_all.cancel();
                self.modal_stack.clear();
                self.live_regions.clear();
                let closes = self.web_tools.close_active();
                self.pending_tool_ui.extend(closes);
                let _ = self.lifecycle.gate().advance_document_epoch();
                let _ = self.lifecycle.speech_mut().on_target_or_app_switch();
                // Reset any sticky `protected_input` flag left by `clear_reading_context()`
                // on app switch via a benign non-protected Document focus event, discarding
                // its generic bridge cue so only the verified page title announces below.
                let doc_focus = FocusEvent::new(Role::Document);
                self.engine
                    .handle_accessibility_event(&AccessibilityEvent::Focus(doc_focus));
                self.bridge.clear();
                let effective_root = self.doc_sync.cached_tree().unwrap_or(root);
                self.engine.cursor = VirtualCursor::new(VirtualBuffer::from_aom(effective_root));
                self.engine.app_mode = allaloud_core::engine::AppMode::VirtualBuffer;
                self.engine.forms_mode = false;
                self.last_doc_hash = Some(doc_hash);
                self.metrics.documents_loaded = self.metrics.documents_loaded.saturating_add(1);

                if announce_title {
                    if let Some(ref title) = effective_root.name {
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
                EventDisposition::ProcessedMetadataOnly
            }
        }
    }

    /// Apply a bounded incremental subtree patch into the active cached
    /// document tree while preserving the user's virtual browse position.
    /// Returns `Err(FallbackReason)` when the caller should fall back to a
    /// verified full document capture.
    #[allow(clippy::too_many_arguments)]
    pub fn handle_document_subtree_patch(
        &mut self,
        app: &AppIdentity,
        app_epoch: u64,
        identity: &DocumentIdentity,
        match_attr: &str,
        match_value: &str,
        new_subtree: AomNode,
        new_doc_hash: u64,
        timestamp_ms: u64,
    ) -> Result<EventDisposition, FallbackReason> {
        self.sync_app_epoch();
        let Some(att) = self.active_attachment().cloned() else {
            self.metrics.stale_inputs_rejected =
                self.metrics.stale_inputs_rejected.saturating_add(1);
            return Ok(EventDisposition::DroppedInactiveState);
        };
        if app != &att.app || app_epoch != att.app_epoch {
            self.metrics.stale_inputs_rejected =
                self.metrics.stale_inputs_rejected.saturating_add(1);
            return Ok(EventDisposition::DroppedStaleEpoch);
        }
        let prev_anchor = (self.engine.app_mode == allaloud_core::engine::AppMode::VirtualBuffer)
            .then(|| CursorAnchor::capture(&self.engine.cursor))
            .flatten();
        let prev_forms_mode = self.engine.forms_mode;
        let _ = timestamp_ms;

        match self.doc_sync.apply_subtree_patch(
            identity,
            match_attr,
            match_value,
            new_subtree,
            new_doc_hash,
        ) {
            SubtreePatchOutcome::Patched { .. } => {
                if self.say_all.is_active() {
                    self.say_all.cancel();
                    let _ = self.lifecycle.speech_mut().cancel_all();
                }
                if let Some(updated_root) = self.doc_sync.cached_tree() {
                    let mut new_cursor = VirtualCursor::new(VirtualBuffer::from_aom(updated_root));
                    if let Some(ref anchor) = prev_anchor {
                        let out = anchor.restore(&mut new_cursor);
                        self.doc_sync.record_anchor_outcome(out);
                    }
                    new_cursor.forms_mode_active = prev_forms_mode;
                    self.engine.cursor = new_cursor;
                    self.engine.app_mode = allaloud_core::engine::AppMode::VirtualBuffer;
                    self.engine.forms_mode = prev_forms_mode;
                    self.last_doc_hash = Some(new_doc_hash);
                }
                Ok(EventDisposition::ProcessedMetadataOnly)
            }
            SubtreePatchOutcome::FallbackFullRebuild(reason) => Err(reason),
        }
    }

    /// Load or refresh a verified, password-redacted web or document AOM tree
    /// for the active application epoch, deriving stable document identity from
    /// the root node.
    pub fn handle_document_tree(
        &mut self,
        app: &AppIdentity,
        app_epoch: u64,
        doc_hash: u64,
        timestamp_ms: u64,
        root: &AomNode,
        announce_title: bool,
    ) -> EventDisposition {
        let identity = DocumentIdentity::from_root(app, "default", None, root);
        self.handle_document_tree_sync(
            app,
            app_epoch,
            identity,
            doc_hash,
            timestamp_ms,
            root,
            announce_title,
            false,
        )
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
        if self.reading_paused {
            return KeyCommandOutcome {
                disposition: EventDisposition::DroppedInactiveState,
                consumed: false,
            };
        }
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
        if key.key == allaloud_core::input::Key::Control && key.is_down {
            let disp = self.interrupt_speech();
            self.metrics.keys_handled = self.metrics.keys_handled.saturating_add(1);
            return KeyCommandOutcome {
                disposition: disp,
                consumed: false,
            };
        }

        // Unmodified left/right steer an active virtual Say All only in
        // browse mode. Native-editor arrows must still pass through to the OS;
        // those require a platform-owned, explicitly admitted steering chord.
        if key.is_down
            && self.say_all.is_active()
            && self.is_web_browse_mode()
            && key.modifiers.is_empty()
            && !key.modifiers.shift
            && !key.modifiers.caps_lock
            && matches!(
                key.key,
                allaloud_core::input::Key::LeftArrow | allaloud_core::input::Key::RightArrow
            )
        {
            let disposition = self.skip_say_all(key.key == allaloud_core::input::Key::RightArrow);
            self.metrics.keys_handled = self.metrics.keys_handled.saturating_add(1);
            return KeyCommandOutcome {
                disposition,
                consumed: !self.lifecycle.input_safety().is_fail_open(),
            };
        }

        // Screen-reader Say All chord (unmodified Insert/SR + Down) routes
        // through the bounded epoch-fenced SayAllCursor. Modified chords such
        // as Insert+Shift+Down (SaySelectedText) MUST fall through to the
        // semantic engine instead of starting Say All.
        if key.is_down
            && key.modifiers.insert
            && !key.modifiers.shift
            && !key.modifiers.ctrl
            && !key.modifiers.alt
            && !key.modifiers.win
            && key.key == allaloud_core::input::Key::DownArrow
        {
            let disp = self.start_say_all(app_epoch, None);
            self.metrics.keys_handled = self.metrics.keys_handled.saturating_add(1);
            return KeyCommandOutcome {
                disposition: disp,
                consumed: true,
            };
        }

        // Any explicit navigation/command cancels an active Say All cursor
        // and advances causal user_action_epoch on keydown.
        if key.is_down {
            self.note_user_action();
        }
        if key.is_down && self.say_all.is_active() {
            self.say_all.cancel();
            let _ = self.lifecycle.speech_mut().cancel_all();
        }
        self.metrics.keys_handled = self.metrics.keys_handled.saturating_add(1);
        let action = self.engine.handle_key_event(key);
        let consumed = matches!(action, allaloud_core::input::KeyAction::Consume)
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
        if self.reading_paused {
            return EventDisposition::DroppedInactiveState;
        }
        let source = match explicit_lines {
            Some(mut lines) => {
                lines.retain(|line| !line.trim().is_empty());
                SayAllSource::Explicit { lines, next: 0 }
            }
            None if self.engine.app_mode == allaloud_core::engine::AppMode::VirtualBuffer => {
                let lines = &self.engine.cursor.buffer.lines;
                let next = lines.partition_point(|l| l.end_offset < self.engine.cursor.offset);
                SayAllSource::Virtual {
                    next,
                    end: lines.len(),
                }
            }
            None => match self.last_native_text.as_ref() {
                Some(tc) => {
                    let next_line = line_index_at_caret(&tc.text, tc.caret);
                    let mut next_byte = 0;
                    for _ in 0..next_line {
                        let Some((_, end)) = native_line(&tc.text, next_byte) else {
                            break;
                        };
                        next_byte = end;
                    }
                    SayAllSource::Native {
                        next_byte,
                        next_line,
                    }
                }
                None => SayAllSource::None,
            },
        };
        self.say_all.cancel();
        self.say_all.source = source;
        self.say_all.active = true;
        self.say_all.app_epoch = app_epoch;
        self.say_all.document_epoch = self.lifecycle.gate().document_epoch();
        self.say_all.doc_revision = self.doc_sync.doc_revision();
        self.say_all.source_revision = self.lifecycle.speech().source_revision();
        let Some(entry) = self
            .say_all
            .next_entry(&self.engine.cursor, self.last_native_text.as_ref())
        else {
            return self.announce_unsupported_guidance(self.ui_locale().no_text_to_read());
        };
        let _ = self.lifecycle.speech_mut().cancel_all();
        self.enqueue_say_all_entry(&entry, true)
    }

    /// Reject rather than rebind a retained cursor onto a changed source.
    fn say_all_source_current(&mut self) -> bool {
        self.sync_app_epoch();
        let valid = self.say_all.active
            && !self.reading_paused
            && self
                .active_attachment()
                .is_some_and(|att| att.app_epoch == self.say_all.app_epoch)
            && self.lifecycle.gate().document_epoch() == self.say_all.document_epoch
            && self.doc_sync.doc_revision() == self.say_all.doc_revision
            && self.lifecycle.speech().source_revision() == self.say_all.source_revision
            && self.lifecycle.gate().output_epoch() == self.say_all.output_epoch;
        if !valid && self.say_all.active {
            // Another speech owner action may have interrupted this stream.
            // Retire our cursor without stopping unrelated newer speech.
            self.say_all.cancel();
        }
        valid
    }

    fn sync_cursor_to_say_all_entry(&mut self, entry: &SayAllEntry) {
        if self.engine.app_mode == allaloud_core::engine::AppMode::VirtualBuffer {
            if let Some(off) = entry.buffer_offset {
                if off <= self.engine.cursor.buffer.text.len() {
                    if let Some(idx) = entry.line_index {
                        self.engine.cursor.move_to_line(idx);
                    }
                }
            }
        }
    }

    fn enqueue_say_all_entry(&mut self, entry: &SayAllEntry, interrupt: bool) -> EventDisposition {
        match self.lifecycle.speech_mut().enqueue(
            SpeechKind::SayAll,
            Admission::Ordinary,
            &entry.text,
            &[],
            &[],
            None,
            interrupt,
        ) {
            Ok(receipt) => {
                self.say_all.output_epoch = receipt.output_epoch;
                self.say_all.utterance_id = Some(receipt.utterance_id);
                // A polite announcement may be ahead of the next line in the
                // queue. Do not move the cursor to a line not yet dispatched.
                if self.lifecycle.speech().active_utterance_id() == Some(receipt.utterance_id) {
                    self.sync_cursor_to_say_all_entry(entry);
                }
                EventDisposition::ProcessedSpoken
            }
            Err(_) => {
                self.say_all.cancel();
                EventDisposition::SpeechFaulted
            }
        }
    }

    fn advance_say_all_next(&mut self, interrupt: bool) -> EventDisposition {
        if !self.say_all_source_current() || self.say_all.paused {
            return EventDisposition::ProcessedMetadataOnly;
        }
        let Some(entry) = self
            .say_all
            .next_entry(&self.engine.cursor, self.last_native_text.as_ref())
        else {
            return EventDisposition::ProcessedMetadataOnly;
        };
        self.enqueue_say_all_entry(&entry, interrupt)
    }

    /// Pause continuous Say All, retaining the current line for explicit resume.
    pub fn pause_say_all(&mut self) -> bool {
        if !self.say_all_source_current() || self.say_all.paused {
            return false;
        }
        self.say_all.paused = true;
        self.say_all.utterance_id = None;
        let _ = self.lifecycle.speech_mut().cancel_all();
        self.say_all.output_epoch = self.lifecycle.gate().output_epoch();
        true
    }

    /// Existing pause commands may pause/resume the active continuous reading
    /// instead of retiring the entire reader. No active Say All means the
    /// platform's existing whole-reader pause policy remains in charge.
    pub fn toggle_active_say_all_pause(&mut self) -> bool {
        if !self.say_all.is_active() {
            return false;
        }
        if self.say_all.is_paused() {
            let _ = self.resume_say_all();
        } else {
            let _ = self.pause_say_all();
        }
        true
    }

    /// Resume the interrupted line only if its source still exists unchanged.
    pub fn resume_say_all(&mut self) -> EventDisposition {
        if !self.say_all_source_current() || !self.say_all.paused {
            return EventDisposition::ProcessedMetadataOnly;
        }
        let Some(entry) = self.say_all.current.clone() else {
            return EventDisposition::ProcessedMetadataOnly;
        };
        self.say_all.paused = false;
        self.enqueue_say_all_entry(&entry, true)
    }

    /// Skip forward/backward; a forward skip past the end cancels the audio.
    /// A backward skip at the start is a no-op, including when paused.
    pub fn skip_say_all(&mut self, forward: bool) -> EventDisposition {
        if !self.say_all_source_current() {
            return EventDisposition::ProcessedMetadataOnly;
        }
        let entry = if forward {
            self.say_all
                .next_entry(&self.engine.cursor, self.last_native_text.as_ref())
        } else {
            self.say_all.previous_entry()
        };
        let Some(entry) = entry else {
            if forward {
                let _ = self.lifecycle.speech_mut().cancel_all();
            }
            return EventDisposition::ProcessedMetadataOnly;
        };
        self.enqueue_say_all_entry(&entry, true)
    }

    /// An unrelated utterance may complete in the same output epoch (for
    /// example a polite live region). Only the Say All utterance can advance.
    pub fn on_speech_callback(&mut self, cb: NativeCallback) -> CallbackOutcome {
        let own = self.say_all.utterance_id.is_some()
            && self.say_all.utterance_id == self.lifecycle.speech().active_utterance_id()
            && cb.output_epoch == self.say_all.output_epoch;
        let outcome = self.lifecycle.on_speech_callback(cb);
        if own
            && cb.kind == crate::speech::multilingual::NativeCallbackKind::Started
            && outcome == CallbackOutcome::Accepted
            && self.say_all_source_current()
        {
            if let Some(entry) = self.say_all.current.clone() {
                self.sync_cursor_to_say_all_entry(&entry);
            }
        }
        if own && outcome == CallbackOutcome::UtteranceCompleted && !self.say_all.paused {
            self.say_all.utterance_id = None;
            let _ = self.advance_say_all_next(false);
        } else if own && outcome == CallbackOutcome::UtteranceFaulted {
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

    /// Reload full canonical `Settings` live (voice profile AND typing echo).
    pub fn reload_full_settings(
        &mut self,
        settings: &Settings,
    ) -> Result<Vec<VoiceFallbackNotice>, LifecycleError> {
        self.set_typing_echo(settings.typing_echo);
        self.reload_settings(settings.voice.clone())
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
        self.reading_paused = false;
        self.ime_composing = false;
        self.clear_reading_context();
        self.lifecycle.stop_normal()
    }

    pub fn emergency_retire(&mut self, reason: EmergencyReason) {
        self.reading_paused = false;
        self.ime_composing = false;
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
            match self.enqueue_with_recovery(kind, &item.text, hints, literals, item.interrupt) {
                EventDisposition::ProcessedSpoken => spoke_any = true,
                EventDisposition::SpeechFaulted => {
                    faulted = true;
                    break;
                }
                _ => {}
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

fn line_index_at_caret(text: &str, caret: usize) -> usize {
    let mut line_idx = 0usize;
    let mut chars = text.chars().take(caret).peekable();
    while let Some(c) = chars.next() {
        if allaloud_core::editing::is_line_break(c) {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            line_idx = line_idx.saturating_add(1);
        }
    }
    line_idx
}

/// Returns one borrowed native text line and the next byte boundary. CRLF and
/// Unicode separators follow the same contract as core editing::text_lines.
fn native_line(text: &str, at: usize) -> Option<(&str, usize)> {
    if at >= text.len() {
        return None;
    }
    let tail = text.get(at..)?;
    for (i, c) in tail.char_indices() {
        if allaloud_core::editing::is_line_break(c) {
            let end = i + c.len_utf8();
            let crlf = c == '\r' && tail.get(end..).is_some_and(|s| s.starts_with('\n'));
            return Some((tail.get(..i)?, at + end + usize::from(crlf)));
        }
    }
    Some((tail, text.len()))
}

fn extract_char_range(text: &str, start: usize, end: usize) -> String {
    if end <= start {
        return String::new();
    }
    text.chars()
        .skip(start)
        .take(end.saturating_sub(start))
        .collect()
}

fn preceding_word(chars: &[char], before_idx: usize) -> Option<String> {
    let mut end = before_idx.min(chars.len());
    while end > 0
        && chars
            .get(end.saturating_sub(1))
            .is_some_and(|c| c.is_whitespace())
    {
        end = end.saturating_sub(1);
    }
    let mut start = end;
    while start > 0
        && chars
            .get(start.saturating_sub(1))
            .is_some_and(|c| !c.is_whitespace())
    {
        start = start.saturating_sub(1);
    }
    if start < end {
        let word: String = chars
            .iter()
            .skip(start)
            .take(end.saturating_sub(start))
            .collect();
        Some(word)
    } else {
        None
    }
}

/// Synthesize a concise, safe announcement when a focused ordinary text field's
/// text, caret, or selection changes without an explicit engine `pending_edit`
/// (for instance when keyboard interception is unavailable or caret moved by
/// mouse/IME). Never called for protected controls.
fn passive_text_diff_announcement(
    prev: Option<&TextContext>,
    curr: &TextContext,
    typing_echo: TypingEcho,
    allow_typing_echo: bool,
) -> Option<String> {
    let prev = prev?;
    if curr.selection != prev.selection {
        if let Some((start, end)) = curr.selection {
            let selected = extract_char_range(&curr.text, start, end);
            if !selected.is_empty() {
                return Some(format!("{selected} selected"));
            }
        }
    }

    if curr.text == prev.text {
        if curr.caret == prev.caret {
            return None;
        }
        let prev_line = line_index_at_caret(&prev.text, prev.caret);
        let curr_line = line_index_at_caret(&curr.text, curr.caret);
        if curr_line != prev_line {
            let lines = allaloud_core::editing::text_lines(&curr.text);
            let line_text = lines.get(curr_line).map(String::as_str).unwrap_or("");
            return Some(if line_text.trim().is_empty() {
                "blank".to_owned()
            } else {
                line_text.to_owned()
            });
        }
        let spoken_char = match curr.text.chars().nth(curr.caret) {
            Some(ch) if !allaloud_core::editing::is_line_break(ch) => {
                allaloud_core::pronounce::character(&ch.to_string())
            }
            _ => "blank".to_owned(),
        };
        return Some(spoken_char);
    }

    let prev_chars: Vec<char> = prev.text.chars().collect();
    let curr_chars: Vec<char> = curr.text.chars().collect();
    if curr_chars.len().saturating_add(1) == prev_chars.len() {
        let deleted = prev_chars
            .get(curr.caret)
            .copied()
            .or_else(|| prev_chars.last().copied())?;
        return Some(if allaloud_core::editing::is_line_break(deleted) {
            "blank".to_owned()
        } else {
            allaloud_core::pronounce::character(&deleted.to_string())
        });
    }
    if allow_typing_echo && prev_chars.len().saturating_add(1) == curr_chars.len() {
        let idx = curr.caret.saturating_sub(1);
        let inserted = curr_chars.get(idx).copied()?;
        if inserted.is_whitespace() && matches!(typing_echo, TypingEcho::Words | TypingEcho::Both) {
            if let Some(word) = preceding_word(&curr_chars, idx) {
                return Some(word);
            }
        }
        if matches!(typing_echo, TypingEcho::Characters | TypingEcho::Both) {
            return Some(if allaloud_core::editing::is_line_break(inserted) {
                "enter".to_owned()
            } else {
                allaloud_core::pronounce::character(&inserted.to_string())
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lifecycle::{InputSafetyPort, LifecycleFailure, PerAppSubscriptionPort};
    use crate::speech::multilingual::{Availability, OwnedCatalogVoice, SinkError, VerifiedTuning};
    use allaloud_core::input::{Key, Modifiers};
    use allaloud_core::settings::multilingual::Provider;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct TestDiscovery {
        app: Option<AppIdentity>,
    }

    impl ForegroundDiscoveryPort for TestDiscovery {
        fn current_foreground(&mut self) -> Result<Option<AppIdentity>, LifecycleFailure> {
            Ok(self.app.clone())
        }
        fn permissions_granted(&self) -> bool {
            true
        }
        fn secure_input_or_desktop_active(&self) -> bool {
            false
        }
    }

    #[derive(Default)]
    struct TestSubs {
        next_id: u64,
    }

    impl PerAppSubscriptionPort for TestSubs {
        fn attach(&mut self, _app: &AppIdentity, _app_epoch: u64) -> Result<u64, LifecycleFailure> {
            self.next_id = self.next_id.saturating_add(1);
            Ok(self.next_id)
        }
        fn retire(&mut self, _subscription_id: u64) -> Result<(), LifecycleFailure> {
            Ok(())
        }
    }

    #[derive(Default)]
    struct TestSafety {
        fail_open: Arc<AtomicBool>,
    }

    impl InputSafetyPort for TestSafety {
        fn admit_app(
            &mut self,
            _app: &AppIdentity,
            _app_epoch: u64,
            _target_generation: u64,
        ) -> bool {
            self.fail_open.store(false, Ordering::Release);
            true
        }
        fn admit_verified_focus(
            &mut self,
            _app: &AppIdentity,
            _app_epoch: u64,
            _target_generation: u64,
            target_fingerprint: u64,
        ) -> bool {
            let admitted = target_fingerprint != 0;
            self.fail_open.store(!admitted, Ordering::Release);
            admitted
        }
        fn revoke_fail_open(&mut self) {
            self.fail_open.store(true, Ordering::Release);
        }
        fn is_fail_open(&self) -> bool {
            self.fail_open.load(Ordering::Acquire)
        }
    }

    struct RecordingSink {
        spoken: Vec<String>,
        submitted_rates: Vec<i16>,
        interrupts: Vec<bool>,
        cancels: u64,
        fail_next_submits: u32,
        fail_device_changes: u32,
        recoveries: u64,
        dev_epoch: u64,
        next_utt: u64,
        last_stream: Option<(u64, u64)>,
    }

    impl RecordingSink {
        fn new() -> Self {
            Self {
                spoken: Vec::new(),
                submitted_rates: Vec::new(),
                interrupts: Vec::new(),
                cancels: 0,
                fail_next_submits: 0,
                fail_device_changes: 0,
                recoveries: 0,
                dev_epoch: 1,
                next_utt: 0,
                last_stream: None,
            }
        }
    }

    impl NativeSpeechSink for RecordingSink {
        fn provider(&self) -> Provider {
            Provider::MacAvSpeech
        }
        fn catalog(&self) -> Vec<OwnedCatalogVoice> {
            vec![
                OwnedCatalogVoice {
                    provider: Provider::MacAvSpeech,
                    opaque_id: "en-local".into(),
                    display_name: "Samantha".into(),
                    language_tag: Some("en-US".into()),
                    availability: Availability::VerifiedInstalledLocal,
                    is_novelty: false,
                },
                OwnedCatalogVoice {
                    provider: Provider::MacAvSpeech,
                    opaque_id: "he-local".into(),
                    display_name: "Carmit".into(),
                    language_tag: Some("he-IL".into()),
                    availability: Availability::VerifiedInstalledLocal,
                    is_novelty: false,
                },
                OwnedCatalogVoice {
                    provider: Provider::MacAvSpeech,
                    opaque_id: "ru-local".into(),
                    display_name: "Milena".into(),
                    language_tag: Some("ru-RU".into()),
                    availability: Availability::VerifiedInstalledLocal,
                    is_novelty: false,
                },
            ]
        }
        fn select_and_verify(
            &mut self,
            voice_id: &str,
            rate: i16,
            volume: u16,
        ) -> Result<VerifiedTuning, SinkError> {
            Ok(VerifiedTuning {
                provider: Provider::MacAvSpeech,
                voice_id: voice_id.to_owned(),
                applied_rate: rate,
                applied_volume: volume,
            })
        }
        fn submit(
            &mut self,
            text: &str,
            _voice_id: &str,
            rate: i16,
            _volume: u16,
            interrupt: bool,
            _output_epoch: u64,
            _mark: Option<u64>,
        ) -> Result<u64, SinkError> {
            if self.fail_next_submits > 0 {
                self.fail_next_submits -= 1;
                return Err(SinkError::SubmitFailed);
            }
            self.spoken.push(text.to_owned());
            self.submitted_rates.push(rate);
            self.interrupts.push(interrupt);
            self.next_utt = self.next_utt.saturating_add(1);
            self.last_stream = Some((self.next_utt, _output_epoch));
            Ok(self.next_utt)
        }
        fn cancel_active(&mut self) -> Result<(), SinkError> {
            self.cancels = self.cancels.saturating_add(1);
            Ok(())
        }
        fn on_audio_device_change(&mut self) -> Result<(), SinkError> {
            if self.fail_device_changes > 0 {
                self.fail_device_changes -= 1;
                return Err(SinkError::Unavailable);
            }
            self.cancels = self.cancels.saturating_add(1);
            Ok(())
        }
        fn is_busy(&self) -> bool {
            false
        }
        fn recover(&mut self) -> Result<(), SinkError> {
            self.recoveries = self.recoveries.saturating_add(1);
            Ok(())
        }
        fn device_epoch(&self) -> u64 {
            self.dev_epoch
        }
    }

    fn make_runtime(
        app: Option<AppIdentity>,
    ) -> Result<
        NativeReaderRuntime<TestDiscovery, TestSubs, TestSafety, RecordingSink>,
        LifecycleError,
    > {
        let policy = DailyLifecyclePolicy {
            opt_in_enabled: true,
            ..DailyLifecyclePolicy::default()
        };
        let (mut rt, _) = NativeReaderRuntime::new(
            policy,
            SessionOwnerRegistry::new(),
            SessionGate::new(1),
            TestDiscovery { app },
            TestSubs::default(),
            TestSafety::default(),
            RecordingSink::new(),
            VoiceSettings::default(),
        )?;
        rt.start()?;
        Ok(rt)
    }

    fn sample_app() -> AppIdentity {
        AppIdentity {
            pid: 4242,
            launch_epoch_ms: 1000,
            app_id: "TextEdit".into(),
        }
    }

    #[test]
    fn session_status_speaks_without_app_and_stops_after_retire() -> Result<(), LifecycleError> {
        let mut rt = make_runtime(None)?;
        assert_eq!(
            rt.announce_session_status("AllAloud started"),
            EventDisposition::ProcessedSpoken
        );
        assert!(rt
            .speech()
            .sink()
            .spoken
            .iter()
            .any(|s| s.contains("AllAloud started")));
        rt.stop_normal()?;
        assert_eq!(
            rt.announce_session_status("Should not speak"),
            EventDisposition::DroppedInactiveState
        );
        Ok(())
    }

    #[test]
    fn interactive_menu_and_text_editor_flow_speaks_all_steps_and_silences_passwords(
    ) -> Result<(), LifecycleError> {
        let mut rt = make_runtime(Some(sample_app()))?;
        rt.poll_environment();
        let Some(att) = rt.active_attachment().cloned() else {
            return Err(LifecycleError::InvalidStateTransition);
        };

        // 1. Navigate into application menu bar and submenu item.
        assert!(matches!(
            rt.handle_native_menu_event(
                &att.app,
                att.app_epoch,
                att.subscription_id,
                10,
                MenuEvent::Start { launcher: false },
            ),
            EventDisposition::ProcessedMetadataOnly | EventDisposition::ProcessedSpoken
        ));
        let mut file_item = FocusEvent::new(Role::MenuItem).with_name("File");
        file_item.in_menu_bar = true;
        assert_eq!(
            rt.handle_native_focus(
                &att.app,
                att.app_epoch,
                att.subscription_id,
                101,
                1,
                20,
                Admission::Ordinary,
                file_item,
            ),
            EventDisposition::ProcessedSpoken
        );
        let mut save_item = FocusEvent::new(Role::MenuItem).with_name("Save");
        save_item.in_menu = true;
        assert_eq!(
            rt.handle_native_focus(
                &att.app,
                att.app_epoch,
                att.subscription_id,
                102,
                2,
                30,
                Admission::Ordinary,
                save_item,
            ),
            EventDisposition::ProcessedSpoken
        );
        let _ = rt.handle_native_menu_event(
            &att.app,
            att.app_epoch,
            att.subscription_id,
            40,
            MenuEvent::End,
        );
        assert!(rt.speech().sink().spoken.iter().any(|s| s.contains("File")));
        assert!(rt.speech().sink().spoken.iter().any(|s| s.contains("Save")));

        // 2. Focus TextEdit / Notepad document with two lines.
        rt.set_typing_echo(TypingEcho::Characters);
        let initial_tc = TextContext {
            text: "Hello\nWorld".into(),
            caret: 0,
            selection: None,
            font: None,
            word: None,
            misspelled: Vec::new(),
            structure: None,
            line: None,
        };
        let mut edit_focus = FocusEvent::new(Role::Edit).with_name("Untitled");
        edit_focus.multi_line = true;
        edit_focus.text = Some(initial_tc);
        assert_eq!(
            rt.handle_native_focus(
                &att.app,
                att.app_epoch,
                att.subscription_id,
                200,
                3,
                50,
                Admission::Ordinary,
                edit_focus,
            ),
            EventDisposition::ProcessedSpoken
        );

        // 3. Type 'A' (typing echo speaks "a", pass-through consumed=false).
        let mut type_a = KeyEvent::new(Key::Alpha('A'), Modifiers::default(), true);
        type_a.time_ms = 60;
        type_a.text = Some('a');
        let out = rt.handle_key_command_with_decision(
            att.app_epoch,
            att.target_generation,
            200,
            4,
            &type_a,
        );
        assert!(!out.consumed);
        assert_eq!(out.disposition, EventDisposition::ProcessedSpoken);

        // 4. Right arrow -> character at caret ('e').
        let mut right = KeyEvent::new(Key::RightArrow, Modifiers::default(), true);
        right.time_ms = 70;
        let _ = rt.handle_key_command_with_decision(
            att.app_epoch,
            att.target_generation,
            200,
            5,
            &right,
        );
        let after_right = TextContext {
            text: "Hello\nWorld".into(),
            caret: 1,
            selection: None,
            font: None,
            word: None,
            misspelled: Vec::new(),
            structure: None,
            line: None,
        };
        assert_eq!(
            rt.handle_native_text_context(
                &att.app,
                att.app_epoch,
                att.subscription_id,
                200,
                6,
                75,
                Admission::Ordinary,
                after_right,
                true,
            ),
            EventDisposition::ProcessedSpoken
        );
        assert!(rt.speech().sink().spoken.last().is_some_and(|s| s == "e"));

        // 5. Passive line move without key hook (after_key = false) speaks "World".
        let down_passive = TextContext {
            text: "Hello\nWorld".into(),
            caret: 6,
            selection: None,
            font: None,
            word: None,
            misspelled: Vec::new(),
            structure: None,
            line: None,
        };
        assert_eq!(
            rt.handle_native_text_context(
                &att.app,
                att.app_epoch,
                att.subscription_id,
                200,
                7,
                90,
                Admission::Ordinary,
                down_passive,
                false,
            ),
            EventDisposition::ProcessedSpoken
        );
        assert!(rt
            .speech()
            .sink()
            .spoken
            .last()
            .is_some_and(|s| s.contains("World")));

        // 6. Passive selection without key hook speaks "World selected".
        let sel_passive = TextContext {
            text: "Hello\nWorld".into(),
            caret: 11,
            selection: Some((6, 11)),
            font: None,
            word: None,
            misspelled: Vec::new(),
            structure: None,
            line: None,
        };
        assert_eq!(
            rt.handle_native_text_context(
                &att.app,
                att.app_epoch,
                att.subscription_id,
                200,
                8,
                100,
                Admission::Ordinary,
                sel_passive,
                false,
            ),
            EventDisposition::ProcessedSpoken
        );
        assert!(rt
            .speech()
            .sink()
            .spoken
            .last()
            .is_some_and(|s| s.contains("World selected")));

        // 7. Say All over native editor reads lines starting at caret, Control cancels.
        let cancels_before = rt.speech().sink().cancels;
        assert_eq!(
            rt.start_say_all(att.app_epoch, None),
            EventDisposition::ProcessedSpoken
        );
        let mut ctrl_key = KeyEvent::new(Key::Control, Modifiers::default(), true);
        ctrl_key.time_ms = 110;
        let ctrl_out = rt.handle_key_command_with_decision(
            att.app_epoch,
            att.target_generation,
            200,
            9,
            &ctrl_key,
        );
        assert!(!ctrl_out.consumed);
        assert!(rt.speech().sink().cancels > cancels_before);

        // 8. Protected password focus immediately silences and refuses text/echo.
        let spoken_before = rt.speech().sink().spoken.len();
        let mut pw = FocusEvent::new(Role::Edit).with_name("Password");
        pw.password = true;
        assert_eq!(
            rt.handle_native_focus(
                &att.app,
                att.app_epoch,
                att.subscription_id,
                300,
                10,
                120,
                Admission::Protected,
                pw,
            ),
            EventDisposition::DroppedProtected
        );
        assert_eq!(
            rt.handle_native_text_context(
                &att.app,
                att.app_epoch,
                att.subscription_id,
                300,
                11,
                130,
                Admission::Protected,
                TextContext {
                    text: "SuperSecretCanary!".into(),
                    caret: 18,
                    selection: None,
                    font: None,
                    word: None,
                    misspelled: Vec::new(),
                    structure: None,
                    line: None,
                },
                false,
            ),
            EventDisposition::DroppedInactiveState
        );
        assert_eq!(rt.speech().sink().spoken.len(), spoken_before);
        assert!(!rt
            .speech()
            .sink()
            .spoken
            .iter()
            .any(|s| s.contains("SuperSecretCanary")));
        Ok(())
    }

    #[test]
    fn live_regions_deduplicate_prioritize_assertive_and_recover_from_sink_fault(
    ) -> Result<(), LifecycleError> {
        let mut rt = make_runtime(Some(sample_app()))?;
        rt.poll_environment();
        let Some(att) = rt.active_attachment().cloned() else {
            return Err(LifecycleError::InvalidStateTransition);
        };

        // 1. Polite live region queues without cancelling active speech and deduplicates repeats.
        let _ = rt.announce_session_status("Initial focus speech");
        let cancels_before_polite = rt.speech().sink().cancels;
        let mut polite = LiveRegionEvent::new("Polite update #1", Politeness::Polite);
        polite.region_id = Some("polite-status".into());
        assert_eq!(
            rt.handle_native_live_region(
                &att.app,
                att.app_epoch,
                att.subscription_id,
                10,
                Admission::Ordinary,
                polite.clone(),
            ),
            EventDisposition::ProcessedSpoken
        );
        assert_eq!(
            rt.speech().sink().cancels,
            cancels_before_polite,
            "polite live region must queue without interrupting active speech"
        );
        assert_eq!(
            rt.handle_native_live_region(
                &att.app,
                att.app_epoch,
                att.subscription_id,
                15,
                Admission::Ordinary,
                polite,
            ),
            EventDisposition::Deduplicated
        );
        assert_eq!(rt.runtime_metrics().live_regions_deduplicated, 1);

        // 2. Assertive live region cancels Say All and interrupts immediately.
        assert_eq!(
            rt.start_say_all(att.app_epoch, Some(vec!["Line 1".into(), "Line 2".into()])),
            EventDisposition::ProcessedSpoken
        );
        assert!(rt.say_all().is_active());
        let cancels_before_assertive = rt.speech().sink().cancels;
        let mut alert = LiveRegionEvent::new("Urgent alert!", Politeness::Assertive);
        alert.region_id = Some("assertive-alert".into());
        assert_eq!(
            rt.handle_native_live_region(
                &att.app,
                att.app_epoch,
                att.subscription_id,
                20,
                Admission::Ordinary,
                alert,
            ),
            EventDisposition::ProcessedSpoken
        );
        assert!(!rt.say_all().is_active());
        assert!(
            rt.speech().sink().cancels > cancels_before_assertive,
            "assertive live region must interrupt active speech"
        );

        // 3. Protected live region is strictly refused (negative control).
        let mut secret_live = LiveRegionEvent::new("LIVE_CANARY_999", Politeness::Assertive);
        secret_live.region_id = Some("sec".into());
        assert_eq!(
            rt.handle_native_live_region(
                &att.app,
                att.app_epoch,
                att.subscription_id,
                25,
                Admission::Protected,
                secret_live,
            ),
            EventDisposition::DroppedProtected
        );
        assert!(!rt
            .speech()
            .sink()
            .spoken
            .iter()
            .any(|s| s.contains("LIVE_CANARY_999")));

        // 4. Web Browse/Forms mode transitions + dialog entry/exit + sink auto-recovery.
        let doc = AomNode::new(0, Role::Document)
            .with_name("Beta Fixture")
            .with_children(vec![
                AomNode::new(1, Role::Heading { level: 1 }).with_name("Heading One"),
                AomNode::new(2, Role::Edit).with_name("Display Name"),
            ]);
        assert_eq!(
            rt.handle_document_tree(&att.app, att.app_epoch, 777, 30, &doc, true),
            EventDisposition::ProcessedSpoken
        );
        assert!(rt.is_web_browse_mode());
        assert!(!rt.is_web_forms_mode());
        assert_eq!(
            rt.toggle_web_browse_mode(),
            EventDisposition::ProcessedSpoken
        );
        assert!(rt.is_web_forms_mode());
        assert_eq!(
            rt.set_web_forms_mode(false),
            EventDisposition::ProcessedSpoken
        );
        assert!(rt.is_web_browse_mode());

        // Inject transient speech submit failure -> auto-recovers once and speaks dialog entry!
        rt.speech_mut().sink_mut().fail_next_submits = 1;
        assert_eq!(
            rt.handle_web_dialog_state(att.app_epoch, Some("Confirm Action"), true),
            EventDisposition::ProcessedSpoken
        );
        assert_eq!(rt.runtime_metrics().speech_recoveries, 1);
        assert_eq!(rt.speech().sink().recoveries, 1);
        assert!(rt
            .speech()
            .sink()
            .spoken
            .last()
            .is_some_and(|s| s.contains("Confirm Action, dialog")));

        // Interrupt cancels active Say All cleanly.
        let _ = rt.start_say_all(att.app_epoch, Some(vec!["First".into(), "Second".into()]));
        assert!(rt.say_all().is_active());
        let _ = rt.interrupt_speech();
        assert!(!rt.say_all().is_active());
        assert!(rt.runtime_metrics().interrupts_handled >= 1);
        Ok(())
    }

    #[test]
    fn incremental_patch_preserves_browse_position_and_causal_live_and_nested_modals_hold(
    ) -> Result<(), LifecycleError> {
        let mut rt = make_runtime(Some(sample_app()))?;
        rt.poll_environment();
        let Some(att) = rt.active_attachment().cloned() else {
            return Err(LifecycleError::InvalidStateTransition);
        };

        let make_doc = |counter: &str, include_ephemeral: bool| {
            let mut root = AomNode::new(1, Role::Document).with_name("Hardening Page");
            root.attributes
                .insert("url".into(), "https://beta.local/fixture".into());
            let mut h1 = AomNode::new(2, Role::Heading { level: 1 }).with_name("Top Banner");
            h1.attributes.insert("dom_id".into(), "h1-top".into());
            let mut counter_box = AomNode::new(3, Role::Generic).with_name("Counter Box");
            counter_box
                .attributes
                .insert("dom_id".into(), "counter-box".into());
            counter_box
                .children
                .push(AomNode::new(4, Role::Text).with_name(counter));
            let mut target = AomNode::new(5, Role::Button).with_name("Open Settings Dialog");
            target
                .attributes
                .insert("dom_id".into(), "btn-open-dialog".into());
            root.children.push(h1);
            root.children.push(counter_box);
            if include_ephemeral {
                let mut eph = AomNode::new(6, Role::Button).with_name("Ephemeral Action");
                eph.attributes.insert("dom_id".into(), "btn-eph".into());
                root.children.push(eph);
            }
            root.children.push(target);
            root
        };

        let doc1 = make_doc("Count: 0", true);
        let id1 = DocumentIdentity::from_root(&att.app, "tab-1", None, &doc1);
        assert_eq!(
            rt.handle_document_tree_sync(
                &att.app,
                att.app_epoch,
                id1.clone(),
                1001,
                10,
                &doc1,
                true,
                false,
            ),
            EventDisposition::ProcessedSpoken
        );

        // Move virtual cursor to "Open Settings Dialog" (non-zero line).
        let open_line = rt
            .engine()
            .cursor
            .buffer
            .lines
            .iter()
            .position(|l| l.text.contains("Open Settings Dialog"))
            .unwrap_or(0);
        assert!(open_line > 0);
        rt.engine_mut().cursor.move_to_line(open_line);

        // 1. Bounded incremental subtree patch preserves cursor on "Open Settings Dialog".
        let mut patched_box = AomNode::new(3, Role::Generic).with_name("Counter Box");
        patched_box
            .attributes
            .insert("dom_id".into(), "counter-box".into());
        patched_box
            .children
            .push(AomNode::new(4, Role::Text).with_name("Count: 1"));
        let patch_res = rt.handle_document_subtree_patch(
            &att.app,
            att.app_epoch,
            &id1,
            "dom_id",
            "counter-box",
            patched_box,
            1002,
            20,
        );
        assert_eq!(patch_res, Ok(EventDisposition::ProcessedMetadataOnly));
        assert!(rt
            .engine()
            .cursor
            .current_line()
            .contains("Open Settings Dialog"));
        assert_eq!(rt.document_sync().metrics().incremental_patches_applied, 1);
        assert_eq!(rt.document_sync().metrics().cursor_preserved_exact, 1);

        // 2. Nested modal stack: Page ("Open Settings Dialog") -> Dialog A -> Dialog B -> unwind!
        let d_outer = ModalDialogDescriptor::new("dlg-outer", "Settings");
        let d_inner = ModalDialogDescriptor::new("dlg-inner", "Confirm Delete");
        assert_eq!(
            rt.handle_web_dialog_stack(att.app_epoch, std::slice::from_ref(&d_outer)),
            EventDisposition::ProcessedSpoken
        );
        // Move cursor inside outer dialog (e.g., line 0) before opening nested dialog.
        rt.engine_mut().cursor.move_to_line(0);
        assert_eq!(
            rt.handle_web_dialog_stack(att.app_epoch, &[d_outer.clone(), d_inner]),
            EventDisposition::ProcessedSpoken
        );
        assert_eq!(rt.modal_dialog_stack().depth(), 2);
        // Close nested dialog -> announces return to Settings.
        assert_eq!(
            rt.handle_web_dialog_stack(att.app_epoch, std::slice::from_ref(&d_outer)),
            EventDisposition::ProcessedSpoken
        );
        assert!(rt
            .speech()
            .sink()
            .spoken
            .last()
            .is_some_and(|s| s.contains("returned to Settings")));
        // Close outer dialog -> restores exact "Open Settings Dialog" line!
        assert_eq!(
            rt.handle_web_dialog_stack(att.app_epoch, &[]),
            EventDisposition::ProcessedSpoken
        );
        assert_eq!(rt.modal_dialog_stack().depth(), 0);
        assert!(rt
            .engine()
            .cursor
            .current_line()
            .contains("Open Settings Dialog"));

        // 3. Causal live region: identical "Saved" text triggered by distinct user actions MUST speak twice!
        let mut status = LiveRegionEvent::new("Saved", allaloud_core::event::Politeness::Polite);
        status.region_id = Some("save-status".into());
        let act1 = rt.note_user_action();
        assert_eq!(
            rt.handle_native_live_region_causal(
                &att.app,
                att.app_epoch,
                att.subscription_id,
                1000,
                Admission::Ordinary,
                LiveRegionCausality::CausalEvent {
                    event_seq: 1,
                    user_action_epoch: act1,
                },
                status.clone(),
            ),
            EventDisposition::ProcessedSpoken
        );
        // Duplicate OS fire within 20 ms for same user action dedupes.
        assert_eq!(
            rt.handle_native_live_region_causal(
                &att.app,
                att.app_epoch,
                att.subscription_id,
                1020,
                Admission::Ordinary,
                LiveRegionCausality::CausalEvent {
                    event_seq: 2,
                    user_action_epoch: act1,
                },
                status.clone(),
            ),
            EventDisposition::Deduplicated
        );
        // Distinct second user click producing identical "Saved" MUST speak!
        let act2 = rt.note_user_action();
        assert_eq!(
            rt.handle_native_live_region_causal(
                &att.app,
                att.app_epoch,
                att.subscription_id,
                1030,
                Admission::Ordinary,
                LiveRegionCausality::CausalEvent {
                    event_seq: 3,
                    user_action_epoch: act2,
                },
                status,
            ),
            EventDisposition::ProcessedSpoken
        );
        assert_eq!(rt.document_sync().metrics().causal_live_regions_spoken, 2);

        // 4. Rapid tab switch (different URL) resets cursor to top & announces new tab title.
        let mut tab2 = AomNode::new(1, Role::Document).with_name("Second Tab");
        tab2.attributes
            .insert("url".into(), "https://beta.local/other-tab".into());
        tab2.children
            .push(AomNode::new(2, Role::Heading { level: 1 }).with_name("Tab Two Heading"));
        let id2 = DocumentIdentity::from_root(&att.app, "tab-2", None, &tab2);
        assert_eq!(
            rt.handle_document_tree_sync(
                &att.app,
                att.app_epoch,
                id2,
                2001,
                1100,
                &tab2,
                true,
                false,
            ),
            EventDisposition::ProcessedSpoken
        );
        assert_eq!(rt.engine().cursor.current_line_index(), 0);
        assert!(rt
            .speech()
            .sink()
            .spoken
            .last()
            .is_some_and(|s| s.contains("Second Tab")));
        Ok(())
    }

    #[test]
    fn say_selection_never_triggers_say_all_and_native_say_all_ignores_stale_web_buffer(
    ) -> Result<(), LifecycleError> {
        let mut rt = make_runtime(Some(sample_app()))?;
        let Some(att) = rt.active_attachment().cloned() else {
            return Ok(());
        };

        // 1. Browse a web document so engine.cursor.buffer holds web lines.
        let mut web = AomNode::new(1, Role::Document).with_name("News Site");
        web.children
            .push(AomNode::new(2, Role::Heading { level: 1 }).with_name("Stale Web Headline"));
        let _ = rt.handle_document_tree(&att.app, att.app_epoch, 55, 100, &web, true);
        assert!(rt.is_web_browse_mode());

        // 2. Exit web mode into a native editor (TextEdit/Notepad) with selected text.
        rt.exit_web_document_mode();
        assert!(!rt.is_web_browse_mode());
        let tc = TextContext {
            text: "Alpha selected phrase omega\nSecond line of native editor".into(),
            caret: 14,
            selection: Some((6, 21)),
            font: None,
            word: None,
            misspelled: Vec::new(),
            structure: None,
            line: None,
        };
        let mut focus = FocusEvent::new(Role::Edit).with_name("Document");
        focus.text = Some(tc.clone());
        let _ = rt.handle_native_focus(
            &att.app,
            att.app_epoch,
            att.subscription_id,
            777,
            1,
            110,
            Admission::Ordinary,
            focus,
        );
        let _ = rt.handle_native_text_context(
            &att.app,
            att.app_epoch,
            att.subscription_id,
            777,
            2,
            120,
            Admission::Ordinary,
            tc,
            false,
        );
        rt.speech_mut().sink_mut().spoken.clear();

        // 3. Press Insert+Shift+Down (SaySelectedText): MUST speak selection, NOT start SayAll!
        let sel_key = KeyEvent::new(
            allaloud_core::input::Key::DownArrow,
            allaloud_core::input::Modifiers {
                insert: true,
                shift: true,
                ..allaloud_core::input::Modifiers::none()
            },
            true,
        );
        let outcome = rt.handle_key_command_with_decision(
            att.app_epoch,
            att.target_generation,
            777,
            3,
            &sel_key,
        );
        assert_eq!(outcome.disposition, EventDisposition::ProcessedSpoken);
        assert!(
            !rt.say_all().is_active(),
            "Insert+Shift+Down must NOT start Say All"
        );
        assert!(
            rt.speech()
                .sink()
                .spoken
                .iter()
                .any(|s| s.contains("selected phrase")),
            "expected selection speech, got {:?}",
            rt.speech().sink().spoken
        );

        // 4. Press unmodified Insert+Down (SayAll) in NativeControl: MUST read native text,
        // NEVER the stale "Stale Web Headline" from the previously visited web buffer!
        rt.speech_mut().sink_mut().spoken.clear();
        let say_all_key = KeyEvent::new(
            allaloud_core::input::Key::DownArrow,
            allaloud_core::input::Modifiers {
                insert: true,
                ..allaloud_core::input::Modifiers::none()
            },
            true,
        );
        let out = rt.handle_key_command_with_decision(
            att.app_epoch,
            att.target_generation,
            777,
            4,
            &say_all_key,
        );
        assert_eq!(out.disposition, EventDisposition::ProcessedSpoken);
        assert!(rt.say_all().is_active());
        assert!(
            rt.speech()
                .sink()
                .spoken
                .iter()
                .all(|s| !s.contains("Stale Web Headline")),
            "Native Say All leaked stale web buffer: {:?}",
            rt.speech().sink().spoken
        );
        assert!(
            rt.speech()
                .sink()
                .spoken
                .iter()
                .any(|s| s.contains("phrase omega") || s.contains("Alpha selected")),
            "expected native editor text in Say All, got {:?}",
            rt.speech().sink().spoken
        );
        Ok(())
    }

    #[test]
    fn web_cursor_sync_audio_device_recovery_rate_clock_and_page_summary(
    ) -> Result<(), LifecycleError> {
        let mut rt = make_runtime(Some(sample_app()))?;
        let Some(att) = rt.active_attachment().cloned() else {
            return Ok(());
        };

        // 1. Build web page with ordinary button + protected password field + table + landmark.
        let mut page = AomNode::new(1, Role::Document).with_name("Portal Home");
        page.children
            .push(AomNode::new(2, Role::Heading { level: 1 }).with_name("Welcome"));
        let mut nav = AomNode::new(
            3,
            Role::Landmark {
                landmark_type: "navigation".into(),
            },
        );
        nav.children.push(
            AomNode::new(
                4,
                Role::Link {
                    href: Some("https://example.local".into()),
                },
            )
            .with_name("Docs"),
        );
        page.children.push(nav);
        let mut btn = AomNode::new(5, Role::Button).with_name("Submit Report");
        btn.attributes
            .insert("macos_element_hash".into(), "424242".into());
        btn.attributes
            .insert("uia_runtime_id".into(), "42,7,99".into());
        page.children.push(btn);
        let mut pwd = AomNode::new(6, Role::Edit).with_name("SecretPasswordCanary");
        pwd.attributes.insert("password".into(), "true".into());
        pwd.attributes
            .insert("macos_element_hash".into(), "999999".into());
        page.children.push(pwd);
        page.children.push(AomNode::new(7, Role::Table));

        let _ = rt.handle_document_tree(&att.app, att.app_epoch, 901, 100, &page, true);
        assert_eq!(rt.engine().cursor.current_line_index(), 0);

        // Sync via macOS element hash moves cursor onto "Submit Report".
        assert!(rt.sync_virtual_cursor_to_native_focus(Some(424242), None, &Role::Button, None));
        assert!(rt
            .current_virtual_node_info()
            .is_some_and(|n| n.name.as_deref() == Some("Submit Report")));

        // Sync MUST refuse protected password nodes.
        assert!(!rt.sync_virtual_cursor_to_native_focus(
            Some(999999),
            None,
            &Role::Edit,
            Some("SecretPasswordCanary")
        ));

        // Page summary announces exact non-sensitive counts and NEVER leaks password canary.
        rt.speech_mut().sink_mut().spoken.clear();
        assert_eq!(
            rt.announce_page_summary(),
            EventDisposition::ProcessedSpoken
        );
        let summary = rt
            .speech()
            .sink()
            .spoken
            .last()
            .cloned()
            .unwrap_or_default();
        assert!(summary.contains("Portal Home"), "{summary}");
        assert!(summary.contains("1 heading"), "{summary}");
        assert!(summary.contains("1 link"), "{summary}");
        assert!(summary.contains("1 landmark"), "{summary}");
        assert!(summary.contains("2 form controls"), "{summary}");
        assert!(summary.contains("1 table"), "{summary}");
        assert!(!summary.contains("SecretPasswordCanary"), "{summary}");

        // 2. Live speech rate adjustment clamps cleanly and reloads pipeline settings.
        rt.speech_mut().sink_mut().spoken.clear();
        let before_rate = rt.speech().settings().rate;
        assert_eq!(rt.adjust_speech_rate(2), EventDisposition::ProcessedSpoken);
        assert_eq!(
            rt.speech().settings().rate,
            (before_rate + 2).clamp(-10, 10)
        );
        assert_eq!(
            rt.adjust_speech_rate(100),
            EventDisposition::ProcessedSpoken
        );
        assert_eq!(rt.speech().settings().rate, 10);
        assert_eq!(rt.adjust_speech_rate(1), EventDisposition::ProcessedSpoken);
        assert!(rt
            .speech()
            .sink()
            .spoken
            .last()
            .is_some_and(|s| s.contains("Maximum speech rate")));

        // 3. Single press announces time; double press within 1500ms announces date.
        let fixed = FixedClock::new(
            LocalDateTime {
                year: 2026,
                month: 12,
                day: 30,
                hour: 20,
                minute: 45,
                second: 0,
            },
            LocaleFormats::en_us(),
        );
        rt.set_clock(Box::new(fixed));
        rt.speech_mut().sink_mut().spoken.clear();
        assert_eq!(
            rt.announce_time_or_date(10_000),
            EventDisposition::ProcessedSpoken
        );
        assert_eq!(
            rt.speech().sink().spoken.last().map(String::as_str),
            Some("8:45 PM")
        );
        assert_eq!(
            rt.announce_time_or_date(10_500),
            EventDisposition::ProcessedSpoken
        );
        assert_eq!(
            rt.speech().sink().spoken.last().map(String::as_str),
            Some("Wednesday, December 30, 2026")
        );

        // 4. Audio-device epoch change detected automatically in poll_environment().
        let before_dev = rt.runtime_metrics().audio_device_changes_handled;
        rt.speech_mut().sink_mut().dev_epoch = rt.speech().sink().dev_epoch.saturating_add(1);
        rt.poll_environment();
        assert_eq!(
            rt.runtime_metrics().audio_device_changes_handled,
            before_dev + 1
        );
        Ok(())
    }

    #[test]
    fn cursor_sync_refuses_ambiguous_ids_and_stale_revisions_and_tracks_node_id(
    ) -> Result<(), LifecycleError> {
        let mut rt = make_runtime(Some(sample_app()))?;
        let Some(att) = rt.active_attachment().cloned() else {
            return Err(LifecycleError::InvalidStateTransition);
        };

        let mut page = AomNode::new(1, Role::Document).with_name("Disambiguation Fixture");
        let mut link1 = AomNode::new(2, Role::Link { href: None }).with_name("Learn More");
        link1
            .attributes
            .insert("macos_element_hash".into(), "777".into());
        let mut link2 = AomNode::new(3, Role::Link { href: None }).with_name("Learn More");
        link2
            .attributes
            .insert("macos_element_hash".into(), "777".into());
        let mut unique_btn = AomNode::new(4, Role::Button).with_name("Checkout");
        unique_btn
            .attributes
            .insert("dom_id".into(), "btn-checkout".into());
        unique_btn
            .attributes
            .insert("macos_element_hash".into(), "909".into());
        page.children = vec![link1, link2, unique_btn];

        let _ = rt.handle_document_tree(&att.app, att.app_epoch, 501, 10, &page, false);
        let rev = rt.document_sync().doc_revision();
        let start_offset = rt.engine().cursor.offset;

        // Colliding AX hash MUST refuse and NOT move cursor!
        assert_eq!(
            rt.sync_virtual_cursor_verified(
                att.app_epoch,
                Some(rev),
                None,
                Some(777),
                None,
                &Role::Link { href: None },
                Some("Learn More"),
            ),
            CursorSyncOutcome::AmbiguousIdentity { matches: 2 }
        );
        assert_eq!(rt.engine().cursor.offset, start_offset);

        // Ambiguous duplicate (role, name) without unique ID MUST refuse!
        assert_eq!(
            rt.sync_virtual_cursor_verified(
                att.app_epoch,
                Some(rev),
                None,
                None,
                None,
                &Role::Link { href: None },
                Some("Learn More"),
            ),
            CursorSyncOutcome::AmbiguousIdentity { matches: 2 }
        );

        // Stale document revision MUST refuse!
        assert_eq!(
            rt.sync_virtual_cursor_verified(
                att.app_epoch,
                Some(rev + 99),
                Some("btn-checkout"),
                Some(909),
                None,
                &Role::Button,
                Some("Checkout"),
            ),
            CursorSyncOutcome::StaleEpochOrDocument
        );

        // Exact unique match updates BOTH offset and current_node_id!
        let synced = rt.sync_virtual_cursor_verified(
            att.app_epoch,
            Some(rev),
            Some("btn-checkout"),
            Some(909),
            None,
            &Role::Button,
            Some("Checkout"),
        );
        assert!(matches!(
            synced,
            CursorSyncOutcome::Synced { node_id: 4, .. }
        ));
        assert_eq!(rt.engine().cursor.current_node_id, Some(4));
        Ok(())
    }

    #[test]
    fn text_context_race_never_leaks_prior_selection_and_multilingual_rate_and_honest_clock(
    ) -> Result<(), LifecycleError> {
        let mut rt = make_runtime(Some(sample_app()))?;
        let Some(att) = rt.active_attachment().cloned() else {
            return Err(LifecycleError::InvalidStateTransition);
        };

        // 1. Without a native clock, announce_time_or_date MUST NOT mislabel UTC as local time!
        rt.speech_mut().sink_mut().spoken.clear();
        assert_eq!(
            rt.announce_time_or_date(5_000),
            EventDisposition::ProcessedSpoken
        );
        assert_eq!(
            rt.speech().sink().spoken.last().map(String::as_str),
            Some("Local clock unavailable.")
        );

        // 2. Hebrew & Russian localized clock + messages.
        let fixed = FixedClock::new(
            LocalDateTime {
                year: 2026,
                month: 12,
                day: 30,
                hour: 20,
                minute: 45,
                second: 0,
            },
            LocaleFormats::en_us(),
        );
        rt.set_clock(Box::new(fixed));
        rt.set_ui_locale(Some(UiLocale::He));
        let _ = rt.announce_time_or_date(20_000);
        assert_eq!(
            rt.speech().sink().spoken.last().map(String::as_str),
            Some("20:45")
        );
        let _ = rt.announce_time_or_date(20_400);
        assert!(rt
            .speech()
            .sink()
            .spoken
            .last()
            .is_some_and(|s| s.contains("דצמבר")));

        rt.set_ui_locale(Some(UiLocale::Ru));
        let _ = rt.announce_time_or_date(30_000);
        let _ = rt.announce_time_or_date(30_400);
        assert!(rt
            .speech()
            .sink()
            .spoken
            .last()
            .is_some_and(|s| s.contains("декабря")));
        rt.set_ui_locale(None);

        // 3. Multilingual Auto mode rate update MUST reach the native sink's submitted rate!
        let ml_voice = VoiceSettings {
            rate: 0,
            multilingual: Some(
                allaloud_core::settings::multilingual::MultilingualSettings {
                    mode: ConfigMode::Auto,
                    default_language: allaloud_core::settings::multilingual::Language::English,
                    fallback_language: Some(
                        allaloud_core::settings::multilingual::Language::English,
                    ),
                    voices: allaloud_core::settings::multilingual::LanguageVoices {
                        english: Some(allaloud_core::settings::multilingual::VoiceChoice {
                            provider: Provider::MacAvSpeech,
                            id: "en-local".into(),
                            rate: 0,
                        }),
                        hebrew: Some(allaloud_core::settings::multilingual::VoiceChoice {
                            provider: Provider::MacAvSpeech,
                            id: "he-local".into(),
                            rate: 1,
                        }),
                        russian: Some(allaloud_core::settings::multilingual::VoiceChoice {
                            provider: Provider::MacAvSpeech,
                            id: "ru-local".into(),
                            rate: -1,
                        }),
                    },
                },
            ),
            ..VoiceSettings::default()
        };
        let _ = rt.reload_settings(ml_voice);
        rt.speech_mut().sink_mut().submitted_rates.clear();
        let (disp, updated) = rt.adjust_speech_rate_with_settings(2);
        assert_eq!(disp, EventDisposition::ProcessedSpoken);
        let Some(updated_voice) = updated else {
            return Err(LifecycleError::InvalidStateTransition);
        };
        assert_eq!(updated_voice.rate, 2);
        let ml = updated_voice
            .multilingual
            .as_ref()
            .ok_or(LifecycleError::InvalidStateTransition)?;
        assert_eq!(ml.voices.english.as_ref().map(|v| v.rate), Some(2));
        assert_eq!(ml.voices.hebrew.as_ref().map(|v| v.rate), Some(3));
        assert_eq!(ml.voices.russian.as_ref().map(|v| v.rate), Some(1));
        assert_eq!(
            rt.speech().sink().submitted_rates.last().copied(),
            Some(2),
            "updated rate must reach the active native speech sink in Multilingual Auto mode!"
        );

        // 4. Fresh TextContext race: clear_stale_native_text() prevents prior control's
        //    selection from leaking when fresh observation fails or focus shifts!
        let prior_tc = TextContext {
            text: "SecretPriorBuffer".into(),
            caret: 6,
            selection: Some((0, 17)),
            font: None,
            word: None,
            misspelled: Vec::new(),
            structure: None,
            line: None,
        };
        let mut edit_focus = FocusEvent::new(Role::Edit).with_name("Notes");
        edit_focus.text = Some(prior_tc.clone());
        let _ = rt.handle_native_focus(
            &att.app,
            att.app_epoch,
            att.subscription_id,
            500,
            1,
            100,
            Admission::Ordinary,
            edit_focus,
        );
        let _ = rt.handle_native_text_context(
            &att.app,
            att.app_epoch,
            att.subscription_id,
            500,
            2,
            110,
            Admission::Ordinary,
            prior_tc,
            false,
        );
        rt.clear_stale_native_text();
        rt.speech_mut().sink_mut().spoken.clear();
        let sel_key = KeyEvent::new(
            Key::DownArrow,
            Modifiers {
                insert: true,
                shift: true,
                ..Modifiers::none()
            },
            true,
        );
        let _ = rt.handle_key_command_with_decision(
            att.app_epoch,
            att.target_generation,
            500,
            3,
            &sel_key,
        );
        assert!(
            rt.speech()
                .sink()
                .spoken
                .iter()
                .all(|s| !s.contains("SecretPriorBuffer")),
            "stale cached selection leaked after clear_stale_native_text: {:?}",
            rt.speech().sink().spoken
        );

        // 5. Repeated audio-device changes + transient device failure + recovery!
        rt.speech_mut().sink_mut().fail_device_changes = 1;
        rt.speech_mut().sink_mut().dev_epoch = 2;
        rt.poll_environment();
        assert_eq!(rt.runtime_metrics().audio_device_changes_handled, 1);
        rt.speech_mut().sink_mut().dev_epoch = 3;
        rt.poll_environment();
        assert_eq!(rt.runtime_metrics().audio_device_changes_handled, 2);
        assert_eq!(
            rt.announce_session_status("Audio recovered"),
            EventDisposition::ProcessedSpoken
        );
        Ok(())
    }

    #[test]
    fn pause_resume_clipboard_privacy_and_ime_composition_boundaries() -> Result<(), String> {
        let mut rt = make_runtime(Some(AppIdentity {
            pid: 10,
            launch_epoch_ms: 1,
            app_id: "TextEdit".into(),
        }))
        .map_err(|e| format!("{e:?}"))?;
        let att = rt.active_attachment().cloned().ok_or("missing att")?;

        // 1. Clipboard cues speak localized EN/HE/RU on ordinary controls and stay strictly silent on protected.
        rt.speech_mut().sink_mut().spoken.clear();
        assert_eq!(
            rt.announce_clipboard_action(ClipboardAction::Copy, Admission::Ordinary),
            EventDisposition::ProcessedSpoken
        );
        assert!(rt.speech().sink().spoken.iter().any(|s| s == "Copied"));
        rt.speech_mut().sink_mut().spoken.clear();
        assert_eq!(
            rt.announce_clipboard_action(ClipboardAction::Paste, Admission::Protected),
            EventDisposition::DroppedProtected
        );
        assert!(rt.speech().sink().spoken.is_empty());

        rt.set_ui_locale(Some(UiLocale::He));
        assert_eq!(
            rt.announce_clipboard_action(ClipboardAction::Cut, Admission::Ordinary),
            EventDisposition::ProcessedSpoken
        );
        assert!(rt.speech().sink().spoken.iter().any(|s| s == "נגזר"));
        rt.set_ui_locale(Some(UiLocale::Ru));
        assert_eq!(
            rt.announce_clipboard_action(ClipboardAction::Undo, Admission::Ordinary),
            EventDisposition::ProcessedSpoken
        );
        assert!(rt.speech().sink().spoken.iter().any(|s| s == "Отменено"));
        rt.set_ui_locale(None);

        // 2. IME composition suppresses intermediate pre-edit echo and announces committed text cleanly.
        rt.speech_mut().sink_mut().spoken.clear();
        let mut edit_ev = FocusEvent::new(Role::Edit);
        edit_ev.name = Some("Notes".into());
        let _ = rt.handle_native_focus(
            &att.app,
            att.app_epoch,
            att.subscription_id,
            701,
            1,
            100,
            Admission::Ordinary,
            edit_ev,
        );
        rt.speech_mut().sink_mut().spoken.clear();
        rt.set_ime_composing(true);
        assert!(rt.is_ime_composing());
        let pre_edit = TextContext {
            text: "ש".into(),
            caret: 1,
            selection: None,
            font: None,
            word: None,
            misspelled: Vec::new(),
            structure: None,
            line: Some((0, 1)),
        };
        assert_eq!(
            rt.handle_native_text_context(
                &att.app,
                att.app_epoch,
                att.subscription_id,
                701,
                2,
                120,
                Admission::Ordinary,
                pre_edit,
                false,
            ),
            EventDisposition::ProcessedMetadataOnly
        );
        assert!(rt.speech().sink().spoken.is_empty());

        rt.set_ime_composing(false);
        let committed = TextContext {
            text: "שלום".into(),
            caret: 4,
            selection: None,
            font: None,
            word: None,
            misspelled: Vec::new(),
            structure: None,
            line: Some((0, 4)),
        };
        let _ = rt.handle_native_text_context(
            &att.app,
            att.app_epoch,
            att.subscription_id,
            701,
            3,
            140,
            Admission::Ordinary,
            committed,
            false,
        );
        assert!(!rt.speech().sink().spoken.is_empty());

        // 3. Pause revokes keyboard authority fail-open and silences focus/keys until Resume.
        rt.speech_mut().sink_mut().spoken.clear();
        assert!(rt.toggle_pause_reading());
        assert!(rt.is_paused());
        assert!(rt.lifecycle().input_safety().is_fail_open());
        assert!(rt
            .speech()
            .sink()
            .spoken
            .iter()
            .any(|s| s.contains("paused")));
        rt.speech_mut().sink_mut().spoken.clear();
        let mut paused_ev = FocusEvent::new(Role::Button);
        paused_ev.name = Some("Ignored While Paused".into());
        assert_eq!(
            rt.handle_native_focus(
                &att.app,
                att.app_epoch,
                att.subscription_id,
                702,
                4,
                200,
                Admission::Ordinary,
                paused_ev,
            ),
            EventDisposition::DroppedInactiveState
        );
        assert_eq!(
            rt.announce_clipboard_action(ClipboardAction::Copy, Admission::Ordinary),
            EventDisposition::DroppedInactiveState
        );
        assert!(rt.speech().sink().spoken.is_empty());

        // Resume restores normal reading.
        assert!(!rt.toggle_pause_reading());
        assert!(!rt.is_paused());
        assert!(rt
            .speech()
            .sink()
            .spoken
            .iter()
            .any(|s| s.contains("resumed")));
        Ok(())
    }

    #[test]
    fn say_all_tracks_virtual_cursor_supports_pause_resume_skip_and_bounds_huge_docs(
    ) -> Result<(), String> {
        let mut rt = make_runtime(Some(AppIdentity {
            pid: 22,
            launch_epoch_ms: 1,
            app_id: "Browser".into(),
        }))
        .map_err(|e| format!("{e:?}"))?;
        let att = rt.active_attachment().cloned().ok_or("missing att")?;

        // Build a multilingual EN/HE/RU document with numbers, punctuation, bidi & combining marks.
        let mut doc = AomNode::new(0, Role::Document);
        doc.name = Some("Multilingual Report".into());
        let make_p = |pid: usize, s: &str| {
            let mut p = AomNode::new(pid, Role::Heading { level: 2 });
            p.name = Some(s.into());
            p
        };
        doc.children = vec![
            make_p(1, "Line 1: English 42.5% summary."),
            make_p(2, "שורה 2: שלום עולם 2026!"),
            make_p(3, "Строка 3: Привет мир, A😀e\u{0301}."),
        ];

        let doc_id = DocumentIdentity::from_root(&att.app, "win1", None, &doc);
        let _ = rt.handle_document_tree_sync(
            &att.app,
            att.app_epoch,
            doc_id,
            101,
            10,
            &doc,
            false,
            false,
        );
        rt.speech_mut().sink_mut().spoken.clear();

        // Start Say All from offset 0 -> speaks Line 1 and syncs cursor.
        assert_eq!(
            rt.start_say_all(att.app_epoch, None),
            EventDisposition::ProcessedSpoken
        );
        assert!(rt.say_all().is_active());
        assert_eq!(rt.say_all().lines_spoken(), 1);
        let line1_off = rt.engine().cursor.offset;

        // Complete Line 1 -> advances to Line 2 and moves VirtualCursor.offset forward!
        use crate::speech::multilingual::NativeCallbackKind;
        let (sid1, ep1) = rt.speech().sink().last_stream.ok_or("missing stream 1")?;
        let _ = rt.on_speech_callback(NativeCallback {
            stream_id: sid1,
            output_epoch: ep1,
            kind: NativeCallbackKind::Started,
        });
        let _ = rt.on_speech_callback(NativeCallback {
            stream_id: sid1,
            output_epoch: ep1,
            kind: NativeCallbackKind::Finished,
        });
        let _ = rt.on_speech_callback(NativeCallback {
            stream_id: sid1,
            output_epoch: ep1,
            kind: NativeCallbackKind::BackingReleased,
        });
        assert_eq!(rt.say_all().lines_spoken(), 2);
        let line2_off = rt.engine().cursor.offset;
        assert!(
            line2_off > line1_off,
            "VirtualCursor.offset must advance with Say All progress ({line1_off} -> {line2_off})"
        );

        // Pause Say All -> stale completion MUST NOT advance to Line 3!
        let (sid2, ep2) = rt.speech().sink().last_stream.ok_or("missing stream 2")?;
        assert!(rt.pause_say_all());
        assert!(rt.say_all().is_paused());
        let _ = rt.on_speech_callback(NativeCallback {
            stream_id: sid2,
            output_epoch: ep2,
            kind: NativeCallbackKind::Finished,
        });
        assert_eq!(rt.say_all().lines_spoken(), 2);
        assert_eq!(rt.engine().cursor.offset, line2_off);

        // Resume Say All -> re-speaks paused Line 2 cleanly.
        assert_eq!(rt.resume_say_all(), EventDisposition::ProcessedSpoken);
        assert!(!rt.say_all().is_paused());

        // Skip forward to Line 3, then skip backward to Line 2!
        assert_eq!(rt.skip_say_all(true), EventDisposition::ProcessedSpoken);
        let line3_off = rt.engine().cursor.offset;
        assert!(line3_off > line2_off);
        assert_eq!(rt.skip_say_all(false), EventDisposition::ProcessedSpoken);
        assert_eq!(rt.engine().cursor.offset, line2_off);

        // Ownership-transfer explicit source must not truncate 600 lines.
        let huge: Vec<String> = (0..600).map(|i| format!("Paragraph {i}")).collect();
        assert_eq!(
            rt.start_say_all(att.app_epoch, Some(huge)),
            EventDisposition::ProcessedSpoken
        );
        assert!(!rt.say_all().was_truncated());
        assert_eq!(rt.say_all().remaining(), 599);
        for i in 0..600 {
            assert_eq!(
                rt.say_all().current_entry().map(|e| e.text.clone()),
                Some(format!("Paragraph {i}"))
            );
            assert_eq!(
                complete_current_say_all(&mut rt)?,
                CallbackOutcome::UtteranceCompleted
            );
        }
        assert!(!rt.say_all().is_active());
        Ok(())
    }

    fn complete_current_say_all(
        rt: &mut NativeReaderRuntime<TestDiscovery, TestSubs, TestSafety, RecordingSink>,
    ) -> Result<CallbackOutcome, String> {
        use crate::speech::multilingual::NativeCallbackKind;
        let (stream_id, output_epoch) = rt
            .speech()
            .sink()
            .last_stream
            .ok_or("missing active stream")?;
        for kind in [NativeCallbackKind::Started, NativeCallbackKind::Finished] {
            assert_eq!(
                rt.on_speech_callback(NativeCallback {
                    stream_id,
                    output_epoch,
                    kind
                }),
                CallbackOutcome::Accepted
            );
        }
        Ok(rt.on_speech_callback(NativeCallback {
            stream_id,
            output_epoch,
            kind: NativeCallbackKind::BackingReleased,
        }))
    }

    #[test]
    fn say_all_streams_every_virtual_line_without_a_copy_and_retires_on_revision(
    ) -> Result<(), String> {
        let mut rt = make_runtime(Some(AppIdentity {
            pid: 24,
            launch_epoch_ms: 1,
            app_id: "Large Browser".into(),
        }))
        .map_err(|e| format!("{e:?}"))?;
        let att = rt
            .active_attachment()
            .cloned()
            .ok_or("missing attachment")?;
        let mut doc = AomNode::new(0, Role::Document);
        doc.children = (1..=10_000)
            .map(|i| {
                let mut node = AomNode::new(i, Role::Heading { level: 2 });
                node.name = Some(format!("Line {i:05}"));
                node
            })
            .collect();
        let identity = DocumentIdentity::from_root(&att.app, "large", None, &doc);
        let _ = rt.handle_document_tree_sync(
            &att.app,
            att.app_epoch,
            identity.clone(),
            1,
            10,
            &doc,
            false,
            false,
        );
        let count = rt.engine().cursor.buffer.lines.len();
        assert!(
            count > 10_000 - 1,
            "fixture must actually exceed old cap: {count}"
        );
        assert_eq!(
            rt.start_say_all(att.app_epoch, None),
            EventDisposition::ProcessedSpoken
        );
        let mut completed = 0;
        for i in 0..count {
            let expected = rt.engine().cursor.line_text(i).ok_or("line missing")?;
            if expected.trim().is_empty() {
                continue;
            }
            let entry = rt.say_all().current_entry().ok_or("early end")?;
            assert_eq!(entry.line_index, Some(i));
            assert_eq!(entry.text, expected);
            assert_eq!(entry.buffer_offset, Some(rt.engine().cursor.offset));
            assert!(matches!(rt.say_all.source, SayAllSource::Virtual { .. }));
            assert!(rt.say_all.history.len() + rt.say_all.replay.len() <= MAX_SAY_ALL_HISTORY);
            assert_eq!(
                complete_current_say_all(&mut rt)?,
                CallbackOutcome::UtteranceCompleted
            );
            completed += 1;
            // Keep the recording test sink bounded independently of the reader.
            rt.speech_mut().sink_mut().spoken.clear();
        }
        assert!(!rt.say_all().is_active());
        assert_eq!(rt.say_all().lines_spoken(), completed);
        assert!(!rt.say_all().was_truncated());

        assert_eq!(
            rt.start_say_all(att.app_epoch, Some(vec!["one".into(), "two".into()])),
            EventDisposition::ProcessedSpoken
        );
        let old = rt
            .speech()
            .sink()
            .last_stream
            .ok_or("missing stale stream")?;
        let _ = rt.handle_document_tree_sync(
            &att.app,
            att.app_epoch,
            identity,
            2,
            20,
            &doc,
            false,
            false,
        );
        assert!(
            !rt.say_all().is_active(),
            "same document revision must retire source"
        );
        assert_eq!(
            rt.on_speech_callback(NativeCallback {
                stream_id: old.0,
                output_epoch: old.1,
                kind: crate::speech::multilingual::NativeCallbackKind::BackingReleased
            }),
            CallbackOutcome::RejectedStale
        );
        Ok(())
    }

    #[test]
    fn say_all_unrelated_utterance_cannot_advance_cursor_or_skip_line() -> Result<(), String> {
        let mut rt = make_runtime(Some(AppIdentity {
            pid: 26,
            launch_epoch_ms: 1,
            app_id: "Browser".into(),
        }))
        .map_err(|e| format!("{e:?}"))?;
        let att = rt
            .active_attachment()
            .cloned()
            .ok_or("missing attachment")?;
        let mut doc = AomNode::new(0, Role::Document);
        doc.children = (1..=3)
            .map(|i| AomNode::new(i, Role::Heading { level: 2 }).with_name(format!("Line {i}")))
            .collect();
        let _ = rt.handle_document_tree(&att.app, att.app_epoch, 1, 1, &doc, false);
        assert_eq!(
            rt.start_say_all(att.app_epoch, None),
            EventDisposition::ProcessedSpoken
        );
        let start = rt.engine().cursor.offset;
        // Key release must not cancel continuous reading.
        let release = KeyEvent::new(
            allaloud_core::input::Key::DownArrow,
            allaloud_core::input::Modifiers {
                insert: true,
                ..allaloud_core::input::Modifiers::none()
            },
            false,
        );
        let _ = rt.handle_key_command_with_decision(
            att.app_epoch,
            att.target_generation,
            1,
            2,
            &release,
        );
        assert!(rt.say_all().is_active());
        let _ = rt
            .speech_mut()
            .enqueue(
                SpeechKind::Ordinary,
                Admission::Ordinary,
                "Polite alert",
                &[],
                &[],
                None,
                false,
            )
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(
            complete_current_say_all(&mut rt)?,
            CallbackOutcome::UtteranceCompleted
        );
        assert_eq!(rt.say_all().lines_spoken(), 2);
        let next_offset = rt
            .say_all()
            .current_entry()
            .and_then(|e| e.buffer_offset)
            .ok_or("next line missing")?;
        assert!(next_offset > start);
        assert_eq!(
            rt.engine().cursor.offset,
            start,
            "next line queued behind polite alert"
        );
        assert_eq!(
            complete_current_say_all(&mut rt)?,
            CallbackOutcome::UtteranceCompleted
        );
        assert_eq!(
            rt.say_all().lines_spoken(),
            2,
            "polite callback must not consume a line"
        );
        let (stream_id, output_epoch) = rt.speech().sink().last_stream.ok_or("line two missing")?;
        assert_eq!(
            rt.on_speech_callback(NativeCallback {
                stream_id,
                output_epoch,
                kind: crate::speech::multilingual::NativeCallbackKind::Started
            }),
            CallbackOutcome::Accepted
        );
        assert_eq!(rt.engine().cursor.offset, next_offset);
        assert_eq!(
            complete_current_say_all(&mut rt)?,
            CallbackOutcome::UtteranceCompleted
        );
        assert_eq!(rt.say_all().lines_spoken(), 3);
        Ok(())
    }

    #[test]
    fn say_all_native_unicode_boundaries_and_skip_ends() -> Result<(), String> {
        let mut rt = make_runtime(Some(AppIdentity {
            pid: 25,
            launch_epoch_ms: 1,
            app_id: "Editor".into(),
        }))
        .map_err(|e| format!("{e:?}"))?;
        let att = rt
            .active_attachment()
            .cloned()
            .ok_or("missing attachment")?;
        let mut focus = FocusEvent::new(Role::Edit);
        focus.text = Some(TextContext {
            text: "intro\r\nשלום\u{2028}\nПривет\u{2029}A😀e\u{0301}".into(),
            caret: 7,
            selection: None,
            font: None,
            word: None,
            misspelled: Vec::new(),
            structure: None,
            line: None,
        });
        let _ = rt.handle_native_focus(
            &att.app,
            att.app_epoch,
            att.subscription_id,
            1,
            1,
            1,
            Admission::Ordinary,
            focus,
        );
        assert_eq!(
            rt.start_say_all(att.app_epoch, None),
            EventDisposition::ProcessedSpoken
        );
        assert_eq!(
            rt.say_all().current_entry().map(|e| e.text.as_str()),
            Some("שלום")
        );
        assert!(rt.pause_say_all());
        assert_eq!(
            rt.skip_say_all(false),
            EventDisposition::ProcessedMetadataOnly
        );
        assert!(
            rt.say_all().is_paused(),
            "backward at beginning preserves pause"
        );
        assert_eq!(rt.resume_say_all(), EventDisposition::ProcessedSpoken);
        assert_eq!(rt.skip_say_all(true), EventDisposition::ProcessedSpoken);
        assert_eq!(
            rt.say_all().current_entry().map(|e| e.text.as_str()),
            Some("Привет")
        );
        assert_eq!(rt.skip_say_all(true), EventDisposition::ProcessedSpoken);
        assert_eq!(
            rt.say_all().current_entry().map(|e| e.text.as_str()),
            Some("A😀e\u{0301}")
        );
        let cancels = rt.speech().sink().cancels;
        assert_eq!(
            rt.skip_say_all(true),
            EventDisposition::ProcessedMetadataOnly
        );
        assert!(!rt.say_all().is_active());
        assert!(rt.speech().sink().cancels > cancels);
        Ok(())
    }

    #[test]
    fn say_all_native_source_streams_ten_thousand_exact_lines() -> Result<(), String> {
        let mut rt = make_runtime(Some(AppIdentity {
            pid: 27,
            launch_epoch_ms: 1,
            app_id: "Large Ordinary Editor".into(),
        }))
        .map_err(|e| format!("{e:?}"))?;
        let att = rt
            .active_attachment()
            .cloned()
            .ok_or("missing attachment")?;
        let mut focus = FocusEvent::new(Role::Edit);
        let mut text = String::new();
        for i in 0..10_000 {
            use std::fmt::Write;
            writeln!(&mut text, "L{i}").map_err(|e| e.to_string())?;
        }
        focus.text = Some(TextContext {
            text,
            caret: 0,
            selection: None,
            font: None,
            word: None,
            misspelled: Vec::new(),
            structure: None,
            line: None,
        });
        let _ = rt.handle_native_focus(
            &att.app,
            att.app_epoch,
            att.subscription_id,
            1,
            1,
            1,
            Admission::Ordinary,
            focus,
        );
        let started = std::time::Instant::now();
        assert_eq!(
            rt.start_say_all(att.app_epoch, None),
            EventDisposition::ProcessedSpoken
        );
        let start_us = started.elapsed().as_micros();
        for i in 0..10_000 {
            let entry = rt
                .say_all()
                .current_entry()
                .ok_or("native stream ended early")?;
            assert_eq!(entry.line_index, Some(i));
            assert_eq!(entry.text, format!("L{i}"));
            assert!(matches!(rt.say_all.source, SayAllSource::Native { .. }));
            assert!(rt.say_all.history.len() + rt.say_all.replay.len() <= MAX_SAY_ALL_HISTORY);
            assert_eq!(
                complete_current_say_all(&mut rt)?,
                CallbackOutcome::UtteranceCompleted
            );
            rt.speech_mut().sink_mut().spoken.clear();
        }
        assert!(!rt.say_all().is_active());
        assert_eq!(rt.say_all().lines_spoken(), 10_000);
        println!(
            "native_say_all_10000 start_us={start_us} total_us={}",
            started.elapsed().as_micros()
        );
        Ok(())
    }

    #[test]
    fn double_press_word_spell_and_unicode_combining_marks_never_dedup_falsely(
    ) -> Result<(), String> {
        let mut rt = make_runtime(Some(AppIdentity {
            pid: 23,
            launch_epoch_ms: 1,
            app_id: "Editor".into(),
        }))
        .map_err(|e| format!("{e:?}"))?;
        let att = rt.active_attachment().cloned().ok_or("missing att")?;

        let mut edit = FocusEvent::new(Role::Edit);
        edit.name = Some("Notes".into());
        edit.text = Some(TextContext {
            text: "Hello שלום Привет A😀e\u{0301}".into(),
            caret: 0,
            selection: None,
            font: None,
            word: None,
            misspelled: Vec::new(),
            structure: None,
            line: Some((0, 22)),
        });
        let _ = rt.handle_native_focus(
            &att.app,
            att.app_epoch,
            att.subscription_id,
            801,
            1,
            100,
            Admission::Ordinary,
            edit,
        );
        rt.speech_mut().sink_mut().spoken.clear();

        // Press Insert+Numpad5 twice within double-press threshold (say word, then spell word).
        let mut k1 = KeyEvent::new(
            Key::Numpad5,
            Modifiers {
                insert: true,
                ..Modifiers::none()
            },
            true,
        );
        k1.time_ms = 200;
        let out1 =
            rt.handle_key_command_with_decision(att.app_epoch, att.target_generation, 801, 2, &k1);
        assert_eq!(out1.disposition, EventDisposition::ProcessedSpoken);
        let first_count = rt.speech().sink().spoken.len();

        let mut k2 = k1.clone();
        k2.time_ms = 350;
        let out2 =
            rt.handle_key_command_with_decision(att.app_epoch, att.target_generation, 801, 3, &k2);
        assert_eq!(out2.disposition, EventDisposition::ProcessedSpoken);
        assert!(
            rt.speech().sink().spoken.len() > first_count,
            "second press (spell word) must speak and not be falsely deduplicated: {:?}",
            rt.speech().sink().spoken
        );
        Ok(())
    }
}
