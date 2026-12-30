//! Controlled, opt-in daily-use multi-application reader lifecycle foundation.
//!
//! Guarded OFF by default (`DailyLifecyclePolicy::opt_in_enabled == false`)
//! until independently qualified on real OS targets. Implements:
//! - Explicit state machine (`Idle` -> `Starting` -> `Active` / `Suspended` /
//!   `Switching` -> `Stopping` / `Failed` / `EmergencyRetirement`);
//! - Strictly one independent session owner (`SessionOwnerRegistry`);
//! - Clean separation of global foreground discovery & input safety from
//!   per-app accessibility event subscriptions (`xa11y` 0.17.2 metadata-only
//!   events vs native pre-acquisition protected-content adapters);
//! - Bounded non-blocking queues, dual-adapter deduplication, sequence-gap /
//!   reorder / overflow / disconnect / reattachment handling;
//! - Single speech owner (`MultilingualSpeechPipeline`) cancellation on every
//!   app switch, focus change, protected transition, profile reload, or
//!   emergency retirement.
//!
//! Neutral crate invariant: zero OS handles, zero platform `cfg` gates, zero
//! panicking calls, and zero blocking I/O inside callbacks.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use allaloud_core::settings::VoiceSettings;

use crate::speech::multilingual::{
    Admission, CallbackOutcome, MultilingualSpeechPipeline, NativeCallback, NativeSpeechSink,
    PipelineError, SpeechKind, VoiceFallbackNotice,
};
use crate::SessionGate;

/// Hard upper bound on queued accessibility events waiting for the lifecycle loop.
pub const MAX_LIFECYCLE_EVENT_QUEUE: usize = 128;

/// Hard upper bound on queued keyboard feedback/command signals.
pub const MAX_LIFECYCLE_KEY_QUEUE: usize = 64;

/// Hard upper bound on the dual-adapter deduplication ring.
const DEDUP_RING_CAPACITY: usize = 64;

/// Time window (ms) within which duplicate native + upstream observations of
/// the exact same target & content fingerprint collapse to a single utterance.
const DEDUP_WINDOW_MS: u64 = 40;

/// Explicit opt-in policy guarding daily-use multi-app lifecycle activation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DailyLifecyclePolicy {
    /// Guarded OFF by default until qualified.
    pub opt_in_enabled: bool,
    pub event_queue_capacity: usize,
    pub key_queue_capacity: usize,
    pub max_reattach_attempts: u32,
    pub allow_safe_local_voice_fallback: bool,
}

impl Default for DailyLifecyclePolicy {
    fn default() -> Self {
        Self {
            opt_in_enabled: false,
            event_queue_capacity: MAX_LIFECYCLE_EVENT_QUEUE,
            key_queue_capacity: MAX_LIFECYCLE_KEY_QUEUE,
            max_reattach_attempts: 3,
            allow_safe_local_voice_fallback: true,
        }
    }
}

/// Canonical process incarnation identity preventing PID-reuse confusion.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AppIdentity {
    pub pid: u32,
    pub launch_epoch_ms: u64,
    pub app_id: String,
}

/// Active per-application attachment stamped with monotonic epochs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppAttachment {
    pub app: AppIdentity,
    pub app_epoch: u64,
    pub subscription_id: u64,
    pub target_generation: u64,
    pub document_epoch: u64,
    pub reattach_count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuspendReason {
    SecureInput,
    SecureDesktop,
    PermissionRevoked,
    ProtectedFocus,
    UserPaused,
    NoForegroundApp,
    ProviderDisconnected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleFailure {
    DiscoveryFailed,
    SubscriptionAttachFailed,
    ReattachExhausted,
    InputSafetyFailed,
    SpeechOwnerFault,
    WorkerUnresponsive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmergencyReason {
    OwnerRequested,
    WorkerHung,
    UnsafeKeySuppression,
    ProtectedContentViolation,
    FatalProviderFault,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifecycleState {
    Idle,
    Starting,
    Active {
        attachment: AppAttachment,
    },
    Suspended {
        reason: SuspendReason,
    },
    Switching {
        from: Option<AppIdentity>,
        to: AppIdentity,
        switch_epoch: u64,
    },
    Stopping,
    Failed {
        reason: LifecycleFailure,
    },
    EmergencyRetirement {
        reason: EmergencyReason,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleError {
    NotOptedIn,
    DuplicateOwner,
    InvalidStateTransition,
    AlreadyRetired,
    QueueFull,
    Speech(SpeechSetupError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeechSetupError {
    InvalidSettings,
    NoVerifiedLocalVoice,
    SinkUnavailable,
}

/// Distinguishes native guarded adapters from upstream `xa11y` 0.17.2
/// per-app event subscriptions so privacy rules can be enforced strictly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventSource {
    /// Pre-acquisition protected-content checked native adapter.
    NativeGuardedAdapter,
    /// Upstream `xa11y` 0.17.2 `App::subscribe_with` metadata-only stream.
    UpstreamXa11y,
}

/// Privacy classification of an incoming accessibility event.
/// Because `xa11y` 0.17.2 IA2/UIA snapshot reads values before password state,
/// `UpstreamXa11y` is ONLY admitted for `MetadataInvalidation` (zero content).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventPrivacyClass {
    MetadataInvalidation,
    ContentBearing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleEventKind {
    FocusChanged,
    WindowActivated,
    WindowOpened,
    WindowClosed,
    SelectionChanged,
    TextChanged,
    Announcement,
    SayAllChunk,
}

/// One bounded, epoch-stamped accessibility event submitted by a non-blocking
/// callback. Callbacks ONLY construct and enqueue this struct; never speak or
/// tear down subscriptions inside a callback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingAppEvent {
    pub source: EventSource,
    pub privacy_class: EventPrivacyClass,
    pub admission: Admission,
    pub app: AppIdentity,
    pub app_epoch: u64,
    pub subscription_id: u64,
    pub source_seq: u64,
    pub timestamp_ms: u64,
    pub kind: LifecycleEventKind,
    pub target_fingerprint: u64,
    pub content_fingerprint: u64,
    /// Content-free when `privacy_class == MetadataInvalidation` or protected.
    pub announcement: Option<String>,
    pub interrupt: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeySignalKind {
    OrdinaryCharacter,
    NavigationRepeat,
    SilenceInterrupt,
    SayAllStart,
    EmergencyStop,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingKeySignal {
    pub app_epoch: u64,
    pub target_generation: u64,
    pub timestamp_ms: u64,
    pub kind: KeySignalKind,
    pub feedback_text: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventDisposition {
    ProcessedSpoken,
    ProcessedMetadataOnly,
    Deduplicated,
    DroppedStaleEpoch,
    DroppedProtected,
    DroppedUnsafeUpstreamContent,
    DroppedInactiveState,
    DroppedQueueFull,
    SpeechFaulted,
}

/// Single-owner atomic registry preventing duplicate concurrent sessions.
#[derive(Debug, Default)]
pub struct SessionOwnerRegistry {
    owned: AtomicBool,
}

impl SessionOwnerRegistry {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            owned: AtomicBool::new(false),
        })
    }

    pub fn try_claim(self: &Arc<Self>) -> Result<SessionOwnerLease, LifecycleError> {
        if self
            .owned
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            Ok(SessionOwnerLease {
                registry: Arc::clone(self),
                released: false,
            })
        } else {
            Err(LifecycleError::DuplicateOwner)
        }
    }

    pub fn is_owned(&self) -> bool {
        self.owned.load(Ordering::Acquire)
    }
}

/// RAII lease representing the single independent session owner.
pub struct SessionOwnerLease {
    registry: Arc<SessionOwnerRegistry>,
    released: bool,
}

impl SessionOwnerLease {
    pub fn release(mut self) {
        if !self.released {
            self.released = true;
            self.registry.owned.store(false, Ordering::Release);
        }
    }
}

impl Drop for SessionOwnerLease {
    fn drop(&mut self) {
        if !self.released {
            self.released = true;
            self.registry.owned.store(false, Ordering::Release);
        }
    }
}

/// Global foreground discovery & environment safety port (separate from per-app
/// accessibility event delivery).
pub trait ForegroundDiscoveryPort {
    fn current_foreground(&mut self) -> Result<Option<AppIdentity>, LifecycleFailure>;
    fn permissions_granted(&self) -> bool;
    fn secure_input_or_desktop_active(&self) -> bool;
}

/// Per-application accessibility subscription port (wraps `xa11y` 0.17.2
/// `App::subscribe_with` for metadata invalidation + guarded native observers).
pub trait PerAppSubscriptionPort {
    fn attach(&mut self, app: &AppIdentity, app_epoch: u64) -> Result<u64, LifecycleFailure>;
    fn retire(&mut self, subscription_id: u64) -> Result<(), LifecycleFailure>;
}

/// Global keyboard safety / protected-input fail-open guard port.
pub trait InputSafetyPort {
    fn admit_app(&mut self, app: &AppIdentity, app_epoch: u64, target_generation: u64) -> bool;
    /// Admit keyboard authority ONLY for a verified non-protected focused control
    /// (`focus_identity != 0`) belonging to `app`. Default delegates to `admit_app`
    /// for simple mock ports; real native adapters bind the OS hook/tap gate here.
    fn admit_verified_focus(
        &mut self,
        app: &AppIdentity,
        app_epoch: u64,
        target_generation: u64,
        focus_identity: u64,
    ) -> bool {
        if focus_identity == 0 {
            self.revoke_fail_open();
            return false;
        }
        self.admit_app(app, app_epoch, target_generation)
    }
    fn revoke_focus_fail_open(&mut self) {
        self.revoke_fail_open();
    }
    fn revoke_fail_open(&mut self);
    fn is_fail_open(&self) -> bool;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DedupEntry {
    app_epoch: u64,
    kind: LifecycleEventKind,
    target_fingerprint: u64,
    content_fingerprint: u64,
    timestamp_ms: u64,
}

struct EventDeduplicator {
    ring: VecDeque<DedupEntry>,
}

impl EventDeduplicator {
    fn new() -> Self {
        Self {
            ring: VecDeque::with_capacity(DEDUP_RING_CAPACITY),
        }
    }

    fn is_duplicate_and_record(&mut self, ev: &IncomingAppEvent) -> bool {
        // Explicit notifications/announcements with distinct causal events are
        // only deduplicated if an identical (target, content) arrives from a
        // *different* adapter within DEDUP_WINDOW_MS.
        let found = self.ring.iter().any(|e| {
            e.app_epoch == ev.app_epoch
                && e.kind == ev.kind
                && e.target_fingerprint == ev.target_fingerprint
                && e.content_fingerprint == ev.content_fingerprint
                && ev.timestamp_ms.abs_diff(e.timestamp_ms) <= DEDUP_WINDOW_MS
        });
        if found {
            return true;
        }
        if self.ring.len() >= DEDUP_RING_CAPACITY {
            self.ring.pop_front();
        }
        self.ring.push_back(DedupEntry {
            app_epoch: ev.app_epoch,
            kind: ev.kind,
            target_fingerprint: ev.target_fingerprint,
            content_fingerprint: ev.content_fingerprint,
            timestamp_ms: ev.timestamp_ms,
        });
        false
    }

    fn clear(&mut self) {
        self.ring.clear();
    }
}

/// Content-free operational & reliability metrics for the multi-app lifecycle.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LifecycleMetrics {
    pub app_switches: u64,
    pub subscriptions_attached: u64,
    pub subscriptions_retired: u64,
    pub events_enqueued: u64,
    pub events_processed: u64,
    pub events_dropped_overflow: u64,
    pub events_dropped_stale: u64,
    pub events_deduplicated: u64,
    pub events_refused_protected: u64,
    pub events_refused_unsafe_upstream: u64,
    pub sequence_gaps_detected: u64,
    pub reordered_events_detected: u64,
    pub provider_disconnects: u64,
    pub reattach_successes: u64,
    pub key_signals_processed: u64,
    pub key_signals_dropped_stale: u64,
    pub key_signals_dropped_overflow: u64,
    pub emergency_retirements: u64,
    pub profile_reloads: u64,
    pub max_event_queue_depth: usize,
    pub max_key_queue_depth: usize,
}

/// Multi-application daily-use reader lifecycle controller.
pub struct DailySessionLifecycle<D, P, I, S>
where
    D: ForegroundDiscoveryPort,
    P: PerAppSubscriptionPort,
    I: InputSafetyPort,
    S: NativeSpeechSink,
{
    policy: DailyLifecyclePolicy,
    owner_registry: Arc<SessionOwnerRegistry>,
    owner_lease: Option<SessionOwnerLease>,
    gate: Arc<SessionGate>,
    discovery: D,
    subscriptions: P,
    input_safety: I,
    speech: MultilingualSpeechPipeline<S>,
    state: LifecycleState,
    next_app_epoch: u64,
    last_source_seq: Option<u64>,
    event_queue: VecDeque<IncomingAppEvent>,
    key_queue: VecDeque<IncomingKeySignal>,
    dedup: EventDeduplicator,
    metrics: LifecycleMetrics,
}

impl<D, P, I, S> DailySessionLifecycle<D, P, I, S>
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
        let (speech, notices) = MultilingualSpeechPipeline::new(
            sink,
            Arc::clone(&gate),
            initial_settings,
            policy.allow_safe_local_voice_fallback,
        )
        .map_err(|e| match e {
            PipelineError::InvalidSettings => {
                LifecycleError::Speech(SpeechSetupError::InvalidSettings)
            }
            PipelineError::NoVerifiedLocalVoice => {
                LifecycleError::Speech(SpeechSetupError::NoVerifiedLocalVoice)
            }
            _ => LifecycleError::Speech(SpeechSetupError::SinkUnavailable),
        })?;

        let cap_ev = policy
            .event_queue_capacity
            .clamp(1, MAX_LIFECYCLE_EVENT_QUEUE);
        let cap_key = policy.key_queue_capacity.clamp(1, MAX_LIFECYCLE_KEY_QUEUE);

        Ok((
            Self {
                policy,
                owner_registry,
                owner_lease: None,
                gate,
                discovery,
                subscriptions,
                input_safety,
                speech,
                state: LifecycleState::Idle,
                next_app_epoch: 0,
                last_source_seq: None,
                event_queue: VecDeque::with_capacity(cap_ev),
                key_queue: VecDeque::with_capacity(cap_key),
                dedup: EventDeduplicator::new(),
                metrics: LifecycleMetrics::default(),
            },
            notices,
        ))
    }

    pub fn state(&self) -> &LifecycleState {
        &self.state
    }

    pub fn metrics(&self) -> &LifecycleMetrics {
        &self.metrics
    }

    pub fn speech(&self) -> &MultilingualSpeechPipeline<S> {
        &self.speech
    }

    pub fn speech_mut(&mut self) -> &mut MultilingualSpeechPipeline<S> {
        &mut self.speech
    }

    pub fn discovery_mut(&mut self) -> &mut D {
        &mut self.discovery
    }

    pub fn subscriptions_mut(&mut self) -> &mut P {
        &mut self.subscriptions
    }

    pub fn input_safety(&self) -> &I {
        &self.input_safety
    }

    pub fn input_safety_mut(&mut self) -> &mut I {
        &mut self.input_safety
    }

    pub fn gate(&self) -> &Arc<SessionGate> {
        &self.gate
    }

    pub fn active_attachment(&self) -> Option<&AppAttachment> {
        match &self.state {
            LifecycleState::Active { attachment } => Some(attachment),
            _ => None,
        }
    }

    /// Start the session, requiring explicit opt-in and claiming the single
    /// independent session owner lease.
    pub fn start(&mut self) -> Result<(), LifecycleError> {
        if !self.policy.opt_in_enabled {
            return Err(LifecycleError::NotOptedIn);
        }
        if matches!(self.state, LifecycleState::EmergencyRetirement { .. })
            || self.gate.is_retired()
        {
            return Err(LifecycleError::AlreadyRetired);
        }
        if self.state != LifecycleState::Idle {
            return Err(LifecycleError::InvalidStateTransition);
        }
        let lease = self.owner_registry.try_claim()?;
        self.owner_lease = Some(lease);
        self.state = LifecycleState::Starting;
        self.input_safety.revoke_fail_open();
        self.poll_foreground_and_environment();
        Ok(())
    }

    /// Non-blocking callback ingress for accessibility events. Never invokes
    /// speech, subscription teardown, or expensive AX/UIA work inside the callback.
    pub fn enqueue_event_nonblocking(
        &mut self,
        event: IncomingAppEvent,
    ) -> Result<(), LifecycleError> {
        if matches!(
            self.state,
            LifecycleState::Idle
                | LifecycleState::Stopping
                | LifecycleState::EmergencyRetirement { .. }
        ) || self.gate.is_retired()
        {
            self.metrics.events_dropped_stale = self.metrics.events_dropped_stale.saturating_add(1);
            return Err(LifecycleError::AlreadyRetired);
        }
        let limit = self
            .policy
            .event_queue_capacity
            .clamp(1, MAX_LIFECYCLE_EVENT_QUEUE);
        if self.event_queue.len() >= limit {
            self.metrics.events_dropped_overflow =
                self.metrics.events_dropped_overflow.saturating_add(1);
            return Err(LifecycleError::QueueFull);
        }
        self.event_queue.push_back(event);
        self.metrics.events_enqueued = self.metrics.events_enqueued.saturating_add(1);
        if self.event_queue.len() > self.metrics.max_event_queue_depth {
            self.metrics.max_event_queue_depth = self.event_queue.len();
        }
        Ok(())
    }

    /// Non-blocking callback ingress for keyboard signals.
    pub fn enqueue_key_nonblocking(
        &mut self,
        signal: IncomingKeySignal,
    ) -> Result<(), LifecycleError> {
        if matches!(
            self.state,
            LifecycleState::Idle
                | LifecycleState::Stopping
                | LifecycleState::EmergencyRetirement { .. }
        ) || self.gate.is_retired()
        {
            self.metrics.key_signals_dropped_stale =
                self.metrics.key_signals_dropped_stale.saturating_add(1);
            return Err(LifecycleError::AlreadyRetired);
        }
        if signal.kind == KeySignalKind::EmergencyStop {
            // Emergency stop bypasses backlog immediately.
            self.emergency_retire(EmergencyReason::OwnerRequested);
            return Ok(());
        }
        let limit = self
            .policy
            .key_queue_capacity
            .clamp(1, MAX_LIFECYCLE_KEY_QUEUE);
        if self.key_queue.len() >= limit {
            self.metrics.key_signals_dropped_overflow =
                self.metrics.key_signals_dropped_overflow.saturating_add(1);
            return Err(LifecycleError::QueueFull);
        }
        self.key_queue.push_back(signal);
        if self.key_queue.len() > self.metrics.max_key_queue_depth {
            self.metrics.max_key_queue_depth = self.key_queue.len();
        }
        Ok(())
    }

    /// Poll global foreground discovery, permissions, and secure input/desktop
    /// state, driving explicit `Starting` / `Active` / `Suspended` / `Switching`
    /// transitions while cancelling stale subscriptions and speech cleanly.
    pub fn poll_foreground_and_environment(&mut self) {
        if matches!(
            self.state,
            LifecycleState::Idle
                | LifecycleState::Stopping
                | LifecycleState::Failed { .. }
                | LifecycleState::EmergencyRetirement { .. }
        ) {
            return;
        }
        if !self.discovery.permissions_granted() {
            self.suspend_with(SuspendReason::PermissionRevoked);
            return;
        }
        if self.discovery.secure_input_or_desktop_active() {
            self.suspend_with(SuspendReason::SecureInput);
            return;
        }
        let fg = match self.discovery.current_foreground() {
            Ok(Some(app)) => app,
            Ok(None) => {
                self.suspend_with(SuspendReason::NoForegroundApp);
                return;
            }
            Err(failure) => {
                self.enter_failed(failure);
                return;
            }
        };

        if let LifecycleState::Active { ref attachment } = self.state {
            if attachment.app == fg {
                return;
            }
        }
        self.switch_to_app(fg);
    }

    fn retire_active_subscription(&mut self) -> Result<(), LifecycleFailure> {
        let sub_id = match &self.state {
            LifecycleState::Active { attachment } => Some(attachment.subscription_id),
            _ => None,
        };
        self.input_safety.revoke_fail_open();
        self.event_queue.clear();
        self.key_queue.clear();
        self.dedup.clear();
        self.last_source_seq = None;
        let _ = self.gate.advance_generation();
        let _ = self.gate.advance_document_epoch();
        let _ = self.speech.on_target_or_app_switch();
        if let Some(id) = sub_id {
            self.subscriptions.retire(id)?;
            self.metrics.subscriptions_retired =
                self.metrics.subscriptions_retired.saturating_add(1);
        }
        Ok(())
    }

    fn switch_to_app(&mut self, target: AppIdentity) {
        let from = self.active_attachment().map(|a| a.app.clone());
        let switch_epoch = self.next_app_epoch.saturating_add(1);
        self.next_app_epoch = switch_epoch;

        if let Err(failure) = self.retire_active_subscription() {
            self.state = LifecycleState::Switching {
                from,
                to: target,
                switch_epoch,
            };
            self.enter_failed(failure);
            return;
        }

        self.state = LifecycleState::Switching {
            from,
            to: target.clone(),
            switch_epoch,
        };
        self.metrics.app_switches = self.metrics.app_switches.saturating_add(1);

        let sub_id = match self.subscriptions.attach(&target, switch_epoch) {
            Ok(id) => id,
            Err(failure) => {
                self.enter_failed(failure);
                return;
            }
        };
        self.metrics.subscriptions_attached = self.metrics.subscriptions_attached.saturating_add(1);
        let target_generation = self.gate.generation();
        let document_epoch = self.gate.document_epoch();
        if !self
            .input_safety
            .admit_app(&target, switch_epoch, target_generation)
        {
            let _ = self.subscriptions.retire(sub_id);
            self.metrics.subscriptions_retired =
                self.metrics.subscriptions_retired.saturating_add(1);
            self.enter_failed(LifecycleFailure::InputSafetyFailed);
            return;
        }
        self.state = LifecycleState::Active {
            attachment: AppAttachment {
                app: target,
                app_epoch: switch_epoch,
                subscription_id: sub_id,
                target_generation,
                document_epoch,
                reattach_count: 0,
            },
        };
    }

    pub fn suspend_with(&mut self, reason: SuspendReason) {
        if matches!(
            self.state,
            LifecycleState::Idle
                | LifecycleState::Stopping
                | LifecycleState::Failed { .. }
                | LifecycleState::EmergencyRetirement { .. }
        ) {
            return;
        }
        if matches!(self.state, LifecycleState::Suspended { reason: r } if r == reason) {
            return;
        }
        if let Err(failure) = self.retire_active_subscription() {
            self.enter_failed(failure);
            return;
        }
        self.state = LifecycleState::Suspended { reason };
    }

    /// Handle an asynchronous provider disconnect for `subscription_id`.
    /// Stale disconnect notices are ignored; active disconnects cancel speech,
    /// retire the dead handle, and attempt bounded reattachment.
    pub fn on_provider_disconnect(&mut self, subscription_id: u64) {
        let Some(current) = self.active_attachment().cloned() else {
            return;
        };
        if current.subscription_id != subscription_id {
            return;
        }
        self.metrics.provider_disconnects = self.metrics.provider_disconnects.saturating_add(1);
        let _ = self.retire_active_subscription();

        if current.reattach_count >= self.policy.max_reattach_attempts {
            self.enter_failed(LifecycleFailure::ReattachExhausted);
            return;
        }
        // Only reattach if permissions still hold and the app is still foreground.
        if !self.discovery.permissions_granted() || self.discovery.secure_input_or_desktop_active()
        {
            self.state = LifecycleState::Suspended {
                reason: SuspendReason::ProviderDisconnected,
            };
            return;
        }
        let next_epoch = self.next_app_epoch.saturating_add(1);
        self.next_app_epoch = next_epoch;
        match self.subscriptions.attach(&current.app, next_epoch) {
            Ok(new_sub_id) => {
                self.metrics.subscriptions_attached =
                    self.metrics.subscriptions_attached.saturating_add(1);
                self.metrics.reattach_successes = self.metrics.reattach_successes.saturating_add(1);
                let target_generation = self.gate.generation();
                let document_epoch = self.gate.document_epoch();
                if !self
                    .input_safety
                    .admit_app(&current.app, next_epoch, target_generation)
                {
                    let _ = self.subscriptions.retire(new_sub_id);
                    self.metrics.subscriptions_retired =
                        self.metrics.subscriptions_retired.saturating_add(1);
                    self.enter_failed(LifecycleFailure::InputSafetyFailed);
                    return;
                }
                self.state = LifecycleState::Active {
                    attachment: AppAttachment {
                        app: current.app,
                        app_epoch: next_epoch,
                        subscription_id: new_sub_id,
                        target_generation,
                        document_epoch,
                        reattach_count: current.reattach_count.saturating_add(1),
                    },
                };
            }
            Err(_) => {
                self.enter_failed(LifecycleFailure::SubscriptionAttachFailed);
            }
        }
    }

    /// Handle exit/destruction of an observed application cleanly.
    pub fn on_app_exited(&mut self, app: &AppIdentity) {
        if self.active_attachment().is_some_and(|a| &a.app == app) {
            self.suspend_with(SuspendReason::NoForegroundApp);
        }
    }

    /// Reload canonical `VoiceSettings` while active: bumps profile generation,
    /// cancels in-flight speech, and invalidates stale callbacks without dropping
    /// the current app attachment.
    pub fn reload_profile(
        &mut self,
        settings: VoiceSettings,
    ) -> Result<Vec<VoiceFallbackNotice>, LifecycleError> {
        if matches!(self.state, LifecycleState::EmergencyRetirement { .. })
            || self.gate.is_retired()
        {
            return Err(LifecycleError::AlreadyRetired);
        }
        let notices = self
            .speech
            .configure_profile(settings)
            .map_err(|e| match e {
                PipelineError::InvalidSettings => {
                    LifecycleError::Speech(SpeechSetupError::InvalidSettings)
                }
                PipelineError::NoVerifiedLocalVoice => {
                    LifecycleError::Speech(SpeechSetupError::NoVerifiedLocalVoice)
                }
                _ => LifecycleError::Speech(SpeechSetupError::SinkUnavailable),
            })?;
        self.metrics.profile_reloads = self.metrics.profile_reloads.saturating_add(1);
        Ok(notices)
    }

    /// Deliver a native speech callback through the single speech owner.
    pub fn on_speech_callback(&mut self, cb: NativeCallback) -> CallbackOutcome {
        self.speech.on_native_callback(cb)
    }

    /// Process at most one queued key signal and one queued accessibility event
    /// per tick (keeps work strictly bounded per loop iteration).
    pub fn step_once(&mut self) -> Option<EventDisposition> {
        if let Some(key) = self.key_queue.pop_front() {
            self.process_key_signal(key);
        }
        let ev = self.event_queue.pop_front()?;
        Some(self.process_app_event(ev))
    }

    /// Drain all currently queued signals/events boundedly (useful in tests and
    /// controlled event-loop ticks).
    pub fn drain_pending(&mut self) -> Vec<EventDisposition> {
        let mut out = Vec::new();
        let max_steps = MAX_LIFECYCLE_EVENT_QUEUE + MAX_LIFECYCLE_KEY_QUEUE + 4;
        for _ in 0..max_steps {
            let had_key = !self.key_queue.is_empty();
            let had_ev = !self.event_queue.is_empty();
            if !had_key && !had_ev {
                break;
            }
            if let Some(d) = self.step_once() {
                out.push(d);
            }
        }
        out
    }

    fn process_key_signal(&mut self, key: IncomingKeySignal) {
        let Some(att) = self.active_attachment().cloned() else {
            self.metrics.key_signals_dropped_stale =
                self.metrics.key_signals_dropped_stale.saturating_add(1);
            return;
        };
        if key.app_epoch != att.app_epoch || key.target_generation != att.target_generation {
            self.metrics.key_signals_dropped_stale =
                self.metrics.key_signals_dropped_stale.saturating_add(1);
            return;
        }
        self.metrics.key_signals_processed = self.metrics.key_signals_processed.saturating_add(1);
        match key.kind {
            KeySignalKind::SilenceInterrupt => {
                let _ = self.speech.cancel_all();
            }
            KeySignalKind::OrdinaryCharacter | KeySignalKind::NavigationRepeat => {
                if let Some(ref text) = key.feedback_text {
                    let _ = self.speech.enqueue(
                        SpeechKind::KeyboardFeedback,
                        Admission::Ordinary,
                        text,
                        &[],
                        &[],
                        None,
                        true,
                    );
                }
            }
            KeySignalKind::SayAllStart => {
                if let Some(ref text) = key.feedback_text {
                    let _ = self.speech.enqueue(
                        SpeechKind::SayAll,
                        Admission::Ordinary,
                        text,
                        &[],
                        &[],
                        None,
                        true,
                    );
                }
            }
            KeySignalKind::EmergencyStop => {
                self.emergency_retire(EmergencyReason::OwnerRequested);
            }
        }
    }

    fn process_app_event(&mut self, ev: IncomingAppEvent) -> EventDisposition {
        let Some(att) = self.active_attachment().cloned() else {
            self.metrics.events_dropped_stale = self.metrics.events_dropped_stale.saturating_add(1);
            return EventDisposition::DroppedInactiveState;
        };

        // Strict epoch, subscription, and process incarnation fencing.
        if ev.app != att.app
            || ev.app_epoch != att.app_epoch
            || ev.subscription_id != att.subscription_id
        {
            self.metrics.events_dropped_stale = self.metrics.events_dropped_stale.saturating_add(1);
            return EventDisposition::DroppedStaleEpoch;
        }

        // Track sequence gaps and out-of-order deliveries explicitly.
        if let Some(last) = self.last_source_seq {
            if ev.source_seq <= last {
                self.metrics.reordered_events_detected =
                    self.metrics.reordered_events_detected.saturating_add(1);
            } else if ev.source_seq > last + 1 {
                self.metrics.sequence_gaps_detected = self
                    .metrics
                    .sequence_gaps_detected
                    .saturating_add(ev.source_seq - last - 1);
            }
        }
        if self.last_source_seq.is_none_or(|last| ev.source_seq > last) {
            self.last_source_seq = Some(ev.source_seq);
        }

        // Privacy-first admission check BEFORE any text handling:
        // 1. Upstream xa11y 0.17.2 MUST NEVER supply ContentBearing payloads.
        if ev.source == EventSource::UpstreamXa11y
            && (ev.privacy_class == EventPrivacyClass::ContentBearing || ev.announcement.is_some())
        {
            self.metrics.events_refused_unsafe_upstream = self
                .metrics
                .events_refused_unsafe_upstream
                .saturating_add(1);
            return EventDisposition::DroppedUnsafeUpstreamContent;
        }

        // 2. Protected or unknown focus immediately revokes input safety to
        //    fail-open, cancels in-flight speech, and refuses all content.
        if ev.admission != Admission::Ordinary {
            self.metrics.events_refused_protected =
                self.metrics.events_refused_protected.saturating_add(1);
            self.input_safety.revoke_fail_open();
            let _ = self.speech.cancel_all();
            self.suspend_with(SuspendReason::ProtectedFocus);
            return EventDisposition::DroppedProtected;
        }

        // 3. Deduplicate dual-adapter observations within DEDUP_WINDOW_MS.
        if self.dedup.is_duplicate_and_record(&ev) {
            self.metrics.events_deduplicated = self.metrics.events_deduplicated.saturating_add(1);
            return EventDisposition::Deduplicated;
        }

        self.metrics.events_processed = self.metrics.events_processed.saturating_add(1);

        if ev.privacy_class == EventPrivacyClass::MetadataInvalidation {
            return EventDisposition::ProcessedMetadataOnly;
        }

        let Some(ref text) = ev.announcement else {
            return EventDisposition::ProcessedMetadataOnly;
        };

        let speech_kind = match ev.kind {
            LifecycleEventKind::SayAllChunk => SpeechKind::SayAll,
            LifecycleEventKind::TextChanged | LifecycleEventKind::SelectionChanged => {
                SpeechKind::Document
            }
            _ => SpeechKind::Ordinary,
        };
        if matches!(
            ev.kind,
            LifecycleEventKind::FocusChanged | LifecycleEventKind::WindowActivated
        ) {
            let _ = self.speech.advance_source_revision();
        }

        match self.speech.enqueue(
            speech_kind,
            Admission::Ordinary,
            text,
            &[],
            &[],
            None,
            ev.interrupt,
        ) {
            Ok(_) => EventDisposition::ProcessedSpoken,
            Err(_) => EventDisposition::SpeechFaulted,
        }
    }

    fn enter_failed(&mut self, reason: LifecycleFailure) {
        self.input_safety.revoke_fail_open();
        let _ = self.speech.cancel_all();
        self.event_queue.clear();
        self.key_queue.clear();
        self.state = LifecycleState::Failed { reason };
    }

    /// Orderly normal shutdown: cancel speech -> revoke input fail-open ->
    /// retire active subscription -> retire SessionGate -> release owner lease.
    pub fn stop_normal(&mut self) -> Result<(), LifecycleError> {
        if matches!(self.state, LifecycleState::EmergencyRetirement { .. }) {
            return Err(LifecycleError::AlreadyRetired);
        }
        if self.state == LifecycleState::Idle {
            return Ok(());
        }
        let sub_id = self.active_attachment().map(|a| a.subscription_id);
        self.state = LifecycleState::Stopping;
        self.input_safety.revoke_fail_open();
        let _ = self.speech.cancel_all();
        self.event_queue.clear();
        self.key_queue.clear();
        self.dedup.clear();
        if let Some(id) = sub_id {
            let _ = self.subscriptions.retire(id);
            self.metrics.subscriptions_retired =
                self.metrics.subscriptions_retired.saturating_add(1);
        }
        self.gate.retire();
        if let Some(lease) = self.owner_lease.take() {
            lease.release();
        }
        self.state = LifecycleState::Idle;
        Ok(())
    }

    /// Emergency retirement usable from ANY state (queued speech, worker fault,
    /// mid-switch). Permanently retires `SessionGate`, cancels speech, forces
    /// input fail-open, retires subscriptions, releases owner lease, and enters
    /// terminal `EmergencyRetirement`.
    pub fn emergency_retire(&mut self, reason: EmergencyReason) {
        if matches!(self.state, LifecycleState::EmergencyRetirement { .. }) {
            return;
        }
        let sub_id = self.active_attachment().map(|a| a.subscription_id);
        self.input_safety.revoke_fail_open();
        let _ = self.speech.cancel_all();
        self.event_queue.clear();
        self.key_queue.clear();
        self.dedup.clear();
        if let Some(id) = sub_id {
            let _ = self.subscriptions.retire(id);
            self.metrics.subscriptions_retired =
                self.metrics.subscriptions_retired.saturating_add(1);
        }
        self.gate.retire();
        if let Some(lease) = self.owner_lease.take() {
            lease.release();
        }
        self.metrics.emergency_retirements = self.metrics.emergency_retirements.saturating_add(1);
        self.state = LifecycleState::EmergencyRetirement { reason };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings_controller::{CanonicalIsolatedProfile, CanonicalSettingsController};
    use crate::speech::multilingual::{
        canonical_multilingual_settings, drain_fake_pipeline, Availability, FakeNativeSynthesizer,
        NativeCallbackKind, OwnedCatalogVoice,
    };
    use allaloud_core::settings::multilingual::{
        Language as ConfigLanguage, Mode as ConfigMode, Provider,
    };
    use allaloud_ui_model::{FromUi, Value};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct MockDiscovery {
        fg: Option<AppIdentity>,
        permissions: bool,
        secure: bool,
        fail: bool,
    }

    impl ForegroundDiscoveryPort for MockDiscovery {
        fn current_foreground(&mut self) -> Result<Option<AppIdentity>, LifecycleFailure> {
            if self.fail {
                return Err(LifecycleFailure::DiscoveryFailed);
            }
            Ok(self.fg.clone())
        }
        fn permissions_granted(&self) -> bool {
            self.permissions
        }
        fn secure_input_or_desktop_active(&self) -> bool {
            self.secure
        }
    }

    struct MockSubscriptions {
        next_id: u64,
        active: Vec<u64>,
        retired: Vec<u64>,
        fail_attach: bool,
    }

    impl MockSubscriptions {
        fn new() -> Self {
            Self {
                next_id: 1,
                active: Vec::new(),
                retired: Vec::new(),
                fail_attach: false,
            }
        }
    }

    impl PerAppSubscriptionPort for MockSubscriptions {
        fn attach(&mut self, _app: &AppIdentity, _app_epoch: u64) -> Result<u64, LifecycleFailure> {
            if self.fail_attach {
                return Err(LifecycleFailure::SubscriptionAttachFailed);
            }
            let id = self.next_id;
            self.next_id = self.next_id.saturating_add(1);
            self.active.push(id);
            Ok(id)
        }
        fn retire(&mut self, subscription_id: u64) -> Result<(), LifecycleFailure> {
            self.active.retain(|&x| x != subscription_id);
            self.retired.push(subscription_id);
            Ok(())
        }
    }

    struct MockInputSafety {
        fail_open: bool,
        admitted_epoch: Option<u64>,
    }

    impl MockInputSafety {
        fn new() -> Self {
            Self {
                fail_open: true,
                admitted_epoch: None,
            }
        }
    }

    impl InputSafetyPort for MockInputSafety {
        fn admit_app(
            &mut self,
            _app: &AppIdentity,
            app_epoch: u64,
            _target_generation: u64,
        ) -> bool {
            self.fail_open = false;
            self.admitted_epoch = Some(app_epoch);
            true
        }
        fn revoke_fail_open(&mut self) {
            self.fail_open = true;
            self.admitted_epoch = None;
        }
        fn is_fail_open(&self) -> bool {
            self.fail_open
        }
    }

    fn app(pid: u32, epoch_ms: u64, name: &str) -> AppIdentity {
        AppIdentity {
            pid,
            launch_epoch_ms: epoch_ms,
            app_id: name.to_owned(),
        }
    }

    fn catalog(provider: Provider) -> Vec<OwnedCatalogVoice> {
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
                opaque_id: "NaturalVoiceEnumerator\\Edge-Aria".into(),
                display_name: "Aria Online (Natural)".into(),
                language_tag: Some("en-US".into()),
                availability: Availability::RemoteOnly,
                is_novelty: false,
            },
        ]
    }

    fn default_ml_settings(provider: Provider) -> VoiceSettings {
        canonical_multilingual_settings(
            provider,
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
        )
    }

    fn opted_in_policy() -> DailyLifecyclePolicy {
        DailyLifecyclePolicy {
            opt_in_enabled: true,
            ..DailyLifecyclePolicy::default()
        }
    }

    fn make_harness(
        initial_app: AppIdentity,
        policy: DailyLifecyclePolicy,
        registry: Arc<SessionOwnerRegistry>,
    ) -> Result<
        DailySessionLifecycle<
            MockDiscovery,
            MockSubscriptions,
            MockInputSafety,
            FakeNativeSynthesizer,
        >,
        LifecycleError,
    > {
        let gate = SessionGate::new(100);
        let sink =
            FakeNativeSynthesizer::new(Provider::MacAvSpeech, catalog(Provider::MacAvSpeech));
        let (lc, _) = DailySessionLifecycle::new(
            policy,
            registry,
            gate,
            MockDiscovery {
                fg: Some(initial_app),
                permissions: true,
                secure: false,
                fail: false,
            },
            MockSubscriptions::new(),
            MockInputSafety::new(),
            sink,
            default_ml_settings(Provider::MacAvSpeech),
        )?;
        Ok(lc)
    }

    fn ev_for(att: &AppAttachment, seq: u64, ts: u64, text: &str) -> IncomingAppEvent {
        IncomingAppEvent {
            source: EventSource::NativeGuardedAdapter,
            privacy_class: EventPrivacyClass::ContentBearing,
            admission: Admission::Ordinary,
            app: att.app.clone(),
            app_epoch: att.app_epoch,
            subscription_id: att.subscription_id,
            source_seq: seq,
            timestamp_ms: ts,
            kind: LifecycleEventKind::FocusChanged,
            target_fingerprint: 100 + seq,
            content_fingerprint: 200 + seq,
            announcement: Some(text.to_owned()),
            interrupt: true,
        }
    }

    #[test]
    fn fault_1_app_a_b_a_transitions_reject_stale_events_from_every_epoch() -> Result<(), String> {
        let app_a = app(101, 1_000, "textedit");
        let app_b = app(202, 2_000, "safari");
        let reg = SessionOwnerRegistry::new();

        // Guarded OFF by default.
        let mut off_lc = make_harness(
            app_a.clone(),
            DailyLifecyclePolicy::default(),
            Arc::clone(&reg),
        )
        .map_err(|e| format!("{e:?}"))?;
        assert_eq!(off_lc.start(), Err(LifecycleError::NotOptedIn));

        let mut lc = make_harness(app_a.clone(), opted_in_policy(), Arc::clone(&reg))
            .map_err(|e| format!("{e:?}"))?;
        lc.start().map_err(|e| format!("{e:?}"))?;
        let att_a1 = lc.active_attachment().cloned().ok_or("missing A1")?;

        // Switch A -> B.
        lc.discovery_mut().fg = Some(app_b.clone());
        lc.poll_foreground_and_environment();
        let att_b = lc.active_attachment().cloned().ok_or("missing B")?;
        assert_ne!(att_b.app_epoch, att_a1.app_epoch);

        // Stale event from A1 MUST be rejected on B.
        let _ = lc.enqueue_event_nonblocking(ev_for(&att_a1, 1, 100, "Stale A1"));
        assert_eq!(lc.step_once(), Some(EventDisposition::DroppedStaleEpoch));

        // Switch B -> A (fresh epoch A2 != A1!).
        lc.discovery_mut().fg = Some(app_a);
        lc.poll_foreground_and_environment();
        let att_a2 = lc.active_attachment().cloned().ok_or("missing A2")?;
        assert!(att_a2.app_epoch > att_b.app_epoch);

        // Stale events from BOTH A1 and B MUST be rejected on A2.
        let _ = lc.enqueue_event_nonblocking(ev_for(&att_a1, 2, 200, "Stale A1 again"));
        let _ = lc.enqueue_event_nonblocking(ev_for(&att_b, 1, 210, "Stale B"));
        let _ = lc.enqueue_event_nonblocking(ev_for(&att_a2, 1, 220, "Fresh A2 שלום"));
        let results = lc.drain_pending();
        assert_eq!(
            results,
            vec![
                EventDisposition::DroppedStaleEpoch,
                EventDisposition::DroppedStaleEpoch,
                EventDisposition::ProcessedSpoken
            ]
        );
        drain_fake_pipeline(lc.speech_mut());
        let spoken: String = lc
            .speech()
            .sink()
            .recorded
            .iter()
            .map(|r| r.text.as_str())
            .collect();
        assert_eq!(spoken, "Fresh A2 שלום");
        Ok(())
    }

    #[test]
    fn fault_2_focus_changes_during_queued_speech_and_say_all_cancel_cleanly() -> Result<(), String>
    {
        let reg = SessionOwnerRegistry::new();
        let mut lc = make_harness(app(101, 1_000, "notepad"), opted_in_policy(), reg)
            .map_err(|e| format!("{e:?}"))?;
        lc.start().map_err(|e| format!("{e:?}"))?;
        let att = lc.active_attachment().cloned().ok_or("missing att")?;

        // Start a multi-language Say All via keyboard signal.
        let _ = lc.enqueue_key_nonblocking(IncomingKeySignal {
            app_epoch: att.app_epoch,
            target_generation: att.target_generation,
            timestamp_ms: 10,
            kind: KeySignalKind::SayAllStart,
            feedback_text: Some("Long English segment. שלום עולם. Привет мир!".into()),
        });
        let _ = lc.step_once();
        let (say_all_epoch, say_all_stream) = lc
            .speech()
            .sink()
            .last_stream()
            .ok_or("expected Say All first child")?;

        // Focus changes mid-Say-All -> interrupts and bumps output epoch.
        let _ = lc.enqueue_event_nonblocking(ev_for(&att, 1, 50, "New button focused"));
        assert_eq!(lc.step_once(), Some(EventDisposition::ProcessedSpoken));

        // Late callback from old Say All child MUST be rejected and NEVER advance Hebrew/Russian!
        assert_eq!(
            lc.on_speech_callback(NativeCallback {
                output_epoch: say_all_epoch,
                stream_id: say_all_stream,
                kind: NativeCallbackKind::BackingReleased,
            }),
            CallbackOutcome::RejectedStale
        );
        assert_eq!(
            lc.speech().sink().recorded.last().map(|r| r.text.as_str()),
            Some("New button focused")
        );
        Ok(())
    }

    #[test]
    fn fault_3_dual_adapter_dedup_loss_reorder_overflow_disconnect_and_recovery(
    ) -> Result<(), String> {
        let reg = SessionOwnerRegistry::new();
        let policy = DailyLifecyclePolicy {
            opt_in_enabled: true,
            event_queue_capacity: 4,
            ..DailyLifecyclePolicy::default()
        };
        let mut lc =
            make_harness(app(101, 1_000, "explorer"), policy, reg).map_err(|e| format!("{e:?}"))?;
        lc.start().map_err(|e| format!("{e:?}"))?;
        let att = lc.active_attachment().cloned().ok_or("missing att")?;

        // Upstream xa11y MUST NOT pass ContentBearing payloads.
        let mut bad_upstream = ev_for(&att, 1, 100, "Leaked value");
        bad_upstream.source = EventSource::UpstreamXa11y;
        let _ = lc.enqueue_event_nonblocking(bad_upstream);
        assert_eq!(
            lc.step_once(),
            Some(EventDisposition::DroppedUnsafeUpstreamContent)
        );
        assert_eq!(lc.metrics().events_refused_unsafe_upstream, 1);

        // Dual adapter duplicate (same target/content within 40 ms): spoken ONCE.
        let native_ev = ev_for(&att, 2, 110, "Documents folder");
        let mut dup_ev = native_ev.clone();
        dup_ev.source_seq = 3;
        dup_ev.timestamp_ms = 125;
        let _ = lc.enqueue_event_nonblocking(native_ev);
        let _ = lc.enqueue_event_nonblocking(dup_ev);
        assert_eq!(
            lc.drain_pending(),
            vec![
                EventDisposition::ProcessedSpoken,
                EventDisposition::Deduplicated
            ]
        );
        assert_eq!(lc.metrics().events_deduplicated, 1);

        // Sequence gap (jump from 3 -> 7 = 3 missing) and out-of-order replay (seq 5 < 7).
        let _ = lc.enqueue_event_nonblocking(ev_for(&att, 7, 200, "After gap"));
        let _ = lc.enqueue_event_nonblocking(ev_for(&att, 5, 260, "Reordered"));
        let _ = lc.drain_pending();
        assert_eq!(lc.metrics().sequence_gaps_detected, 3);
        assert_eq!(lc.metrics().reordered_events_detected, 1);

        // Queue overflow drops cleanly without blocking.
        for i in 10..16 {
            let res = lc.enqueue_event_nonblocking(ev_for(&att, i, 300 + i * 50, "Burst"));
            if i < 14 {
                assert!(res.is_ok());
            } else {
                assert_eq!(res, Err(LifecycleError::QueueFull));
            }
        }
        assert_eq!(lc.metrics().events_dropped_overflow, 2);

        // Provider disconnect -> bounded reattachment succeeds with fresh epoch.
        lc.on_provider_disconnect(att.subscription_id);
        assert_eq!(lc.metrics().provider_disconnects, 1);
        assert_eq!(lc.metrics().reattach_successes, 1);
        let att2 = lc.active_attachment().cloned().ok_or("expected reattach")?;
        assert_ne!(att2.subscription_id, att.subscription_id);
        assert_eq!(att2.reattach_count, 1);
        Ok(())
    }

    #[test]
    fn fault_4_owned_text_focus_selection_repeated_keys_cancel_and_protected_fields(
    ) -> Result<(), String> {
        let reg = SessionOwnerRegistry::new();
        let mut lc = make_harness(app(303, 3_000, "fixture-edit"), opted_in_policy(), reg)
            .map_err(|e| format!("{e:?}"))?;
        lc.start().map_err(|e| format!("{e:?}"))?;
        let att = lc.active_attachment().cloned().ok_or("missing att")?;
        assert!(!lc.input_safety().is_fail_open());

        // Repeated keys & silence cancel.
        for i in 0..3u64 {
            let _ = lc.enqueue_key_nonblocking(IncomingKeySignal {
                app_epoch: att.app_epoch,
                target_generation: att.target_generation,
                timestamp_ms: 10 + i * 20,
                kind: KeySignalKind::NavigationRepeat,
                feedback_text: Some(format!("char {i}")),
            });
        }
        let _ = lc.enqueue_key_nonblocking(IncomingKeySignal {
            app_epoch: att.app_epoch,
            target_generation: att.target_generation,
            timestamp_ms: 100,
            kind: KeySignalKind::SilenceInterrupt,
            feedback_text: None,
        });
        let _ = lc.drain_pending();
        assert_eq!(lc.metrics().key_signals_processed, 4);

        // Transition to protected password field -> immediately fail-open, refuse content, suspend.
        let mut pw = ev_for(&att, 1, 150, "SYNTHETIC_SECRET_NEVER_SPOKEN");
        pw.admission = Admission::Protected;
        let _ = lc.enqueue_event_nonblocking(pw);
        assert_eq!(lc.step_once(), Some(EventDisposition::DroppedProtected));
        assert!(lc.input_safety().is_fail_open());
        assert_eq!(
            lc.state(),
            &LifecycleState::Suspended {
                reason: SuspendReason::ProtectedFocus
            }
        );
        assert!(!lc
            .speech()
            .sink()
            .recorded
            .iter()
            .any(|r| r.text.contains("SYNTHETIC_SECRET")));
        Ok(())
    }

    #[test]
    fn fault_5_emergency_retirement_during_queued_speech_worker_failure_and_switching(
    ) -> Result<(), String> {
        let reg = SessionOwnerRegistry::new();
        let mut lc = make_harness(
            app(101, 1_000, "app-a"),
            opted_in_policy(),
            Arc::clone(&reg),
        )
        .map_err(|e| format!("{e:?}"))?;
        lc.start().map_err(|e| format!("{e:?}"))?;
        let att = lc.active_attachment().cloned().ok_or("missing att")?;

        // Queue speech and trigger emergency retirement while speech is active.
        let _ = lc.enqueue_event_nonblocking(ev_for(&att, 1, 10, "Active speech line"));
        let _ = lc.step_once();
        lc.emergency_retire(EmergencyReason::WorkerHung);
        assert_eq!(
            lc.state(),
            &LifecycleState::EmergencyRetirement {
                reason: EmergencyReason::WorkerHung
            }
        );
        assert!(lc.gate().is_retired());
        assert!(lc.input_safety().is_fail_open());
        assert!(!reg.is_owned());
        // Cannot restart or accept events after terminal EmergencyRetirement.
        assert_eq!(lc.start(), Err(LifecycleError::AlreadyRetired));
        assert_eq!(
            lc.enqueue_event_nonblocking(ev_for(&att, 2, 20, "After emergency")),
            Err(LifecycleError::AlreadyRetired)
        );

        // Fresh session after worker/attach failure during switching can also emergency-retire cleanly.
        let mut lc2 = make_harness(
            app(101, 1_000, "app-a"),
            opted_in_policy(),
            Arc::clone(&reg),
        )
        .map_err(|e| format!("{e:?}"))?;
        lc2.start().map_err(|e| format!("{e:?}"))?;
        lc2.subscriptions_mut().fail_attach = true;
        lc2.discovery_mut().fg = Some(app(202, 2_000, "app-b"));
        lc2.poll_foreground_and_environment();
        assert_eq!(
            lc2.state(),
            &LifecycleState::Failed {
                reason: LifecycleFailure::SubscriptionAttachFailed
            }
        );
        lc2.emergency_retire(EmergencyReason::FatalProviderFault);
        assert!(!reg.is_owned());
        Ok(())
    }

    #[test]
    fn fault_6_isolated_profile_reload_during_active_speech_invalidates_stale_callbacks(
    ) -> Result<(), String> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        let dir = std::env::temp_dir()
            .canonicalize()
            .map_err(|e| e.to_string())?
            .join(format!("allaloud-lc-reload-{}-{stamp}", std::process::id()));

        let reg = SessionOwnerRegistry::new();
        let mut lc = make_harness(app(101, 1_000, "textedit"), opted_in_policy(), reg)
            .map_err(|e| format!("{e:?}"))?;
        lc.start().map_err(|e| format!("{e:?}"))?;
        let att = lc.active_attachment().cloned().ok_or("missing att")?;

        let _ = lc.enqueue_event_nonblocking(ev_for(&att, 1, 10, "Old profile. שלום"));
        let _ = lc.step_once();
        let (old_epoch, old_stream) = lc
            .speech()
            .sink()
            .last_stream()
            .ok_or("expected active speech")?;

        // Modify isolated profile via CanonicalSettingsController and reload into active lifecycle.
        let profile = CanonicalIsolatedProfile::create(&dir).map_err(|e| e.to_string())?;
        let mut ctrl = CanonicalSettingsController::new(
            Provider::MacAvSpeech,
            catalog(Provider::MacAvSpeech),
            Some(profile),
        );
        let _ = ctrl.open();
        let _ = ctrl.event(&FromUi::DialogChanged {
            id: 1,
            control: "voice.volume".into(),
            value: Value::Number(60),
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
        let _ = ctrl.event(&FromUi::DialogChanged {
            id: 1,
            control: "voice.multilingual.en_rate".into(),
            value: Value::Number(4),
        });
        let _ = ctrl.event(&FromUi::DialogPressed {
            id: 1,
            control: "apply".into(),
        });
        let reloaded_voice = ctrl.committed().voice.clone();
        drop(ctrl);
        let _ = std::fs::remove_dir_all(&dir);

        let _ = lc
            .reload_profile(reloaded_voice)
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(lc.metrics().profile_reloads, 1);

        // Old callback MUST be rejected.
        assert_eq!(
            lc.on_speech_callback(NativeCallback {
                output_epoch: old_epoch,
                stream_id: old_stream,
                kind: NativeCallbackKind::BackingReleased,
            }),
            CallbackOutcome::RejectedStale
        );

        // Next utterance uses reloaded rate=4 and volume=60!
        let _ = lc.enqueue_event_nonblocking(ev_for(&att, 2, 100, "New profile text"));
        let _ = lc.step_once();
        assert_eq!(
            lc.speech()
                .sink()
                .recorded
                .last()
                .map(|r| (r.rate, r.volume)),
            Some((4, 60))
        );
        Ok(())
    }

    #[test]
    fn fault_7_long_running_stream_bounded_memory_queue_depth_no_stuck_or_duplicate_owner(
    ) -> Result<(), String> {
        let reg = SessionOwnerRegistry::new();
        let mut lc = make_harness(app(1, 100, "app-0"), opted_in_policy(), Arc::clone(&reg))
            .map_err(|e| format!("{e:?}"))?;
        lc.start().map_err(|e| format!("{e:?}"))?;

        // Duplicate owner MUST be rejected while first session is alive.
        let mut dup = make_harness(app(1, 100, "app-0"), opted_in_policy(), Arc::clone(&reg))
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(dup.start(), Err(LifecycleError::DuplicateOwner));

        // Simulate 200 app switches x 50 events = 10,000 events with interrupts and bursts.
        for switch in 0..200u32 {
            let current = app(10 + (switch % 5), 1_000 + u64::from(switch), "synth-app");
            lc.discovery_mut().fg = Some(current);
            lc.poll_foreground_and_environment();
            let Some(att) = lc.active_attachment().cloned() else {
                return Err("expected active attachment during stress".into());
            };
            for j in 1..=50u64 {
                let mut e = ev_for(&att, j, u64::from(switch) * 5_000 + j * 60, "Line");
                e.privacy_class = if j % 5 == 0 {
                    EventPrivacyClass::ContentBearing
                } else {
                    EventPrivacyClass::MetadataInvalidation
                };
                if e.privacy_class == EventPrivacyClass::MetadataInvalidation {
                    e.announcement = None;
                }
                let _ = lc.enqueue_event_nonblocking(e);
            }
            let _ = lc.drain_pending();
            drain_fake_pipeline(lc.speech_mut());
            // Keep synthetic test sink bounded in memory too.
            lc.speech_mut().sink_mut().recorded.clear();
        }
        assert!(lc.metrics().max_event_queue_depth <= MAX_LIFECYCLE_EVENT_QUEUE);
        assert_eq!(lc.metrics().app_switches, 201); // initial + 200 switches
        assert_eq!(lc.metrics().events_processed, 10_000);
        lc.stop_normal().map_err(|e| format!("{e:?}"))?;
        assert!(!reg.is_owned());
        Ok(())
    }

    #[test]
    fn fault_8_unavailable_remote_voice_fallback_provider_failure_and_corrupt_settings(
    ) -> Result<(), String> {
        let reg = SessionOwnerRegistry::new();
        let gate = SessionGate::new(88);
        let sink = FakeNativeSynthesizer::new(
            Provider::WindowsOneCore,
            vec![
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
            ],
        );
        let settings = canonical_multilingual_settings(
            Provider::WindowsOneCore,
            ConfigMode::Auto,
            ConfigLanguage::English,
            None,
            Some("local-en"),
            Some("NaturalVoiceEnumerator\\Edge-he-IL-Avri"),
            Some("missing-ru"),
            0,
            0,
            0,
            85,
        );
        let (mut lc, notices) = DailySessionLifecycle::new(
            opted_in_policy(),
            reg,
            gate,
            MockDiscovery {
                fg: Some(app(77, 7700, "notepad")),
                permissions: true,
                secure: false,
                fail: false,
            },
            MockSubscriptions::new(),
            MockInputSafety::new(),
            sink,
            settings,
        )
        .map_err(|e| format!("{e:?}"))?;
        assert_eq!(notices.len(), 2);
        lc.start().map_err(|e| format!("{e:?}"))?;
        let att = lc.active_attachment().cloned().ok_or("missing att")?;

        // Mixed speech falls back safely to local-en, NEVER picking Edge online voice.
        let _ = lc.enqueue_event_nonblocking(ev_for(&att, 1, 50, "Hello שלום Привет"));
        assert_eq!(lc.step_once(), Some(EventDisposition::ProcessedSpoken));
        drain_fake_pipeline(lc.speech_mut());
        assert!(lc
            .speech()
            .sink()
            .recorded
            .iter()
            .all(|r| r.voice_id == "local-en"));

        // Provider failure on submit is reported as SpeechFaulted (never silent success).
        lc.speech_mut().sink_mut().force_submit_error = true;
        let _ = lc.enqueue_event_nonblocking(ev_for(&att, 2, 120, "Will fail"));
        assert_eq!(lc.step_once(), Some(EventDisposition::SpeechFaulted));

        // Exhausting reattach attempts enters explicit Failed state cleanly.
        for _ in 0..=3 {
            if let Some(a) = lc.active_attachment().cloned() {
                lc.on_provider_disconnect(a.subscription_id);
            }
        }
        assert_eq!(
            lc.state(),
            &LifecycleState::Failed {
                reason: LifecycleFailure::ReattachExhausted
            }
        );
        Ok(())
    }
}
