//! Single speech-owner multilingual delivery pipeline connecting canonical
//! `VoiceSettings` (`allaloud-core`), bounded Unicode 16 planning (`allaloud-language`),
//! and `SessionGate` / `SpeechFence` generation fencing to any native speech
//! sink (macOS AVSpeech, Windows OneCore/SAPI 5, or deterministic test double).
//!
//! Neutral crate invariant: zero OS handles, zero platform `cfg` gates, zero
//! panicking unwraps/slices, and strictly one active native child at a time.

use std::collections::VecDeque;
use std::sync::Arc;

use allaloud_core::settings::multilingual::{
    Language as ConfigLanguage, Mode as ConfigMode, Provider,
};
use allaloud_core::settings::VoiceSettings;
use allaloud_language::document::{Admission, DocumentFragment, DocumentPlanner, Status};
use allaloud_language::owner::{LeaseState, NativeChild, Signal, Terminal, VoiceReadback};
use allaloud_language::session::{Next, PLAN_BACKING_BYTES};
use allaloud_language::{Hint, Language, Literal, Offset, MAX_FRAGMENT_BYTES};

use super::profile::{
    resolve_with_safe_fallback, OwnedCatalogVoice, ResolvedVoiceBinding, SafeProfileResolution,
    VoiceFallbackNotice,
};
use super::{GateError, SpeechFence};
use crate::SessionGate;

/// Maximum pending parent utterances held by the single speech-owner queue.
pub const MAX_PIPELINE_QUEUE: usize = 64;

/// Maximum child segments produced per single enqueued utterance (protects memory).
pub const MAX_CHILDREN_PER_UTTERANCE: usize = 512;

/// Semantic source category routed through the single speech owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeechKind {
    Ordinary,
    KeyboardFeedback,
    SayAll,
    Document,
}

/// Queue scheduling priority for utterances owned by the single speech owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SpeechPriority {
    Low = 0,
    Normal = 1,
    High = 2,
    Interrupt = 3,
}

impl SpeechKind {
    pub const fn priority(self, interrupt: bool) -> SpeechPriority {
        if interrupt {
            return SpeechPriority::Interrupt;
        }
        match self {
            Self::KeyboardFeedback => SpeechPriority::High,
            Self::Ordinary => SpeechPriority::Normal,
            Self::SayAll | Self::Document => SpeechPriority::Low,
        }
    }
}

/// Lifecycle state of the native audio output pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioLifecycleState {
    Running,
    Suspended,
    Recovering,
    Stopped,
}

/// Separated 5-stage native audio-path delivery metrics.
///
/// Explicitly separates synthesis API submission, first PCM callback/stream
/// arrival, first non-silent trimmed output-buffer delivery, full synthesis,
/// and cancellation acknowledgment — and NEVER equates silent/capture buffer
/// delivery with `human_audible_verified` acoustic onset.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioDeliveryMetrics {
    pub submit_us: u64,
    pub first_pcm_us: u64,
    pub first_output_buffer_us: u64,
    pub synth_us: u64,
    pub cancel_ack_us: Option<u64>,
    pub sample_rate: u32,
    pub pcm_frames: u64,
    pub pcm_bytes: u64,
    pub non_silent_frames: u64,
    pub rms_energy_milli: u32,
    pub chunks_delivered: u32,
    pub device_epoch: u64,
    pub human_audible_verified: bool,
}

/// Verified native synthesizer readback returned after voice/rate/volume setup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedTuning {
    pub provider: Provider,
    pub voice_id: String,
    pub applied_rate: i16,
    pub applied_volume: u16,
}

/// Native speech sink failure modes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SinkError {
    VoiceNotFound,
    RemoteVoiceRefused,
    TuningRejected,
    ReadbackMismatch,
    SubmitFailed,
    CancelFailed,
    Unavailable,
}

/// Platform-neutral contract implemented by macOS AVSpeech, Windows
/// OneCore/SAPI 5, and deterministic test synthesizers.
pub trait NativeSpeechSink {
    fn provider(&self) -> Provider;
    fn catalog(&self) -> Vec<OwnedCatalogVoice>;
    fn select_and_verify(
        &mut self,
        voice_id: &str,
        rate: i16,
        volume: u16,
    ) -> Result<VerifiedTuning, SinkError>;
    #[allow(clippy::too_many_arguments)]
    fn submit(
        &mut self,
        text: &str,
        voice_id: &str,
        rate: i16,
        volume: u16,
        interrupt: bool,
        output_epoch: u64,
        mark: Option<u64>,
    ) -> Result<u64, SinkError>;
    fn cancel_active(&mut self) -> Result<(), SinkError>;
    fn is_busy(&self) -> bool;

    /// Suspend active audio output (cancel in-flight buffers, retain engine).
    fn suspend(&mut self) -> Result<(), SinkError> {
        self.cancel_active()
    }

    /// Resume audio output after suspension.
    fn resume(&mut self) -> Result<(), SinkError> {
        Ok(())
    }

    /// Handle an OS default audio-device change: flush/close stale audio
    /// stream and invalidate in-flight buffers so the next utterance reopens
    /// cleanly on the new endpoint.
    fn on_audio_device_change(&mut self) -> Result<(), SinkError> {
        self.cancel_active()
    }

    /// Attempt bounded engine recovery after a runtime synthesis/device error.
    fn recover(&mut self) -> Result<(), SinkError> {
        self.cancel_active()
    }

    /// Monotonic audio-device generation observed by the sink.
    fn device_epoch(&self) -> u64 {
        1
    }
}

/// Pipeline-level error outcomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipelineError {
    ProtectedRefused,
    SessionRetired,
    StaleGeneration,
    NoVerifiedLocalVoice,
    InvalidSettings,
    QueueFull,
    PlanFailed,
    VoiceReadbackMismatch,
    Sink(SinkError),
}

impl From<SinkError> for PipelineError {
    fn from(value: SinkError) -> Self {
        Self::Sink(value)
    }
}

/// One planned, owned serial child segment ready for native verification and dispatch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedChild {
    pub ordinal: u32,
    pub language: Option<Language>,
    pub voice_id: String,
    pub rate: i16,
    pub volume: u16,
    pub start: Offset,
    pub end: Offset,
    pub text: String,
}

/// Native callback notification delivered asynchronously (or synchronously in tests)
/// from the platform speech engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeCallbackKind {
    Started,
    Finished,
    Cancelled,
    Failed,
    BackingReleased,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeCallback {
    pub output_epoch: u64,
    pub stream_id: u64,
    pub kind: NativeCallbackKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallbackOutcome {
    Accepted,
    ChildCompletedAdvanced,
    UtteranceCompleted,
    UtteranceFaulted,
    RejectedStale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnqueueReceipt {
    pub utterance_id: u64,
    pub output_epoch: u64,
    pub planned_children: usize,
    pub mode: ConfigMode,
}

/// Content-free telemetry counters for the single speech owner.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PipelineMetrics {
    pub utterances_enqueued: u64,
    pub utterances_completed: u64,
    pub utterances_faulted: u64,
    pub children_dispatched: u64,
    pub children_completed: u64,
    pub voice_switches: u64,
    pub interruptions: u64,
    pub stale_callbacks_rejected: u64,
    pub protected_refusals: u64,
    pub queue_overflow_drops: u64,
    pub low_priority_evictions: u64,
    pub fallback_notices_emitted: u64,
    pub device_changes_handled: u64,
    pub engine_recoveries: u64,
    pub suspend_cycles: u64,
    pub last_verified_tuning: Option<VerifiedTuning>,
}

struct PlannedUtterance {
    utterance_id: u64,
    #[allow(dead_code)]
    kind: SpeechKind,
    priority: SpeechPriority,
    interrupt: bool,
    fence: SpeechFence,
    children: VecDeque<PlannedChild>,
}

struct InFlightChild {
    #[allow(dead_code)]
    child: PlannedChild,
    stream_id: u64,
    output_epoch: u64,
    started: bool,
    terminal: Option<Terminal>,
    backing_released: bool,
}

struct ActiveUtterance {
    utterance_id: u64,
    fence: SpeechFence,
    remaining: VecDeque<PlannedChild>,
    in_flight: Option<InFlightChild>,
    faulted: bool,
}

/// Single speech-owner pipeline that plans ordinary/mixed-language/Say-All/keyboard
/// utterances via `allaloud-language`, enforces `SessionGate` + `SpeechFence` epochs,
/// verifies native voice/rate/volume readback before every child dispatch, and
/// rejects stale native callbacks without ever resuming obsolete utterances.
pub struct MultilingualSpeechPipeline<S: NativeSpeechSink> {
    sink: S,
    gate: Arc<SessionGate>,
    settings: VoiceSettings,
    allow_default_local_fallback: bool,
    resolution: SafeProfileResolution,
    source_revision: u64,
    profile_generation: u64,
    manager_generation: u64,
    next_utterance_id: u64,
    last_voice_id: Option<String>,
    pending: VecDeque<PlannedUtterance>,
    active: Option<ActiveUtterance>,
    audio_state: AudioLifecycleState,
    last_device_epoch: u64,
    metrics: PipelineMetrics,
}

impl<S: NativeSpeechSink> MultilingualSpeechPipeline<S> {
    pub fn new(
        sink: S,
        gate: Arc<SessionGate>,
        settings: VoiceSettings,
        allow_default_local_fallback: bool,
    ) -> Result<(Self, Vec<VoiceFallbackNotice>), PipelineError> {
        validate_voice_settings(&settings)?;
        let catalog = sink.catalog();
        let profile_generation = 1u64;
        let resolution = resolve_with_safe_fallback(
            settings.multilingual.as_ref(),
            settings.voice.as_deref(),
            i16::try_from(settings.rate).unwrap_or(0),
            sink.provider(),
            &catalog,
            profile_generation,
            allow_default_local_fallback,
        )
        .map_err(|_| PipelineError::InvalidSettings)?;
        let notices = resolution.fallback_notices.clone();
        let metrics = PipelineMetrics {
            fallback_notices_emitted: notices.len() as u64,
            ..PipelineMetrics::default()
        };
        let last_device_epoch = sink.device_epoch();
        let pipeline = Self {
            sink,
            gate,
            settings,
            allow_default_local_fallback,
            resolution,
            source_revision: 1,
            profile_generation,
            manager_generation: 1,
            next_utterance_id: 1,
            last_voice_id: None,
            pending: VecDeque::with_capacity(MAX_PIPELINE_QUEUE),
            active: None,
            audio_state: AudioLifecycleState::Running,
            last_device_epoch,
            metrics,
        };
        Ok((pipeline, notices))
    }

    pub fn sink(&self) -> &S {
        &self.sink
    }

    pub fn sink_mut(&mut self) -> &mut S {
        &mut self.sink
    }

    pub fn gate(&self) -> &Arc<SessionGate> {
        &self.gate
    }

    pub fn settings(&self) -> &VoiceSettings {
        &self.settings
    }

    pub fn resolution(&self) -> &SafeProfileResolution {
        &self.resolution
    }

    pub fn metrics(&self) -> &PipelineMetrics {
        &self.metrics
    }

    pub fn profile_generation(&self) -> u64 {
        self.profile_generation
    }

    pub fn source_revision(&self) -> u64 {
        self.source_revision
    }

    /// Current utterance identity, before processing a provider callback.
    pub(crate) fn active_utterance_id(&self) -> Option<u64> {
        self.active.as_ref().map(|active| active.utterance_id)
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    pub fn is_busy(&self) -> bool {
        self.active.is_some() || !self.pending.is_empty() || self.sink.is_busy()
    }

    pub fn audio_lifecycle(&self) -> AudioLifecycleState {
        if self.gate.is_retired() {
            AudioLifecycleState::Stopped
        } else {
            self.audio_state
        }
    }

    pub fn is_suspended(&self) -> bool {
        self.audio_state == AudioLifecycleState::Suspended
    }

    /// Suspend active speech output: cancels in-flight utterances, clears the
    /// queue, advances `output_epoch` so late callbacks cannot resume, and
    /// suspends the native sink.
    pub fn suspend(&mut self) -> Result<(), PipelineError> {
        let _ = self.gate.advance_output_epoch();
        self.pending.clear();
        self.active = None;
        self.audio_state = AudioLifecycleState::Suspended;
        self.metrics.suspend_cycles = self.metrics.suspend_cycles.saturating_add(1);
        self.sink.suspend().map_err(PipelineError::Sink)
    }

    /// Resume speech output after a prior suspension (refused if session retired).
    pub fn resume(&mut self) -> Result<(), PipelineError> {
        if self.gate.is_retired() {
            self.audio_state = AudioLifecycleState::Stopped;
            return Err(PipelineError::SessionRetired);
        }
        self.sink.resume().map_err(PipelineError::Sink)?;
        self.audio_state = AudioLifecycleState::Running;
        Ok(())
    }

    /// Respond to a default audio-output device change: advances `output_epoch`,
    /// cancels stale speech, clears queued utterances, and asks the sink to
    /// reset its output endpoint cleanly.
    pub fn on_audio_device_change(&mut self) -> Result<(), PipelineError> {
        let _ = self.gate.advance_output_epoch();
        self.pending.clear();
        self.active = None;
        self.metrics.device_changes_handled = self.metrics.device_changes_handled.saturating_add(1);
        self.audio_state = AudioLifecycleState::Recovering;
        let res = self
            .sink
            .on_audio_device_change()
            .map_err(PipelineError::Sink);
        self.last_device_epoch = self.sink.device_epoch();
        if res.is_ok() && !self.gate.is_retired() {
            self.audio_state = AudioLifecycleState::Running;
        }
        res
    }

    /// Recover the native speech sink after a runtime error without leaking
    /// stale epochs or queued utterances.
    pub fn recover_sink(&mut self) -> Result<(), PipelineError> {
        if self.gate.is_retired() {
            self.audio_state = AudioLifecycleState::Stopped;
            return Err(PipelineError::SessionRetired);
        }
        let _ = self.gate.advance_output_epoch();
        self.pending.clear();
        self.active = None;
        self.audio_state = AudioLifecycleState::Recovering;
        self.sink.recover().map_err(PipelineError::Sink)?;
        self.metrics.engine_recoveries = self.metrics.engine_recoveries.saturating_add(1);
        self.last_device_epoch = self.sink.device_epoch();
        self.audio_state = AudioLifecycleState::Running;
        Ok(())
    }

    /// Advance the source revision (e.g. document text/caret edit) so stale
    /// plans from an earlier text revision cannot advance.
    pub fn advance_source_revision(&mut self) -> u64 {
        self.source_revision = self.source_revision.saturating_add(1).max(1);
        self.source_revision
    }

    /// Reload canonical `VoiceSettings` live: bumps `profile_generation`,
    /// advances `output_epoch`, cancels any in-flight utterance, re-resolves
    /// against the live native catalog, and invalidates all prior callbacks.
    pub fn configure_profile(
        &mut self,
        settings: VoiceSettings,
    ) -> Result<Vec<VoiceFallbackNotice>, PipelineError> {
        validate_voice_settings(&settings)?;
        if self.gate.is_retired() {
            return Err(PipelineError::SessionRetired);
        }
        let next_gen = self.profile_generation.saturating_add(1).max(1);
        let catalog = self.sink.catalog();
        let resolution = resolve_with_safe_fallback(
            settings.multilingual.as_ref(),
            settings.voice.as_deref(),
            i16::try_from(settings.rate).unwrap_or(0),
            self.sink.provider(),
            &catalog,
            next_gen,
            self.allow_default_local_fallback,
        )
        .map_err(|_| PipelineError::InvalidSettings)?;

        let _ = self.cancel_all();
        self.profile_generation = next_gen;
        self.settings = settings;
        let notices = resolution.fallback_notices.clone();
        self.metrics.fallback_notices_emitted = self
            .metrics
            .fallback_notices_emitted
            .saturating_add(notices.len() as u64);
        self.resolution = resolution;
        Ok(notices)
    }

    /// Cancel active native speech, flush queued utterances, and advance
    /// `output_epoch` so late callbacks cannot resume or advance obsolete speech.
    pub fn cancel_all(&mut self) -> Result<(), PipelineError> {
        let _ = self.gate.advance_output_epoch();
        self.pending.clear();
        self.active = None;
        self.metrics.interruptions = self.metrics.interruptions.saturating_add(1);
        self.sink.cancel_active().map_err(PipelineError::Sink)
    }

    /// Handle focus or application switch cleanly: cancel in-flight speech,
    /// bump source revision and output epoch, and clear pending queue.
    pub fn on_target_or_app_switch(&mut self) -> Result<(), PipelineError> {
        self.advance_source_revision();
        self.cancel_all()
    }

    /// Plan and enqueue an utterance through the single speech owner.
    /// Protected and unknown sources are refused BEFORE reading/planning text.
    #[allow(clippy::too_many_arguments)]
    pub fn enqueue(
        &mut self,
        kind: SpeechKind,
        admission: Admission,
        text: &str,
        hints: &[Hint],
        literals: &[Literal],
        manual: Option<Language>,
        interrupt: bool,
    ) -> Result<EnqueueReceipt, PipelineError> {
        if self.gate.is_retired() {
            return Err(PipelineError::SessionRetired);
        }
        if self.audio_state == AudioLifecycleState::Suspended {
            return Err(PipelineError::Sink(SinkError::Unavailable));
        }
        let observed_device_epoch = self.sink.device_epoch();
        if observed_device_epoch != self.last_device_epoch {
            let _ = self.on_audio_device_change();
        }
        if admission != Admission::Ordinary {
            self.metrics.protected_refusals = self.metrics.protected_refusals.saturating_add(1);
            return Err(PipelineError::ProtectedRefused);
        }

        let clean = text.replace(['\u{001d}', '\u{001e}'], "");
        if clean.trim().is_empty() {
            return Ok(EnqueueReceipt {
                utterance_id: 0,
                output_epoch: self.gate.output_epoch(),
                planned_children: 0,
                mode: self.resolution.mode,
            });
        }

        let priority = kind.priority(interrupt);
        if interrupt {
            let _ = self.cancel_all();
        }

        if self.pending.len() >= MAX_PIPELINE_QUEUE {
            // Bounded priority replacement: urgent feedback/ordinary speech may
            // evict the oldest lower-priority queued utterance instead of dropping.
            if let Some(evict_idx) = self.pending.iter().position(|u| u.priority < priority) {
                let _ = self.pending.remove(evict_idx);
                self.metrics.low_priority_evictions =
                    self.metrics.low_priority_evictions.saturating_add(1);
            } else {
                self.metrics.queue_overflow_drops =
                    self.metrics.queue_overflow_drops.saturating_add(1);
                return Err(PipelineError::QueueFull);
            }
        }

        let utterance_id = self.next_utterance_id;
        self.next_utterance_id = self.next_utterance_id.saturating_add(1).max(1);

        let fence = SpeechFence::capture(
            Arc::clone(&self.gate),
            utterance_id,
            self.source_revision,
            self.profile_generation,
            self.manager_generation,
        )
        .map_err(|e| match e {
            GateError::Stale => PipelineError::StaleGeneration,
            GateError::InvalidIdentity | GateError::Plan(_) => PipelineError::PlanFailed,
        })?;

        let volume = self.settings.volume.min(100);
        let children = self.plan_children(&clean, hints, literals, manual, volume)?;
        if children.is_empty() {
            return Ok(EnqueueReceipt {
                utterance_id,
                output_epoch: self.gate.output_epoch(),
                planned_children: 0,
                mode: self.resolution.mode,
            });
        }

        let count = children.len();
        let output_epoch = fence.retirement_parent().output_epoch;
        let queued = PlannedUtterance {
            utterance_id,
            kind,
            priority,
            interrupt,
            fence,
            children,
        };
        // Insert ahead of lower-priority queued background items while preserving
        // FIFO order among equal-priority utterances.
        if let Some(pos) = self.pending.iter().position(|u| u.priority < priority) {
            self.pending.insert(pos, queued);
        } else {
            self.pending.push_back(queued);
        }
        self.metrics.utterances_enqueued = self.metrics.utterances_enqueued.saturating_add(1);

        let _ = self.pump_next()?;

        Ok(EnqueueReceipt {
            utterance_id,
            output_epoch,
            planned_children: count,
            mode: self.resolution.mode,
        })
    }

    fn plan_children(
        &self,
        text: &str,
        hints: &[Hint],
        literals: &[Literal],
        manual: Option<Language>,
        volume: u16,
    ) -> Result<VecDeque<PlannedChild>, PipelineError> {
        if self.resolution.mode == ConfigMode::Off {
            let Some(ref def) = self.resolution.default_voice else {
                return Err(PipelineError::NoVerifiedLocalVoice);
            };
            let mut out = VecDeque::with_capacity(1);
            let end = Offset {
                utf8: text.len(),
                scalar: text.chars().count(),
                utf16: text.encode_utf16().count(),
            };
            out.push_back(PlannedChild {
                ordinal: 1,
                language: None,
                voice_id: def.opaque_id.clone(),
                rate: def.rate,
                volume,
                start: Offset::default(),
                end,
                text: text.to_owned(),
            });
            return Ok(out);
        }

        let profile = self.resolution.as_language_profile();
        let mut planner = DocumentPlanner::new(
            Admission::Ordinary,
            profile,
            hints,
            literals,
            self.source_revision,
            manual,
        )
        .map_err(|_| PipelineError::PlanFailed)?;

        let bytes = text.as_bytes();
        let mut cursor = 0usize;
        let mut frag = DocumentFragment::default();
        let mut out = VecDeque::new();
        let mut ordinal = 0u32;

        loop {
            while cursor < bytes.len() && planner.room() > 0 {
                let take = planner.room().min(bytes.len() - cursor);
                let chunk = bytes
                    .get(cursor..cursor + take)
                    .ok_or(PipelineError::PlanFailed)?;
                let eof = cursor + take == bytes.len();
                planner
                    .feed(self.source_revision, self.profile_generation, chunk, eof)
                    .map_err(|_| PipelineError::PlanFailed)?;
                cursor += take;
            }
            if cursor == bytes.len() && bytes.is_empty() {
                break;
            }
            match planner
                .next_fragment(
                    self.source_revision,
                    self.profile_generation,
                    &mut frag,
                    |_| {},
                )
                .map_err(|_| PipelineError::PlanFailed)?
            {
                Status::NeedInput => {
                    if cursor >= bytes.len() {
                        planner
                            .feed(self.source_revision, self.profile_generation, &[], true)
                            .map_err(|_| PipelineError::PlanFailed)?;
                    }
                }
                Status::Done => break,
                Status::Fragment => {
                    for run in &frag.runs {
                        let start_rel = run
                            .start
                            .utf8
                            .checked_sub(frag.start.utf8)
                            .ok_or(PipelineError::PlanFailed)?;
                        let end_rel = run
                            .end
                            .utf8
                            .checked_sub(frag.start.utf8)
                            .ok_or(PipelineError::PlanFailed)?;
                        let slice = frag
                            .text
                            .get(start_rel..end_rel)
                            .ok_or(PipelineError::PlanFailed)?;
                        if slice.is_empty() {
                            continue;
                        }
                        let binding = self.binding_for_effective(run.effective)?;
                        ordinal = ordinal.checked_add(1).ok_or(PipelineError::PlanFailed)?;
                        if out.len() >= MAX_CHILDREN_PER_UTTERANCE {
                            return Err(PipelineError::PlanFailed);
                        }
                        out.push_back(PlannedChild {
                            ordinal,
                            language: run.effective,
                            voice_id: binding.opaque_id.clone(),
                            rate: binding.rate,
                            volume,
                            start: run.start,
                            end: run.end,
                            text: slice.to_owned(),
                        });
                    }
                }
            }
        }
        Ok(out)
    }

    fn binding_for_effective(
        &self,
        effective: Option<Language>,
    ) -> Result<&ResolvedVoiceBinding, PipelineError> {
        let idx = match effective {
            Some(Language::En) => Some(0usize),
            Some(Language::He) => Some(1usize),
            Some(Language::Ru) => Some(2usize),
            _ => None,
        };
        if let Some(binding) = idx.and_then(|i| {
            self.resolution
                .language_voices
                .get(i)
                .and_then(Option::as_ref)
        }) {
            return Ok(binding);
        }
        if self.allow_default_local_fallback {
            if let Some(ref def) = self.resolution.default_voice {
                return Ok(def);
            }
        }
        Err(PipelineError::NoVerifiedLocalVoice)
    }

    /// Dispatch at most one serial child to the native speech sink if no child
    /// is currently in flight. Re-checks `SpeechFence::current` and live native
    /// voice/rate/volume readback immediately before every submission.
    pub fn pump_next(&mut self) -> Result<bool, PipelineError> {
        if self.gate.is_retired() {
            self.pending.clear();
            self.active = None;
            return Ok(false);
        }

        if let Some(ref active) = self.active {
            if active.in_flight.is_some() || active.faulted {
                return Ok(false);
            }
        }

        // Promote next non-stale queued utterance if nothing is active.
        while self.active.is_none() {
            let Some(next) = self.pending.pop_front() else {
                return Ok(false);
            };
            if next
                .fence
                .current(
                    self.source_revision,
                    self.profile_generation,
                    self.manager_generation,
                )
                .is_err()
            {
                self.metrics.stale_callbacks_rejected =
                    self.metrics.stale_callbacks_rejected.saturating_add(1);
                continue;
            }
            self.active = Some(ActiveUtterance {
                utterance_id: next.utterance_id,
                fence: next.fence,
                remaining: next.children,
                in_flight: None,
                faulted: false,
            });
            let _ = next.interrupt;
        }

        let Some(active) = self.active.as_mut() else {
            return Ok(false);
        };

        // Re-verify fence immediately before native side effect.
        let Ok(parent) = active.fence.current(
            self.source_revision,
            self.profile_generation,
            self.manager_generation,
        ) else {
            self.active = None;
            self.metrics.stale_callbacks_rejected =
                self.metrics.stale_callbacks_rejected.saturating_add(1);
            return Ok(false);
        };

        let Some(child) = active.remaining.pop_front() else {
            self.active = None;
            self.metrics.utterances_completed = self.metrics.utterances_completed.saturating_add(1);
            return self.pump_next();
        };

        // Verify exact native voice/rate/volume readback before submission.
        let verified = match self
            .sink
            .select_and_verify(&child.voice_id, child.rate, child.volume)
        {
            Ok(v) => v,
            Err(err) => {
                active.faulted = true;
                self.active = None;
                self.metrics.utterances_faulted = self.metrics.utterances_faulted.saturating_add(1);
                return Err(PipelineError::Sink(err));
            }
        };

        if verified.provider != self.sink.provider()
            || verified.voice_id != child.voice_id
            || verified.applied_rate != child.rate
            || verified.applied_volume != child.volume
        {
            active.faulted = true;
            self.active = None;
            self.metrics.utterances_faulted = self.metrics.utterances_faulted.saturating_add(1);
            return Err(PipelineError::VoiceReadbackMismatch);
        }

        if self.last_voice_id.as_deref() != Some(child.voice_id.as_str()) {
            if self.last_voice_id.is_some() {
                self.metrics.voice_switches = self.metrics.voice_switches.saturating_add(1);
            }
            self.last_voice_id = Some(child.voice_id.clone());
        }
        self.metrics.last_verified_tuning = Some(verified);

        let is_first_child = child.ordinal == 1;
        let mark = Some((active.utterance_id << 16) | u64::from(child.ordinal));
        let stream_id = match self.sink.submit(
            &child.text,
            &child.voice_id,
            child.rate,
            child.volume,
            is_first_child && active.utterance_id > 0 && !self.sink.is_busy(),
            parent.output_epoch,
            mark,
        ) {
            Ok(id) if id != 0 => id,
            Ok(_) => {
                active.faulted = true;
                self.active = None;
                self.metrics.utterances_faulted = self.metrics.utterances_faulted.saturating_add(1);
                return Err(PipelineError::Sink(SinkError::SubmitFailed));
            }
            Err(err) => {
                active.faulted = true;
                self.active = None;
                self.metrics.utterances_faulted = self.metrics.utterances_faulted.saturating_add(1);
                return Err(PipelineError::Sink(err));
            }
        };

        active.in_flight = Some(InFlightChild {
            child,
            stream_id,
            output_epoch: parent.output_epoch,
            started: false,
            terminal: None,
            backing_released: false,
        });
        self.metrics.children_dispatched = self.metrics.children_dispatched.saturating_add(1);
        Ok(true)
    }

    /// Deliver a native speech callback to the single speech owner.
    /// Stale output epochs, wrong stream IDs, or callbacks arriving after
    /// interruption / profile reload / app switch are strictly rejected and
    /// NEVER advance or dispatch another child.
    pub fn on_native_callback(&mut self, cb: NativeCallback) -> CallbackOutcome {
        if self.gate.is_retired() || !self.gate.accept_output_callback(cb.output_epoch) {
            self.metrics.stale_callbacks_rejected =
                self.metrics.stale_callbacks_rejected.saturating_add(1);
            return CallbackOutcome::RejectedStale;
        }

        let Some(active) = self.active.as_mut() else {
            self.metrics.stale_callbacks_rejected =
                self.metrics.stale_callbacks_rejected.saturating_add(1);
            return CallbackOutcome::RejectedStale;
        };

        if active
            .fence
            .current(
                self.source_revision,
                self.profile_generation,
                self.manager_generation,
            )
            .is_err()
        {
            self.active = None;
            self.metrics.stale_callbacks_rejected =
                self.metrics.stale_callbacks_rejected.saturating_add(1);
            return CallbackOutcome::RejectedStale;
        }

        let Some(in_flight) = active.in_flight.as_mut() else {
            self.metrics.stale_callbacks_rejected =
                self.metrics.stale_callbacks_rejected.saturating_add(1);
            return CallbackOutcome::RejectedStale;
        };

        if in_flight.stream_id != cb.stream_id || in_flight.output_epoch != cb.output_epoch {
            self.metrics.stale_callbacks_rejected =
                self.metrics.stale_callbacks_rejected.saturating_add(1);
            return CallbackOutcome::RejectedStale;
        }

        match cb.kind {
            NativeCallbackKind::Started => {
                in_flight.started = true;
                return CallbackOutcome::Accepted;
            }
            NativeCallbackKind::Finished => {
                in_flight.terminal = Some(Terminal::Finished);
            }
            NativeCallbackKind::Cancelled => {
                in_flight.terminal = Some(Terminal::Cancelled);
            }
            NativeCallbackKind::Failed => {
                in_flight.terminal = Some(Terminal::Failed);
            }
            NativeCallbackKind::BackingReleased => {
                in_flight.backing_released = true;
            }
        }

        let (Some(terminal), true) = (in_flight.terminal, in_flight.backing_released) else {
            return CallbackOutcome::Accepted;
        };

        let started = in_flight.started;
        let _completed_child = active.in_flight.take();
        if terminal == Terminal::Finished && started {
            self.metrics.children_completed = self.metrics.children_completed.saturating_add(1);
            if active.remaining.is_empty() {
                self.active = None;
                self.metrics.utterances_completed =
                    self.metrics.utterances_completed.saturating_add(1);
                let _ = self.pump_next();
                CallbackOutcome::UtteranceCompleted
            } else {
                let _ = self.pump_next();
                CallbackOutcome::ChildCompletedAdvanced
            }
        } else {
            // Missing Started callback or native failure/cancellation must NOT
            // advance to subsequent children or count as completed.
            active.faulted = true;
            self.active = None;
            self.metrics.utterances_faulted = self.metrics.utterances_faulted.saturating_add(1);
            CallbackOutcome::UtteranceFaulted
        }
    }

    /// Execute one bounded Say All unit directly through `SpeechFence::open` +
    /// `allaloud_language::session::DocumentSession`, returning the completed source
    /// prefix and exact verified children dispatched via the native sink.
    pub fn drive_bounded_say_all_unit(
        &mut self,
        admission: Admission,
        text: &str,
        hints: &[Hint],
        literals: &[Literal],
        mut drive_child: impl FnMut(&mut S, NativeChild, &str) -> Result<bool, SinkError>,
    ) -> Result<Offset, PipelineError> {
        if self.gate.is_retired() {
            return Err(PipelineError::SessionRetired);
        }
        if admission != Admission::Ordinary {
            self.metrics.protected_refusals = self.metrics.protected_refusals.saturating_add(1);
            return Err(PipelineError::ProtectedRefused);
        }
        if self.resolution.mode == ConfigMode::Off {
            let receipt = self.enqueue(
                SpeechKind::SayAll,
                admission,
                text,
                hints,
                literals,
                None,
                true,
            )?;
            let _ = receipt;
            return Ok(Offset {
                utf8: text.len(),
                scalar: text.chars().count(),
                utf16: text.encode_utf16().count(),
            });
        }
        let utterance_id = self.next_utterance_id;
        self.next_utterance_id = self.next_utterance_id.saturating_add(1).max(1);
        let fence = SpeechFence::capture(
            Arc::clone(&self.gate),
            utterance_id,
            self.source_revision,
            self.profile_generation,
            self.manager_generation,
        )
        .map_err(|_| PipelineError::StaleGeneration)?;
        let profile = self.resolution.as_language_profile();
        let mut doc = fence
            .open(
                admission,
                profile,
                hints,
                literals,
                None,
                PLAN_BACKING_BYTES,
                MAX_FRAGMENT_BYTES * 4,
            )
            .map_err(|_| PipelineError::PlanFailed)?;

        let bytes = text.as_bytes();
        let mut pos = 0usize;
        let volume = self.settings.volume.min(100);

        loop {
            let parent = fence
                .current(
                    self.source_revision,
                    self.profile_generation,
                    self.manager_generation,
                )
                .map_err(|_| PipelineError::StaleGeneration)?;
            match doc
                .next(parent, |_| {})
                .map_err(|_| PipelineError::PlanFailed)?
            {
                Next::NeedInput => {
                    let take = doc.room().min(bytes.len().saturating_sub(pos));
                    let chunk = bytes
                        .get(pos..pos + take)
                        .ok_or(PipelineError::PlanFailed)?;
                    let eof = pos + take == bytes.len();
                    doc.feed(parent, chunk, eof)
                        .map_err(|_| PipelineError::PlanFailed)?;
                    pos += take;
                }
                Next::Complete => break,
                Next::Ready { run: _, text: seg } => {
                    let seg_owned = seg.to_owned();
                    let charged = seg_owned.len().max(64);
                    let res = doc
                        .reserve_ready(parent, charged, MAX_FRAGMENT_BYTES * 4)
                        .map_err(|_| PipelineError::PlanFailed)?;
                    let verified =
                        self.sink
                            .select_and_verify(res.voice.opaque_id, res.voice.rate, volume)?;
                    doc.confirm_voice(
                        parent,
                        res.child,
                        VoiceReadback {
                            provider: verified.provider.key(),
                            opaque_id: &verified.voice_id,
                            rate: verified.applied_rate,
                        },
                    )
                    .map_err(|_| PipelineError::VoiceReadbackMismatch)?;
                    doc.begin_submission(parent, res.child)
                        .map_err(|_| PipelineError::PlanFailed)?;
                    let stream = self.sink.submit(
                        &seg_owned,
                        &verified.voice_id,
                        verified.applied_rate,
                        verified.applied_volume,
                        res.child.ordinal == 1,
                        parent.output_epoch,
                        Some((utterance_id << 16) | u64::from(res.child.ordinal)),
                    )?;
                    let native = doc
                        .bind_stream(res.child, stream)
                        .map_err(|_| PipelineError::PlanFailed)?;
                    self.metrics.children_dispatched =
                        self.metrics.children_dispatched.saturating_add(1);
                    let ok = drive_child(&mut self.sink, native, &seg_owned)?;
                    if ok {
                        let _ = doc
                            .observe(native, Signal::Started)
                            .map_err(|_| PipelineError::PlanFailed)?;
                        let _ = doc
                            .observe(native, Signal::Terminal(Terminal::Finished))
                            .map_err(|_| PipelineError::PlanFailed)?;
                        let _ = doc
                            .observe(native, Signal::BackingReleased)
                            .map_err(|_| PipelineError::PlanFailed)?;
                        self.metrics.children_completed =
                            self.metrics.children_completed.saturating_add(1);
                    } else {
                        let _ = doc.cancel(fence.retirement_parent());
                        let _ = doc.observe(native, Signal::Terminal(Terminal::Cancelled));
                        let _ = doc.observe(native, Signal::BackingReleased);
                        break;
                    }
                }
            }
        }
        if doc.state() == LeaseState::Complete {
            self.metrics.utterances_completed = self.metrics.utterances_completed.saturating_add(1);
        }
        Ok(doc.completed_prefix())
    }
}

fn validate_voice_settings(settings: &VoiceSettings) -> Result<(), PipelineError> {
    if !(-10..=10).contains(&settings.rate) || settings.volume > 100 {
        return Err(PipelineError::InvalidSettings);
    }
    Ok(())
}

/// The native live session keeps a short content-free telemetry tail. Owned
/// diagnostic modes retain their explicitly requested complete fixture data.
pub const MAX_LIVE_NATIVE_SAMPLES: usize = 64;
pub fn retain_native_sample<T>(samples: &mut Vec<T>, sample: T, live: bool) {
    if live && samples.len() >= MAX_LIVE_NATIVE_SAMPLES {
        samples.remove(0);
    }
    samples.push(sample);
}

#[cfg(test)]
#[test]
fn live_native_telemetry_retains_only_bounded_tail() {
    let mut samples = Vec::new();
    for i in 0..10_000 {
        retain_native_sample(&mut samples, i, true);
    }
    assert_eq!(samples.len(), MAX_LIVE_NATIVE_SAMPLES);
    assert_eq!(samples.first(), Some(&(10_000 - MAX_LIVE_NATIVE_SAMPLES)));
    assert_eq!(samples.last(), Some(&9999));
    let mut diagnostic = Vec::new();
    for i in 0..100 {
        retain_native_sample(&mut diagnostic, i, false);
    }
    assert_eq!(diagnostic.len(), 100);
}

/// Deterministic recorded speech event emitted by [`FakeNativeSynthesizer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedSpeech {
    pub stream_id: u64,
    pub output_epoch: u64,
    pub voice_id: String,
    pub rate: i16,
    pub volume: u16,
    pub text: String,
    pub interrupt: bool,
    pub mark: Option<u64>,
}

/// Deterministic in-memory fake native synthesizer for automated multilingual
/// routing, readback verification, cancellation, and fault-injection tests.
#[derive(Debug)]
pub struct FakeNativeSynthesizer {
    provider: Provider,
    catalog: Vec<OwnedCatalogVoice>,
    next_stream_id: u64,
    busy: bool,
    pub recorded: Vec<RecordedSpeech>,
    pub cancel_calls: u64,
    pub force_readback_rate_mismatch: Option<i16>,
    pub force_submit_error: bool,
}

impl FakeNativeSynthesizer {
    pub fn new(provider: Provider, catalog: Vec<OwnedCatalogVoice>) -> Self {
        Self {
            provider,
            catalog,
            next_stream_id: 1,
            busy: false,
            recorded: Vec::new(),
            cancel_calls: 0,
            force_readback_rate_mismatch: None,
            force_submit_error: false,
        }
    }

    pub fn set_catalog(&mut self, catalog: Vec<OwnedCatalogVoice>) {
        self.catalog = catalog;
    }

    pub fn mark_idle(&mut self) {
        self.busy = false;
    }

    /// Helper to drive a full normal completion callback sequence for the most
    /// recently submitted stream.
    pub fn last_stream(&self) -> Option<(u64, u64)> {
        self.recorded.last().map(|r| (r.output_epoch, r.stream_id))
    }
}

impl NativeSpeechSink for FakeNativeSynthesizer {
    fn provider(&self) -> Provider {
        self.provider
    }

    fn catalog(&self) -> Vec<OwnedCatalogVoice> {
        self.catalog.clone()
    }

    fn select_and_verify(
        &mut self,
        voice_id: &str,
        rate: i16,
        volume: u16,
    ) -> Result<VerifiedTuning, SinkError> {
        if !(-10..=10).contains(&rate) || volume > 100 {
            return Err(SinkError::TuningRejected);
        }
        let Some(entry) = self
            .catalog
            .iter()
            .find(|v| v.provider == self.provider && v.opaque_id == voice_id)
        else {
            return Err(SinkError::VoiceNotFound);
        };
        if !entry.is_verified_local() {
            return Err(SinkError::RemoteVoiceRefused);
        }
        let applied_rate = self.force_readback_rate_mismatch.unwrap_or(rate);
        Ok(VerifiedTuning {
            provider: self.provider,
            voice_id: entry.opaque_id.clone(),
            applied_rate,
            applied_volume: volume,
        })
    }

    fn submit(
        &mut self,
        text: &str,
        voice_id: &str,
        rate: i16,
        volume: u16,
        interrupt: bool,
        output_epoch: u64,
        mark: Option<u64>,
    ) -> Result<u64, SinkError> {
        if self.force_submit_error {
            return Err(SinkError::SubmitFailed);
        }
        let stream_id = self.next_stream_id;
        self.next_stream_id = self.next_stream_id.saturating_add(1).max(1);
        self.busy = true;
        self.recorded.push(RecordedSpeech {
            stream_id,
            output_epoch,
            voice_id: voice_id.to_owned(),
            rate,
            volume,
            text: text.to_owned(),
            interrupt,
            mark,
        });
        Ok(stream_id)
    }

    fn cancel_active(&mut self) -> Result<(), SinkError> {
        self.busy = false;
        self.cancel_calls = self.cancel_calls.saturating_add(1);
        Ok(())
    }

    fn is_busy(&self) -> bool {
        self.busy
    }
}

/// Complete helper for driving every queued & active child of a
/// [`MultilingualSpeechPipeline<FakeNativeSynthesizer>`] to normal completion.
pub fn drain_fake_pipeline(pipeline: &mut MultilingualSpeechPipeline<FakeNativeSynthesizer>) {
    let mut guard = 0usize;
    while guard < 1024 {
        guard += 1;
        let Some((output_epoch, stream_id)) = pipeline.sink().last_stream() else {
            break;
        };
        if !pipeline.is_busy() {
            break;
        }
        let s = pipeline.on_native_callback(NativeCallback {
            output_epoch,
            stream_id,
            kind: NativeCallbackKind::Started,
        });
        if s == CallbackOutcome::RejectedStale {
            break;
        }
        let _ = pipeline.on_native_callback(NativeCallback {
            output_epoch,
            stream_id,
            kind: NativeCallbackKind::Finished,
        });
        pipeline.sink_mut().mark_idle();
        let outcome = pipeline.on_native_callback(NativeCallback {
            output_epoch,
            stream_id,
            kind: NativeCallbackKind::BackingReleased,
        });
        if matches!(
            outcome,
            CallbackOutcome::RejectedStale | CallbackOutcome::UtteranceFaulted
        ) {
            break;
        }
    }
}

/// Helper to build a canonical `VoiceSettings` with explicit EN/HE/RU choices.
#[allow(clippy::too_many_arguments)]
pub fn canonical_multilingual_settings(
    provider: Provider,
    mode: ConfigMode,
    default_lang: ConfigLanguage,
    fallback_lang: Option<ConfigLanguage>,
    en_id: Option<&str>,
    he_id: Option<&str>,
    ru_id: Option<&str>,
    en_rate: i16,
    he_rate: i16,
    ru_rate: i16,
    volume: u16,
) -> VoiceSettings {
    use allaloud_core::settings::multilingual::{
        LanguageVoices, MultilingualSettings, VoiceChoice,
    };
    let mk = |id: Option<&str>, rate: i16| {
        id.map(|s| VoiceChoice {
            provider,
            id: s.to_owned(),
            rate,
        })
    };
    VoiceSettings {
        voice: en_id.map(str::to_owned),
        rate: i32::from(en_rate),
        volume,
        multilingual: Some(MultilingualSettings {
            mode,
            default_language: default_lang,
            fallback_language: fallback_lang,
            voices: LanguageVoices {
                english: mk(en_id, en_rate),
                hebrew: mk(he_id, he_rate),
                russian: mk(ru_id, ru_rate),
            },
        }),
        ..VoiceSettings::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::multilingual::profile::{
        classify_macos_avspeech_availability, classify_windows_onecore_availability,
        classify_windows_sapi5_availability, Availability, FallbackAction, VoiceStatus,
    };

    fn sample_catalog(provider: Provider) -> Vec<OwnedCatalogVoice> {
        vec![
            OwnedCatalogVoice {
                provider,
                opaque_id: "local-en".into(),
                display_name: "English Local".into(),
                language_tag: Some("en-US".into()),
                availability: Availability::VerifiedInstalledLocal,
                is_novelty: false,
            },
            OwnedCatalogVoice {
                provider,
                opaque_id: "local-he".into(),
                display_name: "Hebrew Local".into(),
                language_tag: Some("he-IL".into()),
                availability: Availability::VerifiedInstalledLocal,
                is_novelty: false,
            },
            OwnedCatalogVoice {
                provider,
                opaque_id: "local-ru".into(),
                display_name: "Russian Local".into(),
                language_tag: Some("ru-RU".into()),
                availability: Availability::VerifiedInstalledLocal,
                is_novelty: false,
            },
            OwnedCatalogVoice {
                provider,
                opaque_id: "NaturalVoiceEnumerator\\Edge-Aria Online (Natural)".into(),
                display_name: "Microsoft Aria Online (Natural) - English".into(),
                language_tag: Some("en-US".into()),
                availability: Availability::RemoteOnly,
                is_novelty: false,
            },
        ]
    }

    #[test]
    fn mixed_en_he_ru_exact_text_ordering_rates_volume_and_zero_lost_chars() -> Result<(), String> {
        let gate = SessionGate::new(10);
        let sink = FakeNativeSynthesizer::new(
            Provider::MacAvSpeech,
            sample_catalog(Provider::MacAvSpeech),
        );
        let settings = canonical_multilingual_settings(
            Provider::MacAvSpeech,
            ConfigMode::Auto,
            ConfigLanguage::English,
            Some(ConfigLanguage::English),
            Some("local-en"),
            Some("local-he"),
            Some("local-ru"),
            3,
            -2,
            1,
            75,
        );
        let (mut pipe, notices) = MultilingualSpeechPipeline::new(sink, gate, settings, true)
            .map_err(|e| format!("{e:?}"))?;
        assert!(notices.is_empty());

        let original = "Order #42: Hello, world! שלום עולם 2026 — Привет мир! A😀e\u{0301}";
        let receipt = pipe
            .enqueue(
                SpeechKind::Document,
                Admission::Ordinary,
                original,
                &[],
                &[],
                None,
                true,
            )
            .map_err(|e| format!("{e:?}"))?;
        assert!(receipt.planned_children >= 3);

        drain_fake_pipeline(&mut pipe);

        let recorded = &pipe.sink().recorded;
        assert_eq!(recorded.len(), receipt.planned_children);
        let reconstructed: String = recorded.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(reconstructed, original);

        // Verify distinct per-language voices, rates, and consistent profile volume.
        assert_eq!(
            recorded
                .first()
                .map(|r| (r.voice_id.as_str(), r.rate, r.volume)),
            Some(("local-en", 3, 75))
        );
        assert!(recorded
            .iter()
            .any(|r| r.voice_id == "local-he" && r.rate == -2 && r.volume == 75));
        assert!(recorded
            .iter()
            .any(|r| r.voice_id == "local-ru" && r.rate == 1 && r.volume == 75));
        assert!(pipe.metrics().voice_switches >= 2);
        assert_eq!(pipe.metrics().utterances_completed, 1);
        Ok(())
    }

    #[test]
    fn disappeared_voice_and_remote_only_edge_voice_produce_explicit_safe_local_fallback(
    ) -> Result<(), String> {
        // Verify online Edge/Natural voice classification never passes as local.
        assert_eq!(
            classify_windows_sapi5_availability(
                "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Speech\\Voices\\Tokens\\NaturalVoiceEnumerator\\Edge-en-US-AriaNeural",
                "Microsoft Aria Online (Natural) - English (United States)"
            ),
            Availability::RemoteOnly
        );
        assert_eq!(
            classify_windows_sapi5_availability(
                "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Speech\\Voices\\Tokens\\TTS_MS_EN-US_ZIRA_11.0",
                "Microsoft Zira Desktop - English (United States)"
            ),
            Availability::VerifiedInstalledLocal
        );
        assert_eq!(
            classify_windows_onecore_availability(
                "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Speech_OneCore\\Voices\\Tokens\\MSTTS_V110_heIL_Asaf",
                "Microsoft Asaf"
            ),
            Availability::VerifiedInstalledLocal
        );
        assert_eq!(
            classify_macos_avspeech_availability(true),
            Availability::VerifiedInstalledLocal
        );
        assert_eq!(
            classify_macos_avspeech_availability(false),
            Availability::DownloadRequired
        );

        let gate = SessionGate::new(11);
        // Catalog contains ONLY local-en and a RemoteOnly Edge Hebrew voice (local-he disappeared!).
        let catalog = vec![
            OwnedCatalogVoice {
                provider: Provider::WindowsOneCore,
                opaque_id: "local-en".into(),
                display_name: "Microsoft Zira".into(),
                language_tag: Some("en-US".into()),
                availability: Availability::VerifiedInstalledLocal,
                is_novelty: false,
            },
            OwnedCatalogVoice {
                provider: Provider::WindowsOneCore,
                opaque_id: "NaturalVoiceEnumerator\\Edge-he-IL-Avri".into(),
                display_name: "Microsoft Avri Online (Natural)".into(),
                language_tag: Some("he-IL".into()),
                availability: Availability::RemoteOnly,
                is_novelty: false,
            },
        ];
        let sink = FakeNativeSynthesizer::new(Provider::WindowsOneCore, catalog);
        let settings = canonical_multilingual_settings(
            Provider::WindowsOneCore,
            ConfigMode::Auto,
            ConfigLanguage::English,
            None, // no explicit fallback_language -> safe local default fallback kicks in explicitly
            Some("local-en"),
            Some("NaturalVoiceEnumerator\\Edge-he-IL-Avri"),
            Some("disappeared-ru"),
            0,
            0,
            0,
            85,
        );
        let (mut pipe, notices) = MultilingualSpeechPipeline::new(sink, gate, settings, true)
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(notices.len(), 2);
        assert!(notices.iter().any(|n| {
            n.language == Some(ConfigLanguage::Hebrew)
                && n.status == VoiceStatus::RemoteOnly
                && matches!(n.action, FallbackAction::VerifiedLocalDefault { ref fallback_id } if fallback_id == "local-en")
        }));
        assert!(notices.iter().any(|n| {
            n.language == Some(ConfigLanguage::Russian)
                && n.status == VoiceStatus::NotInstalled
                && matches!(n.action, FallbackAction::VerifiedLocalDefault { ref fallback_id } if fallback_id == "local-en")
        }));

        // Speaking mixed text NEVER selects the RemoteOnly voice; falls back safely to local-en.
        let _ = pipe
            .enqueue(
                SpeechKind::Ordinary,
                Admission::Ordinary,
                "Hello שלום Привет",
                &[],
                &[],
                None,
                true,
            )
            .map_err(|e| format!("{e:?}"))?;
        drain_fake_pipeline(&mut pipe);
        assert!(!pipe.sink().recorded.is_empty());
        assert!(pipe
            .sink()
            .recorded
            .iter()
            .all(|r| r.voice_id == "local-en"));
        Ok(())
    }

    #[test]
    fn late_callback_after_interrupt_profile_change_or_app_switch_never_resumes_stale_utterance(
    ) -> Result<(), String> {
        let gate = SessionGate::new(12);
        let sink = FakeNativeSynthesizer::new(
            Provider::MacAvSpeech,
            sample_catalog(Provider::MacAvSpeech),
        );
        let settings = canonical_multilingual_settings(
            Provider::MacAvSpeech,
            ConfigMode::Auto,
            ConfigLanguage::English,
            Some(ConfigLanguage::English),
            Some("local-en"),
            Some("local-he"),
            Some("local-ru"),
            0,
            0,
            0,
            100,
        );
        let (mut pipe, _) =
            MultilingualSpeechPipeline::new(sink, Arc::clone(&gate), settings.clone(), true)
                .map_err(|e| format!("{e:?}"))?;

        let r1 = pipe
            .enqueue(
                SpeechKind::SayAll,
                Admission::Ordinary,
                "First sentence. שלום עולם. Привет мир!",
                &[],
                &[],
                None,
                true,
            )
            .map_err(|e| format!("{e:?}"))?;
        assert!(r1.planned_children >= 3);
        let (old_epoch, old_stream) = pipe.sink().last_stream().ok_or("missing stream")?;
        assert_eq!(pipe.sink().recorded.len(), 1);

        // Interruption / app switch invalidates output epoch.
        pipe.on_target_or_app_switch()
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(pipe.sink().cancel_calls, 2); // enqueue(interrupt) + on_target_or_app_switch

        // Late callbacks from old_epoch/old_stream MUST be rejected and NEVER dispatch child #2!
        assert_eq!(
            pipe.on_native_callback(NativeCallback {
                output_epoch: old_epoch,
                stream_id: old_stream,
                kind: NativeCallbackKind::Started,
            }),
            CallbackOutcome::RejectedStale
        );
        assert_eq!(
            pipe.on_native_callback(NativeCallback {
                output_epoch: old_epoch,
                stream_id: old_stream,
                kind: NativeCallbackKind::Finished,
            }),
            CallbackOutcome::RejectedStale
        );
        assert_eq!(
            pipe.on_native_callback(NativeCallback {
                output_epoch: old_epoch,
                stream_id: old_stream,
                kind: NativeCallbackKind::BackingReleased,
            }),
            CallbackOutcome::RejectedStale
        );
        assert_eq!(pipe.sink().recorded.len(), 1);
        assert_eq!(pipe.metrics().stale_callbacks_rejected, 3);

        // Profile reload mid-speech also invalidates in-flight callbacks and updates rate/volume.
        let _ = pipe
            .enqueue(
                SpeechKind::Ordinary,
                Admission::Ordinary,
                "Before reload. שלום",
                &[],
                &[],
                None,
                true,
            )
            .map_err(|e| format!("{e:?}"))?;
        let (pre_reload_epoch, pre_reload_stream) =
            pipe.sink().last_stream().ok_or("missing stream 2")?;
        let mut updated = settings;
        updated.volume = 55;
        if let Some(ref mut ml) = updated.multilingual {
            if let Some(ref mut en) = ml.voices.english {
                en.rate = 5;
            }
        }
        let _ = pipe
            .configure_profile(updated)
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(
            pipe.on_native_callback(NativeCallback {
                output_epoch: pre_reload_epoch,
                stream_id: pre_reload_stream,
                kind: NativeCallbackKind::BackingReleased,
            }),
            CallbackOutcome::RejectedStale
        );

        let _ = pipe
            .enqueue(
                SpeechKind::KeyboardFeedback,
                Admission::Ordinary,
                "After reload",
                &[],
                &[],
                None,
                true,
            )
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(
            pipe.sink().recorded.last().map(|r| (r.rate, r.volume)),
            Some((5, 55))
        );
        Ok(())
    }

    #[test]
    fn protected_content_and_readback_mismatch_are_refused() -> Result<(), String> {
        let gate = SessionGate::new(13);
        let mut sink = FakeNativeSynthesizer::new(
            Provider::WindowsSapi5,
            sample_catalog(Provider::WindowsSapi5),
        );
        sink.force_readback_rate_mismatch = Some(9);
        let settings = canonical_multilingual_settings(
            Provider::WindowsSapi5,
            ConfigMode::Auto,
            ConfigLanguage::English,
            None,
            Some("local-en"),
            Some("local-he"),
            Some("local-ru"),
            0,
            0,
            0,
            80,
        );
        let (mut pipe, _) = MultilingualSpeechPipeline::new(sink, gate, settings, true)
            .map_err(|e| format!("{e:?}"))?;

        assert_eq!(
            pipe.enqueue(
                SpeechKind::Ordinary,
                Admission::Protected,
                "synthetic-secret-password",
                &[],
                &[],
                None,
                true
            ),
            Err(PipelineError::ProtectedRefused)
        );
        assert_eq!(pipe.metrics().protected_refusals, 1);
        assert!(pipe.sink().recorded.is_empty());

        // Readback mismatch faults cleanly without submitting audio.
        assert_eq!(
            pipe.enqueue(
                SpeechKind::Ordinary,
                Admission::Ordinary,
                "Ordinary text",
                &[],
                &[],
                None,
                true
            ),
            Err(PipelineError::VoiceReadbackMismatch)
        );
        assert!(pipe.sink().recorded.is_empty());
        assert_eq!(pipe.metrics().utterances_faulted, 1);
        Ok(())
    }

    #[test]
    fn bounded_say_all_document_session_handoff_reconstructs_exact_prefix() -> Result<(), String> {
        let gate = SessionGate::new(14);
        let sink = FakeNativeSynthesizer::new(
            Provider::MacAvSpeech,
            sample_catalog(Provider::MacAvSpeech),
        );
        let settings = canonical_multilingual_settings(
            Provider::MacAvSpeech,
            ConfigMode::Auto,
            ConfigLanguage::English,
            Some(ConfigLanguage::English),
            Some("local-en"),
            Some("local-he"),
            Some("local-ru"),
            1,
            -1,
            2,
            90,
        );
        let (mut pipe, _) = MultilingualSpeechPipeline::new(sink, gate, settings, true)
            .map_err(|e| format!("{e:?}"))?;
        let text = "Intro line. שלום עולם. Привет мир!";
        let prefix = pipe
            .drive_bounded_say_all_unit(
                Admission::Ordinary,
                text,
                &[],
                &[],
                |sink, _native, _seg| {
                    sink.mark_idle();
                    Ok(true)
                },
            )
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(prefix.utf8, text.len());
        let reconstructed: String = pipe
            .sink()
            .recorded
            .iter()
            .map(|r| r.text.as_str())
            .collect();
        assert_eq!(reconstructed, text);
        Ok(())
    }

    #[test]
    fn priority_queue_suspend_resume_device_change_and_recovery_lifecycle() -> Result<(), String> {
        let gate = SessionGate::new(15);
        let sink = FakeNativeSynthesizer::new(
            Provider::WindowsOneCore,
            sample_catalog(Provider::WindowsOneCore),
        );
        let settings = canonical_multilingual_settings(
            Provider::WindowsOneCore,
            ConfigMode::Auto,
            ConfigLanguage::English,
            Some(ConfigLanguage::English),
            Some("local-en"),
            Some("local-he"),
            Some("local-ru"),
            0,
            0,
            0,
            80,
        );
        let (mut pipe, _) = MultilingualSpeechPipeline::new(sink, gate, settings, true)
            .map_err(|e| format!("{e:?}"))?;

        // Fill queue with active + 64 low-priority Document items, then verify a
        // high-priority KeyboardFeedback utterance evicts a low-priority item
        // and schedules ahead of queued background text.
        let first = pipe
            .enqueue(
                SpeechKind::Document,
                Admission::Ordinary,
                "Active background document.",
                &[],
                &[],
                None,
                false,
            )
            .map_err(|e| format!("{e:?}"))?;
        for idx in 0..MAX_PIPELINE_QUEUE {
            let _ = pipe
                .enqueue(
                    SpeechKind::Document,
                    Admission::Ordinary,
                    &format!("Queued background line {idx}."),
                    &[],
                    &[],
                    None,
                    false,
                )
                .map_err(|e| format!("{e:?}"))?;
        }
        assert_eq!(pipe.pending_len(), MAX_PIPELINE_QUEUE);
        let urgent = pipe
            .enqueue(
                SpeechKind::KeyboardFeedback,
                Admission::Ordinary,
                "Key echo alpha",
                &[],
                &[],
                None,
                false,
            )
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(pipe.pending_len(), MAX_PIPELINE_QUEUE);
        assert_eq!(pipe.metrics().low_priority_evictions, 1);

        // Complete first active utterance: next dispatched must be the urgent keyboard feedback!
        let first_stream = pipe
            .sink()
            .last_stream()
            .ok_or_else(|| "missing stream".to_owned())?
            .1;
        for kind in [
            NativeCallbackKind::Started,
            NativeCallbackKind::Finished,
            NativeCallbackKind::BackingReleased,
        ] {
            let _ = pipe.on_native_callback(NativeCallback {
                output_epoch: first.output_epoch,
                stream_id: first_stream,
                kind,
            });
        }
        let dispatched = pipe
            .sink()
            .recorded
            .last()
            .ok_or_else(|| "missing urgent dispatch".to_owned())?;
        assert_eq!(dispatched.text, "Key echo alpha");
        assert_eq!(dispatched.output_epoch, urgent.output_epoch);

        // Audio-device change cancels active utterance, invalidates stale callbacks, and recovers.
        let stale_stream = dispatched.stream_id;
        pipe.on_audio_device_change()
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(pipe.metrics().device_changes_handled, 1);
        assert_eq!(pipe.audio_lifecycle(), AudioLifecycleState::Running);
        assert_eq!(
            pipe.on_native_callback(NativeCallback {
                output_epoch: urgent.output_epoch,
                stream_id: stale_stream,
                kind: NativeCallbackKind::Finished,
            }),
            CallbackOutcome::RejectedStale
        );

        // Suspend rejects new enqueues until explicit resume; recover_sink restores cleanly.
        pipe.suspend().map_err(|e| format!("{e:?}"))?;
        assert!(pipe.is_suspended());
        assert_eq!(
            pipe.enqueue(
                SpeechKind::Ordinary,
                Admission::Ordinary,
                "Should not speak while suspended",
                &[],
                &[],
                None,
                true,
            ),
            Err(PipelineError::Sink(SinkError::Unavailable))
        );
        pipe.resume().map_err(|e| format!("{e:?}"))?;
        assert_eq!(pipe.audio_lifecycle(), AudioLifecycleState::Running);
        pipe.recover_sink().map_err(|e| format!("{e:?}"))?;
        assert_eq!(pipe.metrics().engine_recoveries, 1);
        let after = pipe
            .enqueue(
                SpeechKind::Ordinary,
                Admission::Ordinary,
                "Recovered speech",
                &[],
                &[],
                None,
                true,
            )
            .map_err(|e| format!("{e:?}"))?;
        assert!(after.output_epoch > urgent.output_epoch);
        Ok(())
    }
}
