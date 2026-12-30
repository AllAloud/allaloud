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
use std::time::{SystemTime, UNIX_EPOCH};

use allaloud_core::aom::{AomNode, Role};
use allaloud_core::clock::{say_date, say_time, Clock, FixedClock, LocalDateTime, LocaleFormats};
#[cfg(test)]
use allaloud_core::event::Politeness;
use allaloud_core::event::{
    AccessibilityEvent, FocusEvent, LiveRegionEvent, MenuEvent, TextContext,
};
use allaloud_core::input::KeyEvent;
use allaloud_core::settings::{Settings, TypingEcho, VoiceSettings};
use allaloud_core::speech::SpeechOutput;
use allaloud_core::{ScreenReaderEngine, VirtualBuffer, VirtualCursor};

use crate::document_sync::{
    CausalLiveRegionTracker, CursorAnchor, DocumentIdentity, DocumentSyncTracker, FallbackReason,
    FullSyncAction, LiveRegionCausality, LiveRegionDecision, ModalDialogDescriptor,
    ModalDialogStack, ModalTransition, SubtreePatchOutcome,
};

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
    user_action_epoch: u64,
    last_app_epoch: u64,
    last_audio_device_epoch: u64,
    last_doc_hash: Option<u64>,
    last_native_text: Option<TextContext>,
    clock: Option<Box<dyn Clock>>,
    last_time_announce_ms: Option<u64>,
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
                user_action_epoch: 1,
                last_app_epoch: 0,
                last_audio_device_epoch: initial_audio_epoch,
                last_doc_hash: None,
                last_native_text: None,
                clock: None,
                last_time_announce_ms: None,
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
        let cue = if forms {
            "Forms mode"
        } else {
            "Virtual cursor"
        };
        self.enqueue_with_recovery(SpeechKind::KeyboardFeedback, cue, &[], &[], true)
    }

    /// Manually toggle between web Browse mode and Forms mode (`Insert+Z` /
    /// `Ctrl+Shift+Cmd+Z`) when inside a browser document.
    pub fn toggle_web_browse_mode(&mut self) -> EventDisposition {
        if self.engine.app_mode != allaloud_core::engine::AppMode::VirtualBuffer {
            return self.announce_unsupported_guidance("Not in a web document.");
        }
        let next_forms = !self.engine.forms_mode;
        self.set_web_forms_mode(next_forms)
    }

    /// Attach a platform-native local wall clock for Say Time / Say Date.
    pub fn set_clock(&mut self, clock: Box<dyn Clock>) {
        self.clock = Some(clock);
    }

    /// Synchronize the active web `VirtualCursor` to a verified non-protected
    /// native focus change (for example after `Tab` / `Shift+Tab` or exiting
    /// Forms mode) so subsequent arrow/quick-key Browse navigation continues
    /// from the focused element rather than jumping to an unrelated line.
    pub fn sync_virtual_cursor_to_native_focus(
        &mut self,
        macos_element_hash: Option<u64>,
        runtime_id: Option<&str>,
        role: &Role,
        name: Option<&str>,
    ) -> bool {
        if self.engine.app_mode != allaloud_core::engine::AppMode::VirtualBuffer {
            return false;
        }
        let is_protected_node =
            |n: &AomNode| n.attributes.get("password").is_some_and(|v| v == "true");
        let mut matched_id: Option<usize> = None;
        if let Some(hash) = macos_element_hash {
            let needle = hash.to_string();
            matched_id = self
                .engine
                .cursor
                .buffer
                .nodes()
                .find(|n| {
                    !is_protected_node(n)
                        && n.attributes
                            .get("macos_element_hash")
                            .is_some_and(|v| v == &needle)
                })
                .map(|n| n.id);
        }
        if matched_id.is_none() {
            if let Some(rid) = runtime_id.map(str::trim).filter(|s| !s.is_empty()) {
                matched_id = self
                    .engine
                    .cursor
                    .buffer
                    .nodes()
                    .find(|n| {
                        !is_protected_node(n)
                            && n.attributes
                                .get("uia_runtime_id")
                                .or_else(|| n.attributes.get("runtime_id"))
                                .is_some_and(|v| v == rid)
                    })
                    .map(|n| n.id);
            }
        }
        if matched_id.is_none() {
            if let Some(trimmed) = name.map(str::trim).filter(|s| !s.is_empty()) {
                if let Some(id) = self
                    .engine
                    .cursor
                    .buffer
                    .node_with_role_and_name(role, trimmed)
                {
                    if self
                        .engine
                        .cursor
                        .buffer
                        .node(id)
                        .is_some_and(|n| !is_protected_node(n))
                    {
                        matched_id = Some(id);
                    }
                }
            }
        }
        let Some(node_id) = matched_id else {
            return false;
        };
        let Some(offset) = self.engine.cursor.buffer.start_of(node_id) else {
            return false;
        };
        self.engine.cursor.offset = offset;
        true
    }

    /// Adjust live speech rate by `delta_step` (on AllAloud's `-10..=10` scale),
    /// reload the single speech pipeline immediately, and speak a concise
    /// confirmation without ending the session.
    pub fn adjust_speech_rate(&mut self, delta_step: i32) -> EventDisposition {
        if self.active_attachment().is_none() {
            return EventDisposition::DroppedInactiveState;
        }
        self.say_all.cancel();
        let mut voice = self.lifecycle.speech().settings().clone();
        let next = voice.rate.saturating_add(delta_step).clamp(-10, 10);
        if next == voice.rate {
            let msg = if next >= 10 {
                "Maximum speech rate."
            } else {
                "Minimum speech rate."
            };
            return self.announce_session_status(msg);
        }
        voice.rate = next;
        let _ = self.reload_settings(voice);
        let percent = (50 + next * 5).clamp(5, 100);
        self.announce_session_status(&format!("Speech rate {percent} percent."))
    }

    /// Speak current local time on single press, or local long date when
    /// pressed a second time within 1,500 ms.
    pub fn announce_time_or_date(&mut self, now_ms: u64) -> EventDisposition {
        if self.active_attachment().is_none() {
            return EventDisposition::DroppedInactiveState;
        }
        self.say_all.cancel();
        let double_press = self
            .last_time_announce_ms
            .is_some_and(|prev| now_ms.saturating_sub(prev) <= 1_500);
        self.last_time_announce_ms = if double_press { None } else { Some(now_ms) };
        let spoken = if let Some(ref clock) = self.clock {
            if double_press {
                say_date(clock.as_ref(), false)
            } else {
                say_time(clock.as_ref(), false)
            }
        } else {
            let unix_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .ok()
                .and_then(|d| i64::try_from(d.as_millis()).ok())
                .unwrap_or(0);
            let fallback = FixedClock::new(
                LocalDateTime::from_unix_ms(unix_ms, 0),
                LocaleFormats::en_us(),
            );
            if double_press {
                say_date(&fallback, false)
            } else {
                say_time(&fallback, false)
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
        if self.engine.app_mode != allaloud_core::engine::AppMode::VirtualBuffer {
            return self.announce_unsupported_guidance("Not in a web document.");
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
        let plural = |n: usize, one: &str, many: &str| {
            if n == 1 {
                format!("1 {one}")
            } else {
                format!("{n} {many}")
            }
        };
        let header = match title {
            Some(t) => format!("Page summary: {t}. "),
            None => "Page summary: ".to_owned(),
        };
        let summary = format!(
            "{header}{}, {}, {}, {}, {}.",
            plural(headings, "heading", "headings"),
            plural(links, "link", "links"),
            plural(landmarks, "landmark", "landmarks"),
            plural(controls, "form control", "form controls"),
            plural(tables, "table", "tables"),
        );
        self.announce_session_status(&summary)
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
        self.last_doc_hash = None;
        self.last_native_text = None;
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
        self.say_all.cancel();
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
        self.say_all.cancel();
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

        let prev = self.last_native_text.replace(context.clone());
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
        if self.say_all.is_active() {
            self.say_all.cancel();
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
        let lines: Vec<String> = match explicit_lines {
            Some(l) => l,
            None => {
                let mut buf_lines =
                    if self.engine.app_mode == allaloud_core::engine::AppMode::VirtualBuffer {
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
                    } else {
                        Vec::new()
                    };
                if buf_lines.is_empty() {
                    if let Some(ref tc) = self.last_native_text {
                        buf_lines = native_text_lines_from_caret(tc);
                    }
                }
                buf_lines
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

fn native_text_lines_from_caret(tc: &TextContext) -> Vec<String> {
    let start_line = line_index_at_caret(&tc.text, tc.caret);
    allaloud_core::editing::text_lines(&tc.text)
        .into_iter()
        .skip(start_line)
        .filter(|l| !l.trim().is_empty())
        .collect()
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
        interrupts: Vec<bool>,
        cancels: u64,
        fail_next_submits: u32,
        recoveries: u64,
        dev_epoch: u64,
        next_utt: u64,
    }

    impl RecordingSink {
        fn new() -> Self {
            Self {
                spoken: Vec::new(),
                interrupts: Vec::new(),
                cancels: 0,
                fail_next_submits: 0,
                recoveries: 0,
                dev_epoch: 1,
                next_utt: 0,
            }
        }
    }

    impl NativeSpeechSink for RecordingSink {
        fn provider(&self) -> Provider {
            Provider::MacAvSpeech
        }
        fn catalog(&self) -> Vec<OwnedCatalogVoice> {
            vec![OwnedCatalogVoice {
                provider: Provider::MacAvSpeech,
                opaque_id: "en-local".into(),
                display_name: "Samantha".into(),
                language_tag: Some("en-US".into()),
                availability: Availability::VerifiedInstalledLocal,
                is_novelty: false,
            }]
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
            _rate: i16,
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
            self.interrupts.push(interrupt);
            self.next_utt = self.next_utt.saturating_add(1);
            Ok(self.next_utt)
        }
        fn cancel_active(&mut self) -> Result<(), SinkError> {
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
}
