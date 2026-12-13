//! A system's accessibility events: the focus, menus, text and values, as the engine takes them.

pub mod document_publication;
pub mod notification_output;

use crate::event_budget::{event_bytes, MeasuredQueryFacts, QueueBudget, Reservation};
use crate::live_state::LiveState;
pub use crate::live_state::{LiveContext, LiveLease, ProviderHealth, HEALTH_LEASE};
use crate::RuntimeError;
use okur_core::event::{AccessibilityEvent, LiveRegionEvent, Politeness};
use okur_core::semantic_contract::{
    Admission, ErrorCode, LiveMetadata, ProviderInstanceId, Scope, ScopeMatch, ScopeState,
    Sensitivity, Sequence, ShedReason, SourceRef, SourceSequence,
};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, RwLock, Weak};
use tokio::sync::mpsc::UnboundedSender;

/// Where a system's events go, in order: the runtime's event loop.
#[derive(Clone)]
pub struct EventSink {
    sender: EventSender,
    document: DocumentEpoch,
    workers: crate::watchdog::Registry,
    admission_sequence: Arc<AtomicU64>,
    console_echoes: Arc<AtomicU64>,
    live: Arc<RwLock<LiveState>>,
    command_generation: Arc<AtomicU64>,
    command_admission: Arc<std::sync::OnceLock<crate::command_admission::WeakCommandAdmission>>,
    requests: crate::native_requests::RequestRegistry,
    mouse_tail: MouseTail,
    reduction: Arc<AtomicU8>,
}

// The legacy engine is not a transactional reducer: it can call native ports
// and output during mutation. Serialize logical entry with lifecycle state,
// never hold a lifecycle lock across that engine work. A conflicting lifecycle
// transition poisons the session, not a later generation of the same engine.
const REDUCTION_IDLE: u8 = 0;
const REDUCTION_ACTIVE: u8 = 1;
const REDUCTION_RETIRED: u8 = 2;

pub(crate) struct ReductionGuard<'a> {
    sink: &'a EventSink,
    epoch: Option<u64>,
}

impl Drop for ReductionGuard<'_> {
    fn drop(&mut self) {
        if !self.sink.document.accepts(self.epoch) {
            self.sink
                .fault("document changed during semantic reduction");
        }
        let _ = self.sink.reduction.compare_exchange(
            REDUCTION_ACTIVE,
            REDUCTION_IDLE,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }
}

/// A content-free invalidation reason. Until native command admission migrates,
/// unsafe focus/permission transitions conservatively stop the live reader.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiveInvalidation {
    ProtectedFocus,
    UnknownFocus,
    PermissionLost,
    ProviderRetired,
    Shutdown,
    EmergencyStop,
    CriticalWorkerFailure,
    DocumentRetired,
}

/// Lifecycle control has only opaque identities and a classification. It is
/// deliberately not an AccessibilityEvent and cannot contain a content payload.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LiveLifecycleNotice {
    pub source: SourceRef,
    pub source_seq: SourceSequence,
    pub scope: Scope,
    pub reason: LiveInvalidation,
}

fn minimum_scope(event: &AccessibilityEvent) -> ScopeMatch {
    match event {
        AccessibilityEvent::DocumentLoaded { .. }
        | AccessibilityEvent::PagePartsLoaded(_)
        | AccessibilityEvent::PageChanged
        | AccessibilityEvent::PageElements(_)
        | AccessibilityEvent::ElementInformation(_)
        | AccessibilityEvent::TrackedPlace { .. } => ScopeMatch::Document,
        AccessibilityEvent::WindowShown(_)
        | AccessibilityEvent::WindowRenamed(_)
        | AccessibilityEvent::MouseMoved { .. }
        | AccessibilityEvent::MousePoint(_)
        | AccessibilityEvent::Toast { .. }
        | AccessibilityEvent::AppNotification { .. }
        | AccessibilityEvent::LiveRegion(_) => ScopeMatch::Window,
        AccessibilityEvent::TextContext(_)
        | AccessibilityEvent::FieldText(_)
        | AccessibilityEvent::TextReadResult { .. } => ScopeMatch::TextRevision,
        AccessibilityEvent::Change { .. } => ScopeMatch::ObjectRevision,
        _ => ScopeMatch::Focus,
    }
}

fn validates_observation(
    metadata: LiveMetadata,
    event: &AccessibilityEvent,
    current: &ScopeState,
) -> bool {
    let focus_relative = matches!(
        event,
        AccessibilityEvent::TextContext(_)
            | AccessibilityEvent::FieldText(_)
            | AccessibilityEvent::TextReadResult { .. }
            | AccessibilityEvent::Change { .. }
    );
    validates_scope(metadata, minimum_scope(event), focus_relative, current)
}

fn validates_scope(
    metadata: LiveMetadata,
    minimum: ScopeMatch,
    focus_relative: bool,
    current: &ScopeState,
) -> bool {
    // The producer's declared policy is conjunctive with runtime policy.
    let required = LiveMetadata {
        matching: minimum,
        ..metadata
    };
    metadata.validate(current).is_ok()
        && required.validate(current).is_ok()
        && (!focus_relative || metadata.scope.matches(current.scope, ScopeMatch::Focus))
        && metadata
            .scope
            .root
            .is_none_or(|root| current.scope.root == Some(root))
        && metadata
            .scope
            .document
            .is_none_or(|doc| current.scope.document == Some(doc))
        && metadata
            .scope
            .focus
            .is_none_or(|focus| current.scope.focus == Some(focus))
}

/// Shared, monotonically advancing source-side document identity. This is
/// separate from replay event types and from the engine's build generation.
#[derive(Debug, Default)]
struct DocumentEpochState {
    value: AtomicU64,
    output_cancel: atomic_waker::AtomicWaker,
    revoked: tokio::sync::Notify,
}

#[derive(Clone, Debug, Default)]
pub struct DocumentEpoch(Arc<DocumentEpochState>);

impl DocumentEpoch {
    pub fn current(&self) -> u64 {
        self.0.value.load(Ordering::Acquire)
    }

    pub(crate) fn register_output_cancel_waker(&self, waker: &std::task::Waker) {
        self.0.output_cancel.register(waker);
    }

    /// A current committed document retirement, not cancellation of an
    /// unpublished transfer. The caller must first prove transfer ownership.
    /// An old expected epoch cannot retire a newer committed revision.
    pub fn retire_if_current(&self, expected: u64) -> Result<u64, ErrorCode> {
        let next = expected.checked_add(1).ok_or(ErrorCode::Fault)?;
        self.0
            .value
            .compare_exchange(expected, next, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| ErrorCode::Stale)?;
        self.0.revoked.notify_waiters();
        self.0.output_cancel.wake();
        if next == u64::MAX {
            Err(ErrorCode::Fault)
        } else {
            Ok(next)
        }
    }

    /// MAX is a retired sentinel, never a valid epoch. Legacy callers retain
    /// their signature; typed callers can explicitly detect exhaustion.
    pub fn try_advance(&self) -> Option<u64> {
        let old = self
            .0
            .value
            .try_update(Ordering::AcqRel, Ordering::Acquire, |value| {
                value.checked_add(1)
            })
            .ok()?;
        let next = old + 1;
        self.0.revoked.notify_waiters();
        self.0.output_cancel.wake();
        (next != u64::MAX).then_some(next)
    }

    pub fn advance(&self) -> u64 {
        self.try_advance().unwrap_or(u64::MAX)
    }

    pub fn accepts(&self, scope: Option<u64>) -> bool {
        let current = self.current();
        current != u64::MAX && scope.is_none_or(|epoch| epoch == current)
    }
}

#[derive(Clone)]
enum EventSender {
    Unbounded(UnboundedSender<AccessibilityEvent>),
    Bounded {
        sender: tokio::sync::mpsc::Sender<QueuedEvent>,
        failed: Arc<AtomicBool>,
        mouse_shed: Arc<AtomicU64>,
        on_overflow: Arc<dyn Fn() + Send + Sync>,
        budget: Arc<QueueBudget>,
    },
}

/// Versioned live payload. No Debug/Serialize implementation deliberately:
/// diagnostics get structural metadata only. Raw protected/unknown payloads
/// cannot enter the legacy reducer through this adapter.
pub struct LiveEnvelope {
    capture_generation: u64,
    metadata: LiveMetadata,
    event: AccessibilityEvent,
    paired_region: Option<Box<PairedRegion>>,
}

/// A native-owner attested atomic presentation. It keeps both semantic
/// effects, with the application's notification owning presentation/rules.
pub(crate) struct PairedRegion {
    first: LiveMetadata,
    pub(crate) region: LiveRegionEvent,
}

impl PairedRegion {
    fn validates(&self, state: &LiveState) -> bool {
        state
            .context(self.first.source.provider)
            .is_some_and(|context| {
                context.sensitivity == self.first.sensitivity
                    && validates_scope(self.first, ScopeMatch::Window, false, &context.resolved)
            })
    }

    fn bytes(&self) -> Option<usize> {
        self.region
            .retained_bytes()?
            .checked_add(std::mem::size_of::<LiveMetadata>() + 64)
    }
}

impl LiveEnvelope {
    /// Bind observations to the lifecycle ticket obtained before native
    /// acquisition. Never stamp delayed results with a new ticket at send.
    pub fn new(
        capture_generation: u64,
        metadata: LiveMetadata,
        event: AccessibilityEvent,
    ) -> Result<Self, ErrorCode> {
        if matches!(
            metadata.sensitivity,
            Sensitivity::Protected | Sensitivity::Unknown
        ) || matches!(&event, AccessibilityEvent::Focus(f) | AccessibilityEvent::Selected(f)
                | AccessibilityEvent::WindowShown(f) | AccessibilityEvent::Change { control: f, .. }
                | AccessibilityEvent::ProgressChanged { bar: f, .. } if f.password)
            || matches!(&event, AccessibilityEvent::MousePoint(p) if p.control.as_ref().is_some_and(|f| f.password))
        {
            return Err(ErrorCode::Protected);
        }
        if capture_generation == 0 || capture_generation == u64::MAX {
            return Err(ErrorCode::Stale);
        }
        Ok(Self {
            capture_generation,
            metadata,
            event,
            paired_region: None,
        })
    }

    /// Called ONLY after the native owner has independently established
    /// that these two observations are reports of one actual transition.
    /// Equal strings and a causal ID alone are not authority. Both original
    /// observations are returned on a failed consistency check.
    pub(crate) fn owner_attested_pair(
        first: Self,
        second: Self,
    ) -> Result<Self, Box<(Self, Self)>> {
        let (first, second) = if first.metadata.source_seq.get() < second.metadata.source_seq.get()
        {
            (first, second)
        } else {
            (second, first)
        };
        let a = first.metadata;
        let b = second.metadata;
        let same_anchor = a
            == (LiveMetadata {
                source_seq: a.source_seq,
                observed_at: a.observed_at,
                enqueued_at: a.enqueued_at,
                ..b
            });
        if !same_anchor
            || a.source_seq.checked_next() != Some(b.source_seq)
            || a.observed_at.clock != b.observed_at.clock
            || a.enqueued_at.clock != b.enqueued_at.clock
        {
            return Err(Box::new((first, second)));
        }
        Self::build_attested_pair(first, second)
    }

    // For independent sources, the foreground-group resolver must have
    // positively correlated both reports. Numeric provider-local causal
    // IDs and timestamps are intentionally NOT compared across sources.
    fn build_attested_pair(first: Self, second: Self) -> Result<Self, Box<(Self, Self)>> {
        let a = first.metadata;
        let b = second.metadata;
        let capture_generation = first.capture_generation;
        let eligible = |live: &LiveRegionEvent, text: &str, politeness: Politeness| {
            live.atomic
                && live.region_id.as_ref().is_some_and(|id| !id.is_empty())
                && live.container_name.is_none()
                && live.politeness == politeness
                && politeness != Politeness::Off
                && !text.trim().is_empty()
                && live.text == text
        };
        if first.paired_region.is_some()
            || second.paired_region.is_some()
            || capture_generation != second.capture_generation
            || a.scope.session != b.scope.session
            || [a, b].iter().any(|metadata| {
                metadata.causal.is_none()
                    || metadata.target.is_none()
                    || metadata.revision.is_none()
                    || metadata.sensitivity != Sensitivity::Ordinary
                    || !metadata.enqueued_at.at_or_after(metadata.observed_at)
            })
            || !match (&first.event, &second.event) {
                (
                    AccessibilityEvent::LiveRegion(live),
                    AccessibilityEvent::AppNotification {
                        text, politeness, ..
                    },
                )
                | (
                    AccessibilityEvent::AppNotification {
                        text, politeness, ..
                    },
                    AccessibilityEvent::LiveRegion(live),
                ) => eligible(live, text, *politeness),
                _ => false,
            }
        {
            return Err(Box::new((first, second)));
        }
        // Canonical metadata must belong to the actual notification when
        // sources differ. Same-source bundles retain the later sequence as
        // their canonical high-water mark.
        let (first, second) = if a.source != b.source
            && matches!(&first.event, AccessibilityEvent::AppNotification { .. })
        {
            (second, first)
        } else {
            (first, second)
        };
        let a = first.metadata;
        let b = second.metadata;
        let (mut region, event) = match (first.event, second.event) {
            (
                AccessibilityEvent::LiveRegion(region),
                event @ AccessibilityEvent::AppNotification { .. },
            )
            | (
                event @ AccessibilityEvent::AppNotification { .. },
                AccessibilityEvent::LiveRegion(region),
            ) => (region, event),
            // Eligibility above checks these exact variants before moving.
            (event_a, event_b) => {
                return Err(Box::new((
                    Self {
                        capture_generation,
                        metadata: a,
                        event: event_a,
                        paired_region: None,
                    },
                    Self {
                        capture_generation,
                        metadata: b,
                        event: event_b,
                        paired_region: None,
                    },
                )))
            }
        };
        // Off is the existing state-only region path, not a replay change.
        region.politeness = Politeness::Off;
        Ok(Self {
            capture_generation,
            metadata: b,
            event,
            paired_region: Some(Box::new(PairedRegion { first: a, region })),
        })
    }

    pub fn metadata(&self) -> &LiveMetadata {
        &self.metadata
    }
}

// Only consecutive, same-source, uncorrelated mouse positions are replaceable.
// A queued slot has one charged fixed-size cell, not a second unbounded queue.
#[derive(Clone, Copy)]
struct MouseUpdate {
    slot: Sequence,
    sequence: Sequence,
    metadata: LiveMetadata,
    generation: u64,
    epoch: Option<u64>,
    x: i32,
    y: i32,
    queued_at: std::time::Instant,
}
impl MouseUpdate {
    fn can_replace(self, next: Self) -> bool {
        self.sequence.get().checked_add(1) == Some(next.sequence.get())
            && self.generation == next.generation
            && self.epoch == next.epoch
            && self.metadata.source == next.metadata.source
            && self.metadata.scope == next.metadata.scope
            && self.metadata.target == next.metadata.target
            && self.metadata.revision == next.metadata.revision
            && self.metadata.text_revision == next.metadata.text_revision
            && self.metadata.matching == next.metadata.matching
            && self.metadata.sensitivity == next.metadata.sensitivity
            && self.metadata.observed_at.clock == next.metadata.observed_at.clock
            && self.metadata.causal.is_none()
            && next.metadata.causal.is_none()
            && self.metadata.source_seq.get() < next.metadata.source_seq.get()
    }
}
type MouseCell = Arc<Mutex<Option<MouseUpdate>>>;
type MouseTail = Arc<Mutex<Weak<Mutex<Option<MouseUpdate>>>>>;

/// Timestamped envelope is private to live runtime; replay/event contracts are unchanged.
pub(crate) struct QueuedEvent {
    pub(crate) event: AccessibilityEvent,
    pub(crate) scope: Option<u64>,
    queued_at: std::time::Instant,
    pub(crate) live_metadata: Option<LiveMetadata>,
    pub(crate) live_generation: Option<u64>,
    pub(crate) paired_region: Option<Box<PairedRegion>>,
    // Populated only by the actual receiver after scoped reduction.
    receipt_lane: Option<Weak<RwLock<LiveState>>>,
    _reservation: Reservation,
    mouse: Option<MouseCell>,
}

/// Opaque, single-use C1 reduction receipt. It contains only structural
/// identities from the actual receiver-validated item. Native adapters
/// cannot construct it from a guessed event or a matching string.
pub struct AdmittedObservation {
    lane: Weak<RwLock<LiveState>>,
    generation: u64,
    document_epoch: u64,
    metadata: LiveMetadata,
    paired: Option<LiveMetadata>,
}

impl AdmittedObservation {
    pub(crate) fn belongs_to(&self, sink: &EventSink) -> bool {
        self.lane.ptr_eq(&Arc::downgrade(&sink.live))
    }

    pub(crate) fn parts(self) -> (u64, u64, LiveMetadata, Option<LiveMetadata>) {
        (
            self.generation,
            self.document_epoch,
            self.metadata,
            self.paired,
        )
    }
}

impl QueuedEvent {
    /// W2 reducer integration seam, pending D0 review. Only call on a
    /// receiver-returned item, before discarding its original metadata.
    /// Legacy replay and presentation do not take this receipt.
    #[allow(dead_code)]
    pub(crate) fn take_output_receipt(&mut self) -> Option<AdmittedObservation> {
        Some(AdmittedObservation {
            lane: self.receipt_lane.take()?,
            generation: self.live_generation?,
            document_epoch: self.scope?,
            metadata: self.live_metadata.take()?,
            paired: self.paired_region.as_ref().map(|pair| pair.first),
        })
    }
}

type ReductionFault = Arc<dyn Fn(&'static str) + Send + Sync>;

fn fault_bounded(
    failed: &AtomicBool,
    document: &DocumentEpoch,
    requests: &crate::native_requests::RequestRegistry,
    on_overflow: &(dyn Fn() + Send + Sync),
    boundary: &'static str,
) {
    if !failed.swap(true, Ordering::AcqRel) {
        document.advance();
        on_overflow();
        requests.reconcile(|| Ok(None));
        tracing::error!(boundary, "required native processing boundary failed");
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReductionAdmission {
    Current,
    Stale,
    Fault,
}

fn reduce_source_watermarks(
    state: &LiveState,
    item: &QueuedEvent,
    metadata: LiveMetadata,
) -> ReductionAdmission {
    let Some(order) = state.source(metadata.source) else {
        return if item.paired_region.is_some() {
            ReductionAdmission::Fault
        } else {
            ReductionAdmission::Stale
        };
    };
    let canonical_current = order.can_reduce(metadata.source_seq);
    let first = item.paired_region.as_ref().and_then(|pair| {
        state
            .source(pair.first.source)
            .map(|order| (order, pair.first.source_seq))
    });
    if item.paired_region.is_some() && first.is_none() {
        return ReductionAdmission::Fault;
    }
    if let Some((first_order, first_seq)) = first.as_ref() {
        let first_current = first_order.can_reduce(*first_seq);
        if first_current != canonical_current {
            return ReductionAdmission::Fault;
        }
    }
    if !canonical_current {
        return ReductionAdmission::Stale;
    }
    // No other consumer can advance reduced while &mut receiver is held.
    // Publication only increases offered, lifecycle is held stable by caller.
    if first.is_some_and(|(order, seq)| !order.reduce(seq)) || !order.reduce(metadata.source_seq) {
        return ReductionAdmission::Fault;
    }
    ReductionAdmission::Current
}

pub(crate) struct EventReceiver {
    receiver: tokio::sync::mpsc::Receiver<QueuedEvent>,
    document: DocumentEpoch,
    live: Arc<RwLock<LiveState>>,
    failed: Arc<AtomicBool>,
    fault: ReductionFault,
    reduction: Arc<AtomicU8>,
}

impl EventReceiver {
    pub(crate) async fn recv_scoped(&mut self) -> Option<QueuedEvent> {
        while let Some(mut item) = self.receiver.recv().await {
            if let Some(cell) = item.mouse.take() {
                let Ok(mut cell) = cell.lock() else {
                    continue;
                };
                if let Some(update) = cell.take() {
                    item.event = AccessibilityEvent::MouseMoved {
                        x: update.x,
                        y: update.y,
                    };
                    item.live_metadata = Some(update.metadata);
                    item.queued_at = update.queued_at;
                }
            }
            if !self.document.accepts(item.scope) {
                continue;
            }
            if let Some(generation) = item.live_generation {
                let verdict = if self.failed.load(Ordering::Acquire)
                    || self.reduction.load(Ordering::Acquire) == REDUCTION_RETIRED
                {
                    ReductionAdmission::Stale
                } else if let Ok(state) = self.live.read() {
                    if state.generation != generation || !state.fresh(std::time::Instant::now()) {
                        ReductionAdmission::Stale
                    } else if let Some(metadata) = item.live_metadata {
                        let current =
                            state
                                .context(metadata.source.provider)
                                .is_some_and(|context| {
                                    context.sensitivity == metadata.sensitivity
                                        && validates_observation(
                                            metadata,
                                            &item.event,
                                            &context.resolved,
                                        )
                                });
                        let first_current = item
                            .paired_region
                            .as_ref()
                            .map(|pair| pair.validates(&state));
                        if first_current.is_some_and(|valid| valid != current) {
                            ReductionAdmission::Fault
                        } else if !current {
                            ReductionAdmission::Stale
                        } else {
                            reduce_source_watermarks(&state, &item, metadata)
                        }
                    } else {
                        ReductionAdmission::Fault
                    }
                } else {
                    ReductionAdmission::Fault
                };
                match verdict {
                    ReductionAdmission::Current => {}
                    ReductionAdmission::Stale => {
                        tracing::debug!("superseded scoped event discarded at ingress");
                        continue;
                    }
                    ReductionAdmission::Fault => {
                        self.reduction.store(REDUCTION_RETIRED, Ordering::Release);
                        (self.fault)("critical paired reduction inconsistent");
                        return None;
                    }
                }
            }
            tracing::debug!(
                event = crate::logging::event_kind(&item.event),
                queue_wait_us = item.queued_at.elapsed().as_micros(),
                depth = self.receiver.len(),
                live = item.live_metadata.is_some(),
                "runtime event dequeued"
            );
            if item.live_metadata.is_some() {
                item.receipt_lane = Some(Arc::downgrade(&self.live));
            }
            return Some(item);
        }
        None
    }

    #[cfg(test)]
    async fn recv(&mut self) -> Option<AccessibilityEvent> {
        self.recv_scoped().await.map(|item| item.event)
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.receiver.len()
    }

    #[cfg(test)]
    fn try_recv(&mut self) -> Result<AccessibilityEvent, tokio::sync::mpsc::error::TryRecvError> {
        self.receiver.try_recv().map(|item| item.event)
    }
}

impl std::fmt::Debug for EventSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventSink")
            .field("closed", &self.is_closed())
            .finish()
    }
}

impl EventSink {
    /// Compatibility constructor for standalone consumers, not the live host.
    pub fn new(sender: UnboundedSender<AccessibilityEvent>) -> Self {
        let live = LiveState::default();
        let command_generation = live.command_generation.clone();
        Self {
            sender: EventSender::Unbounded(sender),
            document: DocumentEpoch::default(),
            workers: crate::watchdog::Registry::default(),
            admission_sequence: Arc::new(AtomicU64::new(0)),
            console_echoes: Arc::new(AtomicU64::new(0)),
            live: Arc::new(RwLock::new(live)),
            command_generation,
            command_admission: Default::default(),
            requests: Default::default(),
            mouse_tail: Default::default(),
            reduction: Arc::new(AtomicU8::new(REDUCTION_IDLE)),
        }
    }

    /// Nonblocking, bounded ingress. A full queue is a runtime fault, not permission
    /// to silently lose a focus, UI response or document event. The host's fault
    /// callback must disable interception and request shutdown without taking the engine.
    pub(crate) fn bounded(
        capacity: usize,
        on_overflow: impl Fn() + Send + Sync + 'static,
    ) -> (Self, EventReceiver) {
        let (sender, receiver) = tokio::sync::mpsc::channel(capacity);
        let document = DocumentEpoch::default();
        let live = LiveState::default();
        let command_generation = live.command_generation.clone();
        let live = Arc::new(RwLock::new(live));
        let failed = Arc::new(AtomicBool::new(false));
        let reduction = Arc::new(AtomicU8::new(REDUCTION_IDLE));
        let requests: crate::native_requests::RequestRegistry = Default::default();
        let on_overflow: Arc<dyn Fn() + Send + Sync> = Arc::new(on_overflow);
        let fault: ReductionFault = {
            let (failed, document, requests, on_overflow) = (
                failed.clone(),
                document.clone(),
                requests.clone(),
                on_overflow.clone(),
            );
            Arc::new(move |boundary| {
                fault_bounded(
                    &failed,
                    &document,
                    &requests,
                    on_overflow.as_ref(),
                    boundary,
                )
            })
        };
        (
            Self {
                sender: EventSender::Bounded {
                    sender,
                    failed: failed.clone(),
                    mouse_shed: Arc::new(AtomicU64::new(0)),
                    on_overflow,
                    budget: Arc::new(QueueBudget::default()),
                },
                document: document.clone(),
                workers: crate::watchdog::Registry::default(),
                admission_sequence: Arc::new(AtomicU64::new(0)),
                console_echoes: Arc::new(AtomicU64::new(0)),
                live: live.clone(),
                command_generation,
                command_admission: Default::default(),
                requests,
                mouse_tail: Default::default(),
                reduction: reduction.clone(),
            },
            EventReceiver {
                receiver,
                document,
                live,
                failed,
                fault,
                reduction,
            },
        )
    }

    /// Passes an event on without blocking its producer. True also means a
    /// low-priority mouse movement was deliberately shed to protect critical
    /// capacity. False if the receiver has gone or the stream has faulted.
    pub fn send(&self, event: AccessibilityEvent) -> bool {
        self.send_scoped(event, None)
    }

    pub fn document_epoch(&self) -> DocumentEpoch {
        self.document.clone()
    }

    /// Native page captures carry the epoch observed before their provider read.
    /// Unscoped events, including essential focus transitions, retain FIFO order.
    pub fn send_scoped(&self, event: AccessibilityEvent, scope: Option<u64>) -> bool {
        self.send_typed(event, scope).legacy_bool()
    }

    /// Typed compatibility admission on the same existing queue. No coalescing
    /// or causal arbitration is claimed until C1.
    pub fn send_typed(&self, event: AccessibilityEvent, scope: Option<u64>) -> Admission {
        let bytes = if matches!(&self.sender, EventSender::Bounded { .. }) {
            event_bytes(&event, std::mem::size_of::<QueuedEvent>())
        } else {
            None
        };
        self.admit(event, scope, None, None, bytes, None)
    }

    pub fn native_broker(&self) -> crate::native_requests::NativeBroker {
        crate::native_requests::NativeBroker::new(self.clone(), self.requests.clone())
    }

    /// Busy is not a retired generation: a concurrent healthy lease renewal
    /// must not cancel unrelated requests. The supervisor retries next tick.
    pub(crate) fn current_live_generation(&self) -> Result<Option<u64>, ErrorCode> {
        if self.is_closed() {
            return Ok(None);
        }
        let state = self.live.try_read().map_err(|_| ErrorCode::Busy)?;
        Ok(state
            .fresh(std::time::Instant::now())
            .then_some(state.generation))
    }

    /// Called only by the host after taking the engine mutex. The short read
    /// guard linearizes entry with lifecycle writers. It is never retained
    /// across legacy reducer work, native calls, speech or UI operations.
    pub(crate) fn begin_reduction(
        &self,
        generation: u64,
        epoch: Option<u64>,
    ) -> Result<ReductionGuard<'_>, ErrorCode> {
        let state = self.live.read().map_err(|_| ErrorCode::Fault)?;
        self.begin_reduction_with_state(generation, epoch, state)
    }

    /// Same original reduction fence, without waiting behind a live
    /// writer. A Busy result does not claim or consume any receipt.
    pub(crate) fn try_begin_reduction(
        &self,
        generation: u64,
        epoch: Option<u64>,
    ) -> Result<ReductionGuard<'_>, ErrorCode> {
        let state = self.live.try_read().map_err(|error| match error {
            std::sync::TryLockError::WouldBlock => ErrorCode::Busy,
            std::sync::TryLockError::Poisoned(_) => ErrorCode::Fault,
        })?;
        self.begin_reduction_with_state(generation, epoch, state)
    }

    fn begin_reduction_with_state(
        &self,
        generation: u64,
        epoch: Option<u64>,
        state: std::sync::RwLockReadGuard<'_, LiveState>,
    ) -> Result<ReductionGuard<'_>, ErrorCode> {
        if self.is_closed()
            || state.generation != generation
            || !state.fresh(std::time::Instant::now())
            || !self.document.accepts(epoch)
        {
            return Err(ErrorCode::Stale);
        }
        self.reduction
            .compare_exchange(
                REDUCTION_IDLE,
                REDUCTION_ACTIVE,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .map_err(|_| ErrorCode::Fault)?;
        let valid = !self.is_closed()
            && state.fresh(std::time::Instant::now())
            && self.document.accepts(epoch);
        drop(state);
        let guard = ReductionGuard { sink: self, epoch };
        if !valid {
            return Err(ErrorCode::Stale);
        }
        Ok(guard)
    }

    // Under lifecycle write lock, only a changed authority conflicts with
    // in-flight mutation. Same-generation heartbeat renewal is harmless.
    fn retire_conflicting_reduction(&self) -> bool {
        self.reduction
            .compare_exchange(
                REDUCTION_ACTIVE,
                REDUCTION_RETIRED,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }

    pub(crate) fn register_command_admission(
        &self,
        admission: crate::command_admission::WeakCommandAdmission,
    ) -> bool {
        self.command_admission.set(admission).is_ok()
    }

    /// The one command admission lane for this session, if installed.
    /// Native owners must not create competing lanes.
    pub fn command_admission(&self) -> Option<crate::command_admission::CommandAdmission> {
        self.command_admission.get()?.upgrade()
    }

    /// Validate a supplied lease off the callback. Public LiveLease values
    /// are not unforgeable permits; the original deadline must not exceed
    /// the authoritative C1 deadline.
    pub(crate) fn validate_command_snapshot(&self, original: LiveLease) -> bool {
        let Ok(state) = self.live.try_read() else {
            return false;
        };
        let Some(provider) = original.context.resolved.scope.provider else {
            return false;
        };
        let Some(current) = state.lease(provider, std::time::Instant::now()) else {
            return false;
        };
        !self.is_closed()
            && current.generation == original.generation
            && current.context == original.context
            && original.expires_at <= current.expires_at
    }

    /// Dedicated W1 logical command-commit authority. The caller holds the
    /// unpublished reservation, exclusive pair slot and validated snapshot.
    /// No lifecycle lock is acquired by this callback path.
    ///
    /// The activation read is the linearization point of a successful commit.
    /// Later monotonic C1 revocation, closure and document checks prove that
    /// the original ticket was still valid at that read. C1 advances its
    /// watermark BEFORE changing authority; activation and document tickets
    /// never repeat. The original validated expiry can only be shortened
    /// by a generation change, not an unchanged heartbeat.
    /// After success there is no fallible operation before publishing both
    /// pair and command; no later health check may turn Consume into Pass.
    pub(crate) fn command_commit_authority(
        &self,
        original: LiveLease,
        document_epoch: u64,
        activation: &AtomicU64,
        expected_activation: u64,
        expires_at: std::time::Instant,
    ) -> bool {
        if activation.load(Ordering::Acquire) != expected_activation {
            return false;
        }
        let now = std::time::Instant::now();
        self.command_generation.load(Ordering::Acquire) == original.generation
            && !self.is_closed()
            && self.document.accepts(Some(document_epoch))
            && now < original.expires_at
            && now < expires_at
    }

    /// W2 observation publication watermark. Only a lease validated at
    /// original acquisition may be used; the W2 epoch was sampled first.
    pub(crate) fn output_observation_authority(
        &self,
        original: LiveLease,
        document_epoch: u64,
    ) -> bool {
        self.command_generation.load(Ordering::Acquire) == original.generation
            && !self.is_closed()
            && self.document.accepts(Some(document_epoch))
            && std::time::Instant::now() < original.expires_at
            && original.context.sensitivity == Sensitivity::Ordinary
    }

    /// Logical dispatch fence, not an OS effect guarantee. Only bounded C0
    /// validation/permit creation runs under the lifecycle read lock. Stop
    /// can fault independently of this lock; the final health read is the
    /// decision point. Native invocation happens after the guard is released.
    pub(crate) fn fence_dispatch<T>(
        &self,
        generation: u64,
        context: LiveContext,
        begin: impl FnOnce() -> Result<T, ErrorCode>,
    ) -> Result<T, ErrorCode> {
        let state = self.live.try_read().map_err(|_| ErrorCode::Busy)?;
        if self.is_closed()
            || state.generation != generation
            || !state.fresh(std::time::Instant::now())
            || state.context(context.resolved.scope.provider) != Some(context)
        {
            return Err(ErrorCode::Stale);
        }
        let permit = begin()?;
        if self.is_closed() || !state.fresh(std::time::Instant::now()) {
            return Err(ErrorCode::Stale);
        }
        Ok(permit)
    }

    /// Linearize an independently resolved query result and its structural
    /// terminal record against lifecycle publication. The caller holds its
    /// ledger lock; no native work or payload scanning belongs in commit.
    pub(crate) fn fence_query_result<T>(
        &self,
        generation: u64,
        after: LiveContext,
        commit: impl FnOnce(&ScopeState) -> T,
    ) -> Result<T, ErrorCode> {
        let state = self.live.try_read().map_err(|_| ErrorCode::Busy)?;
        if state.generation != generation
            || state.context(after.resolved.scope.provider) != Some(after)
            || !state.fresh(std::time::Instant::now())
            || self.is_closed()
        {
            return Err(ErrorCode::Stale);
        }
        Ok(commit(&after.resolved))
    }

    /// Explicit, private settings-only handoff. Called by the registered
    /// original native owner with its empty request lane locked. The
    /// already committed input cut is mandatory; only the sole exact
    /// document provider may retire. No ordinary provider-loss exception.
    #[cfg(any(test, feature = "native-refetch-qualification"))]
    pub(crate) fn retire_preview_document(
        &self,
        provider: ProviderInstanceId,
        generation: u64,
        epoch: u64,
        context: LiveContext,
    ) -> Result<(), ErrorCode> {
        if self.is_closed()
            || !self
                .command_admission()
                .is_some_and(|a| a.preview_input_retired())
        {
            return Err(ErrorCode::Stale);
        }
        let mut state = self.live.try_write().map_err(|error| match error {
            std::sync::TryLockError::WouldBlock => ErrorCode::Busy,
            std::sync::TryLockError::Poisoned(_) => ErrorCode::Fault,
        })?;
        if self.is_closed() || !self.document.accepts(Some(epoch)) {
            return Err(ErrorCode::Stale);
        }
        if self.reduction.load(Ordering::Acquire) != REDUCTION_IDLE {
            return Err(ErrorCode::Busy);
        }
        state.retire_preview_document(generation, context, provider, std::time::Instant::now())?;
        if self.document.try_advance().is_none() {
            // Do not call fault while the caller holds the request ledger;
            // the caller faults after releasing that lock.
            return Err(ErrorCode::Fault);
        }
        // Keep the non-live UI/selected-profile host alive. Old live
        // generation and source authority are gone permanently. No lease
        // or new provider can be published into the retired document lane.
        Ok(())
    }

    /// Owner destruction retires its identity independently of the normal
    /// event queue. A surviving foreground provider keeps its original lease.
    pub(crate) fn retire_native_owner(&self, provider: ProviderInstanceId) {
        if self.is_closed() {
            return;
        }
        let Ok(mut state) = self.live.try_write() else {
            self.fault("native owner retirement contention");
            return;
        };
        let result = state.retire(provider);
        if let Ok(empty) = result {
            if self.retire_conflicting_reduction() {
                drop(state);
                self.fault("provider retired during semantic reduction");
                return;
            }
            if empty {
                self.reduction.store(REDUCTION_RETIRED, Ordering::Release);
            }
            if self.document.try_advance().is_none() {
                drop(state);
                self.fault("document epoch exhausted");
                return;
            }
            drop(state);
            if empty {
                self.invalidate_live(LiveInvalidation::ProviderRetired);
            } else {
                self.requests.reconcile(|| self.current_live_generation());
            }
        } else if result != Err(ErrorCode::Stale) {
            drop(state);
            self.fault("native owner retirement failed");
        }
    }

    /// Complete an owner action under the lifecycle write fence. Only
    /// portable effect validation and ledger publication may run here.
    pub(crate) fn fence_action_result<T>(
        &self,
        generation: u64,
        before: LiveContext,
        after: LiveContext,
        commit: impl FnOnce(&ScopeState, u64) -> T,
    ) -> Result<T, ErrorCode> {
        let mut state = self.live.try_write().map_err(|_| ErrorCode::Busy)?;
        if self.is_closed() {
            return Err(ErrorCode::Stale);
        }
        let changed =
            state.publish_action_revision(generation, before, after, std::time::Instant::now())?;
        if changed && self.retire_conflicting_reduction() {
            drop(state);
            self.fault("native action changed authority during semantic reduction");
            return Err(ErrorCode::Fault);
        }
        if changed && self.document.try_advance().is_none() {
            drop(state);
            self.fault("document epoch exhausted");
            return Err(ErrorCode::Fault);
        }
        if self.is_closed() || !state.fresh(std::time::Instant::now()) {
            return Err(ErrorCode::Stale);
        }
        Ok(commit(&after.resolved, state.generation))
    }

    /// Read a lifecycle ticket before independently resolving foreground state.
    pub fn live_generation(&self) -> Option<u64> {
        if self.is_closed() {
            return None;
        }
        self.live.try_read().ok().map(|state| state.generation)
    }

    /// Atomically publish the explicitly resolved group of foreground providers.
    /// An unchanged group renews its short health lease. No native provider call
    /// occurs under the write lock. A critical transition that cannot be delivered
    /// faults the reader rather than letting old focus retain authority.
    pub fn publish_live_contexts(
        &self,
        expected: u64,
        contexts: &[LiveContext],
    ) -> Result<u64, ErrorCode> {
        self.publish_live_contexts_inner(expected, contexts, false)
    }

    /// Private native fixture heartbeat. Independently reobserve the
    /// original identity and foreground before every attempt. Busy does
    /// not modify the old lease, and this cannot install new authority.
    /// Retire on a non-Busy failure or expiration of the original lease.
    #[cfg(any(test, feature = "native-refetch-qualification"))]
    pub fn renew_original_live_contexts(
        &self,
        expected: u64,
        epoch: u64,
        contexts: &[LiveContext],
    ) -> Result<std::time::Instant, ErrorCode> {
        if self.is_closed() || matches!(&self.sender, EventSender::Unbounded(_)) {
            return Err(ErrorCode::ProviderLost);
        }
        let mut state = self.live.try_write().map_err(|error| match error {
            std::sync::TryLockError::WouldBlock => ErrorCode::Busy,
            std::sync::TryLockError::Poisoned(_) => ErrorCode::Fault,
        })?;
        if self.is_closed() || !self.document.accepts(Some(epoch)) {
            return Err(ErrorCode::Stale);
        }
        let deadline = state.renew_original(expected, contexts, std::time::Instant::now())?;
        if self.is_closed() || !self.document.accepts(Some(epoch)) {
            return Err(ErrorCode::Stale);
        }
        Ok(deadline)
    }

    /// W1's serialized, disarmed foreground-resync path. Under the C1
    /// lifecycle write fence, refuse to change authority while an old
    /// reducer transaction is active. No state is published on Busy.
    /// The caller must stop new capture, invalidate old W2 output and
    /// independently reacquire on retry. Legacy callers retain their
    /// existing fail-closed policy; this does not qualify legacy output.
    pub(crate) fn publish_quiescent_live_contexts(
        &self,
        expected: u64,
        contexts: &[LiveContext],
    ) -> Result<u64, ErrorCode> {
        self.publish_live_contexts_inner(expected, contexts, true)
    }

    fn publish_live_contexts_inner(
        &self,
        expected: u64,
        contexts: &[LiveContext],
        quiescent: bool,
    ) -> Result<u64, ErrorCode> {
        if self.is_closed() || matches!(&self.sender, EventSender::Unbounded(_)) {
            return Err(ErrorCode::ProviderLost);
        }
        let Ok(mut state) = self.live.try_write() else {
            if !quiescent {
                self.fault("live lifecycle contention");
            }
            return Err(ErrorCode::Busy);
        };
        if self.is_closed() {
            return Err(ErrorCode::ProviderLost);
        }
        // A new reducer cannot enter while the lifecycle write lock is held.
        if quiescent && self.reduction.load(Ordering::Acquire) != REDUCTION_IDLE {
            return Err(ErrorCode::Busy);
        }
        match state.publish(expected, contexts, std::time::Instant::now()) {
            Ok(changed) => {
                if changed && self.retire_conflicting_reduction() {
                    drop(state);
                    self.fault("foreground changed during semantic reduction");
                    return Err(ErrorCode::Fault);
                }
                if changed && self.document.try_advance().is_none() {
                    drop(state);
                    self.fault("document epoch exhausted");
                    return Err(ErrorCode::Fault);
                }
                let generation = state.generation;
                drop(state);
                if changed {
                    if let Some(admission) = self.command_admission() {
                        admission.revoke_output_for_lifecycle(
                            crate::command_admission::OutputAvailability::Unknown,
                        );
                    }
                    self.requests.reconcile(|| self.current_live_generation());
                }
                Ok(generation)
            }
            Err(error) => {
                // Unsafe or incomplete native authority must not leave old input armed.
                if matches!(
                    error,
                    ErrorCode::Protected
                        | ErrorCode::PermissionDenied
                        | ErrorCode::ProviderLost
                        | ErrorCode::InvalidBudget
                        | ErrorCode::Fault
                ) {
                    self.reduction.store(REDUCTION_RETIRED, Ordering::Release);
                    drop(state);
                    self.invalidate_live(match error {
                        ErrorCode::Protected => LiveInvalidation::ProtectedFocus,
                        ErrorCode::PermissionDenied => LiveInvalidation::PermissionLost,
                        ErrorCode::ProviderLost => LiveInvalidation::ProviderRetired,
                        _ => LiveInvalidation::CriticalWorkerFailure,
                    });
                }
                Err(error)
            }
        }
    }

    /// Producer IDs are registered out of band; an event cannot create a
    /// producer or reset its high-water mark. One producer can have its own clock.
    pub fn register_live_source(&self, expected: u64, source: SourceRef) -> Result<(), ErrorCode> {
        if self.is_closed() {
            return Err(ErrorCode::ProviderLost);
        }
        let mut state = self.live.try_write().map_err(|_| ErrorCode::Busy)?;
        let result = state.register_source(expected, source);
        drop(state);
        if result == Err(ErrorCode::Fault) {
            self.fault("live source registry exhausted");
        }
        result
    }

    /// The typed scalar query's source is registered independently of the
    /// request. This preflight never grants dispatch or result authority.
    pub(crate) fn registered_query_source(&self, source: SourceRef, after: LiveContext) -> bool {
        !self.is_closed()
            && self.live.try_read().is_ok_and(|state| {
                state.fresh(std::time::Instant::now())
                    && state.context(source.provider) == Some(after)
                    && state.source(source).is_some()
            })
    }

    pub fn live_lease(&self, provider: ProviderInstanceId) -> Option<LiveLease> {
        if self.is_closed() {
            return None;
        }
        let lease = self
            .live
            .try_read()
            .ok()?
            .lease(provider, std::time::Instant::now())?;
        (!self.is_closed()).then_some(lease)
    }

    /// Off-hook reading-session lease lookup. A healthy lifecycle writer
    /// in progress is not evidence of retirement. Preserve original
    /// inventory on Busy and retry the exact operation, never retag it.
    pub(crate) fn reading_live_lease(
        &self,
        provider: ProviderInstanceId,
    ) -> Result<Option<LiveLease>, ErrorCode> {
        if self.is_closed() {
            return Ok(None);
        }
        let state = self.live.try_read().map_err(|error| match error {
            std::sync::TryLockError::WouldBlock => ErrorCode::Busy,
            std::sync::TryLockError::Poisoned(_) => ErrorCode::Fault,
        })?;
        let lease = state.lease(provider, std::time::Instant::now());
        Ok(if self.is_closed() { None } else { lease })
    }

    #[cfg(test)]
    pub(crate) fn with_live_write_held<T>(
        &self,
        probe: impl FnOnce() -> T,
    ) -> Result<T, ErrorCode> {
        let _held = self.live.try_write().map_err(|_| ErrorCode::Busy)?;
        Ok(probe())
    }

    /// Count native-owner-confirmed reader console feedback observations.
    /// No content, hashes or native handles are retained.
    pub fn suppressed_reader_console_echoes(&self) -> u64 {
        self.console_echoes.load(Ordering::Relaxed)
    }

    /// Only the native owner may attest that the observed output consists
    /// wholly of reader-owned diagnostic feedback. This path deliberately
    /// cannot accept text. Mixed or uncertain output is not eligible.
    pub(crate) fn note_reader_console_echo(
        &self,
        generation: u64,
        metadata: LiveMetadata,
    ) -> Result<(), ErrorCode> {
        let state = self.live.try_read().map_err(|_| ErrorCode::Busy)?;
        if self.is_closed()
            || state.generation != generation
            || !state.fresh(std::time::Instant::now())
        {
            return Err(ErrorCode::Stale);
        }
        let context = state
            .context(metadata.source.provider)
            .ok_or(ErrorCode::Stale)?;
        metadata.validate(&context.resolved)?;
        if !metadata
            .scope
            .matches(context.resolved.scope, ScopeMatch::Focus)
            || metadata.sensitivity != Sensitivity::Ordinary
            || context.sensitivity != Sensitivity::Ordinary
        {
            return Err(ErrorCode::Stale);
        }
        let order = state.source(metadata.source).ok_or(ErrorCode::Stale)?;
        let _publication = order.publication.try_lock().map_err(|_| ErrorCode::Busy)?;
        if self.is_closed() || !order.offer(metadata.source_seq) {
            return Err(ErrorCode::Stale);
        }
        let _ = self
            .console_echoes
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                Some(count.saturating_add(1))
            });
        Ok(())
    }

    pub fn live_source_gaps(&self) -> Option<u64> {
        self.live.try_read().ok().map(|state| state.source_gaps())
    }

    #[cfg(test)]
    fn publish_live_scope(&self, expected: u64, current: ScopeState) -> Result<u64, ErrorCode> {
        use okur_core::semantic_contract::{Fact, Permission};
        self.publish_live_contexts(
            expected,
            &[LiveContext {
                resolved: current,
                permission: Permission::Granted,
                sensitivity: Sensitivity::Ordinary,
                editable: Fact::Known(false),
                health: ProviderHealth::Healthy,
            }],
        )
    }

    /// Queue-independent, content-free lifecycle control. Source order is
    /// checked independently of observation queues. A new unsafe focus need
    /// not match the old focus generation to revoke it.
    pub fn notify_live_lifecycle(&self, notice: LiveLifecycleNotice) -> Result<(), ErrorCode> {
        if self.is_closed() {
            return Err(ErrorCode::ProviderLost);
        }
        let Ok(mut state) = self.live.try_write() else {
            self.invalidate_live(notice.reason);
            return Err(ErrorCode::Busy);
        };
        if !notice.scope.is_well_formed()
            || state.session != Some(notice.scope.session)
            || notice.source.session != notice.scope.session
            || notice.source.provider != notice.scope.provider
            || !state
                .source(notice.source)
                .is_some_and(|order| order.offer(notice.source_seq))
        {
            return Err(ErrorCode::Stale);
        }
        if notice.reason == LiveInvalidation::ProviderRetired {
            let provider = notice.scope.provider.ok_or(ErrorCode::Stale)?;
            let empty = match state.retire(provider) {
                Ok(empty) => empty,
                Err(error) => {
                    drop(state);
                    if error == ErrorCode::Fault {
                        self.fault("provider retirement generation exhausted");
                    }
                    return Err(error);
                }
            };
            if self.retire_conflicting_reduction() {
                drop(state);
                self.fault("provider retired during semantic reduction");
                return Err(ErrorCode::Fault);
            }
            if empty {
                self.reduction.store(REDUCTION_RETIRED, Ordering::Release);
            }
            if self.document.try_advance().is_none() {
                drop(state);
                self.fault("document epoch exhausted");
                return Err(ErrorCode::Fault);
            }
            drop(state);
            self.requests.reconcile(|| self.current_live_generation());
            if !empty {
                return Ok(());
            }
        } else {
            self.reduction.store(REDUCTION_RETIRED, Ordering::Release);
            drop(state);
        }
        self.invalidate_live(notice.reason);
        Ok(())
    }

    /// Terminal control path for the transitional native interface. Until
    /// W1-COMMAND can disarm/rearm safely, protected/unknown focus stops the
    /// reader instead of pretending it can still own ordinary printable keys.
    pub fn invalidate_live(&self, reason: LiveInvalidation) {
        self.fault(match reason {
            LiveInvalidation::ProtectedFocus => "protected focus",
            LiveInvalidation::UnknownFocus => "unknown focus",
            LiveInvalidation::PermissionLost => "permission lost",
            LiveInvalidation::ProviderRetired => "provider retired",
            LiveInvalidation::Shutdown => "live shutdown",
            LiveInvalidation::EmergencyStop => "emergency stop",
            LiveInvalidation::CriticalWorkerFailure => "critical worker failure",
            LiveInvalidation::DocumentRetired => "document retired",
        });
    }

    pub(crate) fn live_is_current(&self, generation: Option<u64>) -> bool {
        generation.is_none_or(|generation| {
            !self.is_closed()
                && self.live.try_read().is_ok_and(|state| {
                    state.generation == generation && state.fresh(std::time::Instant::now())
                })
        })
    }

    /// Trusted foreground resolver's opt-in positive cross-source proof.
    /// Call only when independent native evidence establishes ONE actual
    /// transition. The caller must already possess both observations;
    /// no matching-text heuristic, timer or global causal-ID namespace.
    /// Failure returns the original envelopes for independent delivery.
    pub fn pair_confirmed_foreground_reports(
        &self,
        expected_generation: u64,
        first: LiveEnvelope,
        second: LiveEnvelope,
    ) -> Result<LiveEnvelope, Box<(LiveEnvelope, LiveEnvelope)>> {
        let Ok(state) = self.live.try_read() else {
            return Err(Box::new((first, second)));
        };
        if self.is_closed()
            || state.generation != expected_generation
            || !state.fresh(std::time::Instant::now())
            || first.capture_generation != expected_generation
            || second.capture_generation != expected_generation
            || first.metadata.source == second.metadata.source
            || [&first, &second].iter().any(|envelope| {
                state
                    .source(envelope.metadata.source)
                    .is_none_or(|source| !source.can_offer(envelope.metadata.source_seq))
                    || state
                        .context(envelope.metadata.source.provider)
                        .is_none_or(|context| {
                            context.sensitivity != envelope.metadata.sensitivity
                                || !validates_observation(
                                    envelope.metadata,
                                    &envelope.event,
                                    &context.resolved,
                                )
                        })
            })
        {
            return Err(Box::new((first, second)));
        }
        // Content comparison must not extend the lifecycle read lock.
        // Admission revalidates both original captures and source sequences.
        drop(state);
        LiveEnvelope::build_attested_pair(first, second)
    }

    /// An observation cannot establish foreground or source authority. The C0
    /// owner snapshot remains an independent check against published state.
    pub fn send_live(
        &self,
        envelope: LiveEnvelope,
        current: &ScopeState,
        legacy_document_epoch: Option<u64>,
    ) -> Admission {
        if self.is_closed() || matches!(&self.sender, EventSender::Unbounded(_)) {
            return Admission::Closed;
        }
        if matches!(
            &envelope.event,
            AccessibilityEvent::DocumentLoaded { .. } | AccessibilityEvent::PagePartsLoaded(_)
        ) && legacy_document_epoch.is_none()
        {
            return Admission::Stale;
        }
        let bytes =
            event_bytes(&envelope.event, std::mem::size_of::<QueuedEvent>()).and_then(|bytes| {
                match envelope.paired_region.as_ref() {
                    Some(pair) => bytes.checked_add(pair.bytes()?),
                    None => Some(bytes),
                }
            });
        let Ok(state) = self.live.try_read() else {
            if matches!(&envelope.event, AccessibilityEvent::MouseMoved { .. }) {
                return Admission::Shed(ShedReason::ReplaceableObservation);
            }
            self.fault("live ingress lifecycle contention");
            return Admission::FullFault;
        };
        if state.generation != envelope.capture_generation
            || !state.fresh(std::time::Instant::now())
            || state
                .context(envelope.metadata.source.provider)
                .is_none_or(|context| {
                    context.resolved != *current
                        || context.sensitivity != envelope.metadata.sensitivity
                })
            || !validates_observation(envelope.metadata, &envelope.event, current)
            || envelope
                .paired_region
                .as_ref()
                .is_some_and(|pair| !pair.validates(&state))
            || !self.document.accepts(legacy_document_epoch)
        {
            return Admission::Stale;
        }
        let Some(order) = state.source(envelope.metadata.source) else {
            return Admission::Stale;
        };
        let Ok(_publication) = order.publication.try_lock() else {
            drop(state);
            if matches!(&envelope.event, AccessibilityEvent::MouseMoved { .. }) {
                return Admission::Shed(ShedReason::ReplaceableObservation);
            }
            self.fault("concurrent critical source publication");
            return Admission::FullFault;
        };
        let first_order = match envelope.paired_region.as_ref() {
            Some(pair) => match state.source(pair.first.source) {
                Some(first) => Some(first),
                None => return Admission::Stale,
            },
            None => None,
        };
        let _first_publication = if let Some(first) = first_order
            .as_ref()
            .filter(|first| !Arc::ptr_eq(first, &order))
        {
            match first.publication.try_lock() {
                Ok(guard) => Some(guard),
                Err(_) => {
                    drop(state);
                    self.fault("concurrent paired critical source publication");
                    return Admission::FullFault;
                }
            }
        } else {
            None
        };
        // Both source locks and the lifecycle guard are held. Validate
        // both watermarks before consuming either sequence. A partly
        // stale bundle cannot silently discard its still-fresh report.
        let canonical_fresh = order.can_offer(envelope.metadata.source_seq);
        let paired_fresh = envelope.paired_region.as_ref().map(|pair| {
            first_order
                .as_ref()
                .is_some_and(|first| first.can_offer(pair.first.source_seq))
        });
        if paired_fresh.is_some_and(|fresh| fresh != canonical_fresh) {
            drop(state);
            self.fault("partially superseded critical observation pair");
            return Admission::FullFault;
        }
        if !canonical_fresh {
            return Admission::Stale;
        }
        if envelope.paired_region.as_ref().is_some_and(|pair| {
            first_order
                .as_ref()
                .is_none_or(|first| !first.offer(pair.first.source_seq))
        }) || !order.offer(envelope.metadata.source_seq)
        {
            drop(state);
            self.fault("paired source sequence commit failed");
            return Admission::FullFault;
        }
        let generation = state.generation;
        let epoch = legacy_document_epoch.or(Some(self.document.current()));
        drop(state);
        // Per-source ordering is checked again at reduction. If a concurrent
        // producer publishes a later event first, the delayed event is stale.
        self.admit(
            envelope.event,
            epoch,
            Some(envelope.metadata),
            Some(generation),
            bytes,
            envelope.paired_region,
        )
    }

    fn admit(
        &self,
        event: AccessibilityEvent,
        scope: Option<u64>,
        live_metadata: Option<LiveMetadata>,
        live_generation: Option<u64>,
        bytes: Option<usize>,
        paired_region: Option<Box<PairedRegion>>,
    ) -> Admission {
        if self.is_closed() {
            return Admission::Closed;
        }
        if !self.document.accepts(scope) {
            if self.document.current() == u64::MAX {
                self.fault("document epoch exhausted");
                return Admission::Closed;
            }
            return Admission::Stale;
        }
        // Admission IDs identify offers, not total ordering of native sources.
        let sequence = self
            .admission_sequence
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                value.checked_add(1)
            })
            .ok()
            .and_then(|old| Sequence::from_counter(old + 1));
        let Some(sequence) = sequence else {
            self.fault("event admission sequence exhausted");
            return Admission::Closed;
        };
        match &self.sender {
            EventSender::Unbounded(sender) => {
                if sender.send(event).is_ok() {
                    Admission::Accepted(sequence)
                } else {
                    Admission::Closed
                }
            }
            EventSender::Bounded {
                sender,
                failed,
                mouse_shed,
                on_overflow,
                budget,
            } => {
                if failed.load(Ordering::Acquire) {
                    return Admission::Closed;
                }
                let mouse = matches!(event, AccessibilityEvent::MouseMoved { .. });
                let update = match (&event, live_metadata, live_generation) {
                    (AccessibilityEvent::MouseMoved { x, y }, Some(metadata), Some(generation))
                        if metadata.causal.is_none() =>
                    {
                        Some(MouseUpdate {
                            slot: sequence,
                            sequence,
                            metadata,
                            generation,
                            epoch: scope,
                            x: *x,
                            y: *y,
                            queued_at: std::time::Instant::now(),
                        })
                    }
                    _ => None,
                };
                // No blocking producer lock. The global offer sequence prevents
                // replacing across any intervening admitted or rejected offer.
                let mut tail = update.and_then(|_| self.mouse_tail.try_lock().ok());
                if let (Some(update), Some(tail)) = (update, tail.as_ref()) {
                    if let Some(cell) = tail.upgrade() {
                        if let Ok(mut cell) = cell.try_lock() {
                            if cell.is_some_and(|old| old.can_replace(update)) {
                                if let Some(old) = *cell {
                                    *cell = Some(MouseUpdate {
                                        slot: old.slot,
                                        ..update
                                    });
                                    return Admission::Coalesced(old.slot);
                                }
                            }
                        }
                    }
                }
                let bytes = if update.is_some() {
                    bytes.and_then(|bytes| {
                        bytes.checked_add(std::mem::size_of::<Mutex<Option<MouseUpdate>>>() + 64)
                    })
                } else {
                    bytes
                };
                let reserve = (sender.max_capacity() / 8).max(1);
                if mouse && sender.capacity() <= reserve {
                    if sender.is_closed() {
                        return Admission::Closed;
                    }
                    let count = mouse_shed.fetch_add(1, Ordering::Relaxed) + 1;
                    if count.is_power_of_two() {
                        tracing::warn!(count, "low-priority mouse events shed");
                    }
                    return Admission::Shed(ShedReason::ReplaceableObservation);
                }
                // Reserve a queue slot first; a rejected byte charge releases
                // the permit without publication. No payload clone/serialization.
                let permit = match sender.try_reserve() {
                    Ok(permit) => permit,
                    Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => {
                        return Admission::Closed
                    }
                    Err(tokio::sync::mpsc::error::TrySendError::Full(_)) if mouse => {
                        let count = mouse_shed.fetch_add(1, Ordering::Relaxed) + 1;
                        if count.is_power_of_two() {
                            tracing::warn!(count, "low-priority mouse events shed");
                        }
                        return Admission::Shed(ShedReason::ReplaceableObservation);
                    }
                    Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {
                        if !failed.swap(true, Ordering::AcqRel) {
                            self.document.advance();
                            on_overflow();
                            self.requests.reconcile(|| Ok(None));
                            tracing::error!(
                                capacity = sender.max_capacity(),
                                available_slots = sender.capacity(),
                                source = ?live_metadata.map(|m| m.source),
                                source_sequence = ?live_metadata.map(|m| m.source_seq),
                                admission_sequence = ?sequence,
                                phase = "ingress_slots",
                                "runtime event queue exhausted; stopping reader"
                            );
                        }
                        return Admission::FullFault;
                    }
                };
                let charge = bytes.map(|bytes| budget.reserve_detailed(bytes));
                let reservation = match charge {
                    Some(Ok(reservation)) => Some(reservation),
                    Some(Err(rejection)) => {
                        if matches!(
                            &event,
                            AccessibilityEvent::DocumentLoaded { .. }
                                | AccessibilityEvent::PagePartsLoaded(_)
                                | AccessibilityEvent::PageElements(_)
                        ) {
                            tracing::warn!(
                                source = ?live_metadata.map(|m| m.source),
                                source_sequence = ?live_metadata.map(|m| m.source_seq),
                                admission_sequence = ?sequence,
                                occupied = rejection.occupied,
                                requested = rejection.requested,
                                phase = "aggregate_ingress",
                                "document event aggregate byte reservation rejected"
                            );
                        }
                        None
                    }
                    None => None,
                };
                let Some(reservation) = reservation else {
                    if mouse {
                        let count = mouse_shed.fetch_add(1, Ordering::Relaxed) + 1;
                        if count.is_power_of_two() {
                            tracing::warn!(count, "low-priority mouse events shed");
                        }
                        return Admission::Shed(ShedReason::ReplaceableObservation);
                    }
                    if !failed.swap(true, Ordering::AcqRel) {
                        self.document.advance();
                        on_overflow();
                        self.requests.reconcile(|| Ok(None));
                        tracing::error!(
                            measured_bytes = ?bytes,
                            source = ?live_metadata.map(|m| m.source),
                            source_sequence = ?live_metadata.map(|m| m.source_seq),
                            admission_sequence = ?sequence,
                            document_epoch = ?scope,
                            "runtime event byte budget exhausted; stopping reader"
                        );
                    }
                    return Admission::FullFault;
                };
                if failed.load(Ordering::Acquire) {
                    return Admission::Closed;
                }
                let mouse = update.map(|update| Arc::new(Mutex::new(Some(update))));
                if let (Some(cell), Some(tail)) = (mouse.as_ref(), tail.as_mut()) {
                    **tail = Arc::downgrade(cell);
                }
                permit.send(QueuedEvent {
                    event,
                    scope,
                    queued_at: std::time::Instant::now(),
                    live_metadata,
                    live_generation,
                    paired_region,
                    receipt_lane: None,
                    _reservation: reservation,
                    mouse,
                });
                tracing::trace!(
                    depth = sender.max_capacity() - sender.capacity(),
                    "runtime event queue"
                );
                Admission::Accepted(sequence)
            }
        }
    }

    /// Current and peak conservatively charged retained ingress bytes.
    /// Standalone compatibility channels intentionally have no live budget.
    pub fn ingress_bytes(&self) -> Option<(usize, usize)> {
        match &self.sender {
            EventSender::Bounded { budget, .. } => Some(budget.usage()),
            EventSender::Unbounded(_) => None,
        }
    }

    /// Register a native worker's busy-period deadline. Idle time is excluded.
    pub fn watch_worker(
        &self,
        boundary: &'static str,
        limit: std::time::Duration,
    ) -> Option<crate::watchdog::WorkerWatch> {
        let watch = self.workers.register(boundary, limit);
        if watch.is_none() {
            self.fault("worker watchdog registration");
        }
        watch
    }

    pub(crate) fn supervise(
        &self,
        speech: crate::SpeechIdle,
    ) -> std::io::Result<crate::watchdog::Supervisor> {
        let sink = self.clone();
        crate::watchdog::Supervisor::start(move || {
            sink.requests.reconcile(|| sink.current_live_generation());
            if sink.requests.stalled() {
                sink.fault("native request deadline exceeded");
                return false;
            }
            if sink.is_closed() {
                return false;
            }
            if sink
                .live
                .try_read()
                .is_ok_and(|state| state.expired(std::time::Instant::now()))
            {
                sink.fault("live health lease expired");
                return false;
            }
            if let Some(boundary) = sink.workers.expired() {
                sink.fault(boundary);
                return false;
            }
            if !speech.is_healthy() {
                sink.fault("speech worker unhealthy");
                return false;
            }
            true
        })
    }

    /// Close typed authority on normal host shutdown without inventing a
    /// runtime fault or replacing the already selected exit reason.
    pub(crate) fn retire_on_shutdown(&self) {
        // Native owners must observe the intentional shutdown cut before
        // a concurrent health report can see its revoked output epoch.
        if matches!(&self.sender, EventSender::Bounded { .. }) {
            self.reduction.store(REDUCTION_RETIRED, Ordering::Release);
        }
        if let Some(admission) = self.command_admission() {
            admission.revoke_output_for_lifecycle(
                crate::command_admission::OutputAvailability::Unavailable,
            );
        }
        if let EventSender::Bounded { failed, .. } = &self.sender {
            if !failed.swap(true, Ordering::AcqRel) {
                self.document.advance();
            }
            self.requests.reconcile(|| Ok(None));
        }
    }

    /// Report loss of a required native processing boundary. The live host
    /// releases keyboard interception instead of continuing with missing actions.
    pub fn fault(&self, boundary: &'static str) {
        self.reduction.store(REDUCTION_RETIRED, Ordering::Release);
        if let Some(admission) = self.command_admission() {
            admission.revoke_output_for_lifecycle(
                crate::command_admission::OutputAvailability::Unavailable,
            );
        }
        if let EventSender::Bounded {
            failed,
            on_overflow,
            ..
        } = &self.sender
        {
            fault_bounded(
                failed,
                &self.document,
                &self.requests,
                on_overflow.as_ref(),
                boundary,
            );
        } else {
            tracing::error!(boundary, "standalone processing boundary failed");
        }
    }

    /// Whether the event loop has gone or ingress has faulted.
    pub fn is_closed(&self) -> bool {
        match &self.sender {
            EventSender::Unbounded(sender) => sender.is_closed(),
            EventSender::Bounded { sender, failed, .. } => {
                sender.is_closed()
                    || failed.load(Ordering::Acquire)
                    || self.reduction.load(Ordering::Acquire) == REDUCTION_RETIRED
            }
        }
    }
}

/// A system's source of accessibility events.
pub trait EventSource: Send + Sync {
    /// Starts listening for the system's accessibility events, passing them to `sink`.
    fn start(&mut self, sink: EventSink) -> Result<(), RuntimeError>;

    /// Stops listening for platform accessibility events.
    fn stop(&mut self) -> Result<(), RuntimeError>;

    /// Returns whether the listener is actively running.
    fn is_active(&self) -> bool;
}

/// Mock accessibility event source for testing, differential verification, and headless CI.
#[derive(Debug, Default, Clone)]
pub struct MockEventSource {
    active: Arc<AtomicBool>,
    sink: Arc<Mutex<Option<EventSink>>>,
}

impl MockEventSource {
    pub fn new() -> Self {
        Self::default()
    }

    /// Injects a synthetic accessibility event directly into the sink.
    pub fn inject_event(&self, event: AccessibilityEvent) -> Result<(), RuntimeError> {
        if !self.is_active() {
            return Err(RuntimeError::EventSource("Listener is not active".into()));
        }
        let guard = match self.sink.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        match *guard {
            Some(ref sink) => {
                if sink.send(event) {
                    Ok(())
                } else {
                    Err(RuntimeError::EventSource("Event sink unavailable".into()))
                }
            }
            None => Err(RuntimeError::EventSource("No active sender channel".into())),
        }
    }
}

impl EventSource for MockEventSource {
    fn start(&mut self, sink: EventSink) -> Result<(), RuntimeError> {
        self.active.store(true, Ordering::SeqCst);
        let mut guard = match self.sink.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        *guard = Some(sink);
        Ok(())
    }

    fn stop(&mut self) -> Result<(), RuntimeError> {
        self.active.store(false, Ordering::SeqCst);
        let mut guard = match self.sink.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        *guard = None;
        Ok(())
    }

    fn is_active(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use okur_core::event::{FocusEvent, Role};

    fn original_renewal_context() -> LiveContext {
        use okur_core::semantic_contract::*;
        LiveContext {
            resolved: ScopeState {
                scope: Scope {
                    provider: Some(ProviderInstanceId::FIRST),
                    process: Some(ProcessIncarnation::FIRST),
                    window: Some(WindowIncarnation::FIRST),
                    focus: Some(FocusGeneration::FIRST),
                    ..Scope::session(SessionId::FIRST)
                },
                object: None,
                revision: None,
                text_revision: None,
            },
            permission: Permission::Granted,
            sensitivity: Sensitivity::Ordinary,
            editable: Fact::Known(false),
            health: ProviderHealth::Healthy,
        }
    }

    #[test]
    fn original_context_renewal_contention_preserves_lease_and_session() -> Result<(), ErrorCode> {
        let (sink, _rx) = EventSink::bounded(4, || {});
        let context = original_renewal_context();
        let generation = sink.publish_live_contexts(0, &[context])?;
        let epoch = sink.document_epoch().current();
        let original = sink
            .live_lease(ProviderInstanceId::FIRST)
            .ok_or(ErrorCode::Fault)?;
        {
            let held = sink.live.read().map_err(|_| ErrorCode::Fault)?;
            assert_eq!(
                sink.renew_original_live_contexts(generation, epoch, &[context]),
                Err(ErrorCode::Busy)
            );
            assert_eq!(
                held.lease(ProviderInstanceId::FIRST, std::time::Instant::now())
                    .ok_or(ErrorCode::Fault)?
                    .expires_at,
                original.expires_at
            );
        }
        assert!(!sink.is_closed());
        let deadline = sink.renew_original_live_contexts(generation, epoch, &[context])?;
        let renewed = sink
            .live_lease(ProviderInstanceId::FIRST)
            .ok_or(ErrorCode::Fault)?;
        assert_eq!(renewed.expires_at, deadline);
        assert!(deadline >= original.expires_at);
        assert_eq!(renewed.generation, generation);
        assert_eq!(sink.document_epoch().current(), epoch);
        Ok(())
    }

    #[test]
    fn original_context_renewal_refuses_expired_or_changed_authority() -> Result<(), ErrorCode> {
        let (sink, _rx) = EventSink::bounded(4, || {});
        let context = original_renewal_context();
        let generation = sink.publish_live_contexts(0, &[context])?;
        let epoch = sink.document_epoch().current();
        let original = sink
            .live_lease(ProviderInstanceId::FIRST)
            .ok_or(ErrorCode::Fault)?;
        let changed = LiveContext {
            health: ProviderHealth::Unknown,
            ..context
        };
        assert_eq!(
            sink.renew_original_live_contexts(generation, epoch, &[changed]),
            Err(ErrorCode::Stale)
        );
        assert_eq!(
            sink.renew_original_live_contexts(generation + 1, epoch, &[context]),
            Err(ErrorCode::Stale)
        );
        assert_eq!(
            sink.renew_original_live_contexts(generation, epoch + 1, &[context]),
            Err(ErrorCode::Stale)
        );
        assert_eq!(
            sink.live_lease(ProviderInstanceId::FIRST)
                .ok_or(ErrorCode::Fault)?
                .expires_at,
            original.expires_at
        );
        // Deterministic expired lease, without scheduler-dependent sleeps.
        let (expired, _rx) = EventSink::bounded(4, || {});
        {
            let mut state = expired.live.write().map_err(|_| ErrorCode::Fault)?;
            state.publish(0, &[context], std::time::Instant::now() - HEALTH_LEASE)?;
        }
        let epoch = expired.document_epoch().current();
        assert_eq!(
            expired.renew_original_live_contexts(1, epoch, &[context]),
            Err(ErrorCode::ProviderLost)
        );
        assert!(expired.live_lease(ProviderInstanceId::FIRST).is_none());
        Ok(())
    }

    #[test]
    fn original_context_renewal_does_not_relax_publication_fault() -> Result<(), ErrorCode> {
        let (sink, _rx) = EventSink::bounded(4, || {});
        let context = original_renewal_context();
        let generation = sink.publish_live_contexts(0, &[context])?;
        {
            let _held = sink.live.read().map_err(|_| ErrorCode::Fault)?;
            assert_eq!(
                sink.publish_live_contexts(generation, &[context]),
                Err(ErrorCode::Busy)
            );
        }
        assert!(sink.is_closed());
        assert_eq!(
            sink.renew_original_live_contexts(
                generation,
                sink.document_epoch().current(),
                &[context]
            ),
            Err(ErrorCode::ProviderLost)
        );
        Ok(())
    }

    #[test]
    fn typed_admission_distinguishes_dispositions() {
        use okur_core::semantic_contract::{Admission, ShedReason};
        let faults = Arc::new(AtomicU64::new(0));
        let count = faults.clone();
        let (sink, rx) = EventSink::bounded(4, move || {
            count.fetch_add(1, Ordering::SeqCst);
        });
        let old = sink.document_epoch().current();
        sink.document_epoch().advance();
        assert_eq!(
            sink.send_typed(AccessibilityEvent::PagePartsLoaded(Vec::new()), Some(old)),
            Admission::Stale
        );
        for _ in 0..3 {
            assert!(matches!(
                sink.send_typed(AccessibilityEvent::MouseMoved { x: 1, y: 2 }, None),
                Admission::Accepted(_)
            ));
        }
        assert_eq!(
            sink.send_typed(AccessibilityEvent::MouseMoved { x: 1, y: 2 }, None),
            Admission::Shed(ShedReason::ReplaceableObservation)
        );
        assert!(matches!(
            sink.send_typed(AccessibilityEvent::Focus(FocusEvent::new(Role::Edit)), None),
            Admission::Accepted(_)
        ));
        assert_eq!(rx.len(), 4);
        assert_eq!(
            sink.send_typed(AccessibilityEvent::Focus(FocusEvent::new(Role::Edit)), None),
            Admission::FullFault
        );
        assert_eq!(
            sink.send_typed(AccessibilityEvent::Focus(FocusEvent::new(Role::Edit)), None),
            Admission::Closed
        );
        assert_eq!(faults.load(Ordering::SeqCst), 1);
        assert_eq!(rx.len(), 4);
        assert!(Admission::Coalesced(okur_core::semantic_contract::Sequence::FIRST).legacy_bool());
    }

    #[tokio::test]
    async fn live_metadata_is_preserved_on_original_bounded_queue(
    ) -> Result<(), Box<dyn std::error::Error>> {
        use okur_core::semantic_contract::*;
        let scope = Scope {
            provider: Some(ProviderInstanceId::FIRST),
            process: Some(ProcessIncarnation::FIRST),
            window: Some(WindowIncarnation::FIRST),
            focus: Some(FocusGeneration::FIRST),
            ..Scope::session(SessionId::FIRST)
        };
        let state = ScopeState {
            scope,
            object: None,
            revision: None,
            text_revision: None,
        };
        let metadata = LiveMetadata {
            schema: LIVE_VERSION,
            scope,
            matching: ScopeMatch::Focus,
            source: SourceRef {
                session: scope.session,
                provider: scope.provider,
                source: SourceId::FIRST,
            },
            source_seq: SourceSequence::FIRST,
            observed_at: MonoInstant {
                clock: ClockId::FIRST,
                nanos: 1,
            },
            enqueued_at: MonoInstant {
                clock: ClockId::FIRST,
                nanos: 2,
            },
            causal: None,
            target: None,
            revision: None,
            text_revision: None,
            sensitivity: Sensitivity::Ordinary,
        };
        let (sink, mut rx) = EventSink::bounded(4, || {});
        let event = AccessibilityEvent::Focus(FocusEvent::new(Role::Button));
        let started = std::time::Instant::now();
        let samples = 100_000_u128;
        for _ in 0..samples {
            let envelope = LiveEnvelope::new(
                1,
                std::hint::black_box(metadata),
                AccessibilityEvent::MouseMoved { x: 1, y: 2 },
            )?;
            std::hint::black_box(envelope);
        }
        println!("C0 runtime envelope_bytes={} queued_event_bytes={} legacy_payload_bytes={} envelope_creation_ns_mean={} iterations={samples}",
            std::mem::size_of::<LiveEnvelope>(), std::mem::size_of::<QueuedEvent>(),
            std::mem::size_of::<AccessibilityEvent>(), started.elapsed().as_nanos() / samples);
        sink.publish_live_scope(0, state)?;
        sink.register_live_source(1, metadata.source)?;
        let envelope = LiveEnvelope::new(1, metadata, event.clone())?;
        assert!(matches!(
            sink.send_live(envelope, &state, None),
            Admission::Accepted(_)
        ));
        let item = rx.recv_scoped().await.ok_or("missing queued event")?;
        assert_eq!(item.live_metadata, Some(metadata));
        assert_eq!(item.event, event);
        let newer = ScopeState {
            scope: Scope::session(SessionId::FIRST.checked_next().ok_or("counter")?),
            ..state
        };
        assert_eq!(
            sink.send_live(LiveEnvelope::new(1, metadata, event.clone())?, &newer, None),
            Admission::Stale
        );
        assert!(LiveEnvelope::new(
            1,
            LiveMetadata {
                sensitivity: Sensitivity::Protected,
                ..metadata
            },
            AccessibilityEvent::ConsoleText("synthetic protected canary".into())
        )
        .is_err());
        assert_eq!(
            sink.send_live(LiveEnvelope::new(1, metadata, event.clone())?, &state, None),
            Admission::Stale
        );
        let second = LiveMetadata {
            source_seq: SourceSequence::FIRST.checked_next().ok_or("sequence")?,
            ..metadata
        };
        assert!(matches!(
            sink.send_live(LiveEnvelope::new(1, second, event.clone())?, &state, None),
            Admission::Accepted(_)
        ));
        let next_scope = Scope {
            focus: Some(FocusGeneration::FIRST.checked_next().ok_or("focus")?),
            ..scope
        };
        let next_state = ScopeState {
            scope: next_scope,
            ..state
        };
        sink.publish_live_scope(1, next_state)?;
        assert_eq!(sink.publish_live_scope(1, state), Err(ErrorCode::Stale));
        let next_metadata = LiveMetadata {
            scope: next_scope,
            source: SourceRef {
                source: SourceId::FIRST.checked_next().ok_or("source")?,
                ..metadata.source
            },
            ..metadata
        };
        sink.register_live_source(2, next_metadata.source)?;
        assert!(matches!(
            sink.send_live(
                LiveEnvelope::new(2, next_metadata, event.clone())?,
                &next_state,
                None
            ),
            Admission::Accepted(_)
        ));
        assert_eq!(
            rx.recv_scoped()
                .await
                .ok_or("missing current event")?
                .live_metadata,
            Some(next_metadata)
        );
        assert_eq!(rx.len(), 0);
        let weak = LiveMetadata {
            matching: ScopeMatch::Session,
            scope: Scope::session(scope.session),
            source: SourceRef {
                provider: None,
                ..metadata.source
            },
            ..metadata
        };
        assert_eq!(
            sink.send_live(
                LiveEnvelope::new(2, weak, event.clone())?,
                &next_state,
                None
            ),
            Admission::Stale
        );
        // Fill the ordinary queue and invalidate via the independent control path.
        let faults = Arc::new(AtomicU64::new(0));
        let fault_count = faults.clone();
        let (saturated, mut saturated_rx) = EventSink::bounded(2, move || {
            fault_count.fetch_add(1, Ordering::Relaxed);
        });
        let generation = saturated.publish_live_scope(0, state)?;
        saturated.register_live_source(generation, metadata.source)?;
        assert!(matches!(
            saturated.send_live(LiveEnvelope::new(1, metadata, event.clone())?, &state, None),
            Admission::Accepted(_)
        ));
        assert!(matches!(
            saturated.send_live(LiveEnvelope::new(1, second, event.clone())?, &state, None),
            Admission::Accepted(_)
        ));
        assert_eq!(saturated_rx.len(), 2);
        saturated.notify_live_lifecycle(LiveLifecycleNotice {
            source: metadata.source,
            source_seq: second.source_seq.checked_next().ok_or("sequence")?,
            scope: next_scope,
            reason: LiveInvalidation::ProtectedFocus,
        })?;
        saturated.invalidate_live(LiveInvalidation::Shutdown);
        assert_eq!(faults.load(Ordering::Relaxed), 1);
        assert!(!saturated.live_is_current(Some(generation)));
        assert_eq!(
            saturated.publish_live_scope(generation, state),
            Err(ErrorCode::ProviderLost)
        );
        drop(saturated);
        assert!(saturated_rx.recv_scoped().await.is_none());
        let mut focus = FocusEvent::new(Role::Edit).with_value("synthetic protected canary");
        focus.password = true;
        assert!(LiveEnvelope::new(1, metadata, AccessibilityEvent::Focus(focus)).is_err());
        let (tx, _) = tokio::sync::mpsc::unbounded_channel();
        let legacy = EventSink::new(tx);
        assert_eq!(
            legacy.send_live(LiveEnvelope::new(1, metadata, event)?, &state, None),
            Admission::Closed
        );
        Ok(())
    }

    #[tokio::test]
    async fn cross_provider_pair_checks_each_identity_and_sequence() -> Result<(), ErrorCode> {
        use okur_core::semantic_contract::*;
        let (sink, mut rx) = EventSink::bounded(8, || {});
        let make_context = |provider| {
            let scope = Scope {
                provider: Some(provider),
                process: Some(ProcessIncarnation::FIRST),
                window: Some(WindowIncarnation::FIRST),
                focus: Some(FocusGeneration::FIRST),
                ..Scope::session(SessionId::FIRST)
            };
            let object = ObjectRef {
                scope: ObjectScope {
                    session: scope.session,
                    provider,
                    process: ProcessIncarnation::FIRST,
                    window: WindowIncarnation::FIRST,
                    root: None,
                    generation: ObjectGeneration::FIRST,
                },
                token: ObjectToken::FIRST,
            };
            LiveContext {
                resolved: ScopeState {
                    scope,
                    object: Some(object),
                    revision: Some(RevisionRef {
                        object,
                        revision: Revision::FIRST,
                    }),
                    text_revision: None,
                },
                permission: Permission::Granted,
                sensitivity: Sensitivity::Ordinary,
                editable: Fact::Known(false),
                health: ProviderHealth::Healthy,
            }
        };
        let a = make_context(ProviderInstanceId::FIRST);
        let b = make_context(
            ProviderInstanceId::FIRST
                .checked_next()
                .ok_or(ErrorCode::Fault)?,
        );
        let generation = sink.publish_live_contexts(0, &[a, b])?;
        let source = |context: LiveContext| SourceRef {
            session: context.resolved.scope.session,
            provider: context.resolved.scope.provider,
            source: SourceId::FIRST,
        };
        sink.register_live_source(generation, source(a))?;
        sink.register_live_source(generation, source(b))?;
        let meta = |context: LiveContext, seq, causal, clock| LiveMetadata {
            schema: LIVE_VERSION,
            source: source(context),
            source_seq: seq,
            scope: context.resolved.scope,
            matching: ScopeMatch::ObjectRevision,
            observed_at: MonoInstant { clock, nanos: 5 },
            enqueued_at: MonoInstant { clock, nanos: 6 },
            causal: Some(causal),
            target: context.resolved.object,
            revision: context.resolved.revision,
            text_revision: None,
            sensitivity: Sensitivity::Ordinary,
        };
        let mut region = LiveRegionEvent::new("Knight f3", Politeness::Assertive);
        region.atomic = true;
        region.region_id = Some("notation".into());
        let alert = AccessibilityEvent::AppNotification {
            text: "Knight f3".into(),
            politeness: Politeness::Assertive,
            app: Some("fixture".into()),
        };
        let region_event = AccessibilityEvent::LiveRegion(region);
        let mut seq = SourceSequence::FIRST;
        let clock_b = ClockId::FIRST.checked_next().ok_or(ErrorCode::Fault)?;
        let causal_b = CausalId::FIRST.checked_next().ok_or(ErrorCode::Fault)?;
        for reverse in [false, true] {
            // Coincident object tokens are NOT object identity. Each metadata
            // anchor validates in its own namespace, including unrelated clocks.
            let ma = meta(a, seq, CausalId::FIRST, ClockId::FIRST);
            let mb = meta(b, seq, causal_b, clock_b);
            let first = LiveEnvelope::new(generation, ma, region_event.clone())?;
            let second = LiveEnvelope::new(generation, mb, alert.clone())?;
            let (first, second) = if reverse {
                (second, first)
            } else {
                (first, second)
            };
            let pair = sink
                .pair_confirmed_foreground_reports(generation, first, second)
                .map_err(|_| ErrorCode::Fault)?;
            assert_eq!(pair.metadata(), &mb);
            assert!(matches!(
                sink.send_live(pair, &b.resolved, None),
                Admission::Accepted(_)
            ));
            let item = rx.recv_scoped().await.ok_or(ErrorCode::Fault)?;
            assert_eq!(item.live_metadata, Some(mb));
            assert_eq!(item.event, alert);
            assert_eq!(item.paired_region.as_ref().map(|p| p.first), Some(ma));
            seq = seq.checked_next().ok_or(ErrorCode::Fault)?;
        }
        // If either sequence was already consumed, pairing returns both
        // originals for ordinary admission; it does not consume either.
        let ma = meta(a, seq, CausalId::FIRST, ClockId::FIRST);
        let mb = meta(b, SourceSequence::FIRST, causal_b, clock_b);
        let originals = sink.pair_confirmed_foreground_reports(
            generation,
            LiveEnvelope::new(generation, ma, region_event.clone())?,
            LiveEnvelope::new(generation, mb, alert.clone())?,
        );
        let (fresh, stale) = *originals.err().ok_or(ErrorCode::Fault)?;
        assert_eq!(sink.send_live(stale, &b.resolved, None), Admission::Stale);
        assert!(matches!(
            sink.send_live(fresh, &a.resolved, None),
            Admission::Accepted(_)
        ));
        let item = rx.recv_scoped().await.ok_or(ErrorCode::Fault)?;
        assert_eq!(item.event, region_event);
        assert!(item.paired_region.is_none());
        // Same text, no positive proof: independent application alert survives.
        let mb = meta(b, seq, causal_b, clock_b);
        assert!(matches!(
            sink.send_live(
                LiveEnvelope::new(generation, mb, alert.clone())?,
                &b.resolved,
                None
            ),
            Admission::Accepted(_)
        ));
        assert_eq!(rx.recv().await, Some(alert.clone()));
        drop(item);
        assert_eq!(sink.ingress_bytes().map(|v| v.0), Some(0));
        assert_eq!(sink.live_source_gaps(), Some(0));

        let seq = seq.checked_next().ok_or(ErrorCode::Fault)?;
        let ma = meta(a, seq, CausalId::FIRST, ClockId::FIRST);
        let mb = meta(b, seq, causal_b, clock_b);
        let pair = sink
            .pair_confirmed_foreground_reports(
                generation,
                LiveEnvelope::new(generation, ma, region_event)?,
                LiveEnvelope::new(generation, mb, alert)?,
            )
            .map_err(|_| ErrorCode::Fault)?;
        sink.publish_live_contexts(generation, &[b])?;
        assert_eq!(sink.send_live(pair, &b.resolved, None), Admission::Stale);
        assert!(!sink.is_closed());
        // A partner may be delivered after proof construction. A partial
        // supersession is an explicit fault, not loss of the other report.
        let generation =
            sink.publish_live_contexts(sink.live_generation().ok_or(ErrorCode::Fault)?, &[a, b])?;
        let ma = meta(a, seq, CausalId::FIRST, ClockId::FIRST);
        let mb = meta(b, seq, causal_b, clock_b);
        let mut region = LiveRegionEvent::new("Knight f3", Politeness::Assertive);
        region.atomic = true;
        region.region_id = Some("notation".into());
        let alert = AccessibilityEvent::AppNotification {
            text: "Knight f3".into(),
            politeness: Politeness::Assertive,
            app: Some("fixture".into()),
        };
        let pair = sink
            .pair_confirmed_foreground_reports(
                generation,
                LiveEnvelope::new(generation, ma, AccessibilityEvent::LiveRegion(region))?,
                LiveEnvelope::new(generation, mb, alert.clone())?,
            )
            .map_err(|_| ErrorCode::Fault)?;
        assert!(matches!(
            sink.send_live(LiveEnvelope::new(generation, mb, alert)?, &b.resolved, None),
            Admission::Accepted(_)
        ));
        assert_eq!(
            sink.send_live(pair, &b.resolved, None),
            Admission::FullFault
        );
        assert!(sink.is_closed());
        Ok(())
    }

    #[tokio::test]
    async fn paired_reduction_preflights_both_watermarks_before_consuming_either(
    ) -> Result<(), ErrorCode> {
        for stale_first in [false, true] {
            use okur_core::semantic_contract::*;
            let fault_count = Arc::new(AtomicU64::new(0));
            let count = fault_count.clone();
            let (sink, mut rx) = EventSink::bounded(8, move || {
                count.fetch_add(1, Ordering::AcqRel);
            });
            let make_context = |provider| {
                let scope = Scope {
                    provider: Some(provider),
                    process: Some(ProcessIncarnation::FIRST),
                    window: Some(WindowIncarnation::FIRST),
                    focus: Some(FocusGeneration::FIRST),
                    ..Scope::session(SessionId::FIRST)
                };
                let object = ObjectRef {
                    scope: ObjectScope {
                        session: scope.session,
                        provider,
                        process: ProcessIncarnation::FIRST,
                        window: WindowIncarnation::FIRST,
                        root: None,
                        generation: ObjectGeneration::FIRST,
                    },
                    token: ObjectToken::FIRST,
                };
                LiveContext {
                    resolved: ScopeState {
                        scope,
                        object: Some(object),
                        revision: Some(RevisionRef {
                            object,
                            revision: Revision::FIRST,
                        }),
                        text_revision: None,
                    },
                    permission: Permission::Granted,
                    sensitivity: Sensitivity::Ordinary,
                    editable: Fact::Known(false),
                    health: ProviderHealth::Healthy,
                }
            };
            let a = make_context(ProviderInstanceId::FIRST);
            let b = make_context(
                ProviderInstanceId::FIRST
                    .checked_next()
                    .ok_or(ErrorCode::Fault)?,
            );
            let generation = sink.publish_live_contexts(0, &[a, b])?;
            let source = |context: LiveContext| SourceRef {
                session: context.resolved.scope.session,
                provider: context.resolved.scope.provider,
                source: SourceId::FIRST,
            };
            sink.register_live_source(generation, source(a))?;
            sink.register_live_source(generation, source(b))?;
            let meta = |context: LiveContext, seq, causal, clock| LiveMetadata {
                schema: LIVE_VERSION,
                source: source(context),
                source_seq: seq,
                scope: context.resolved.scope,
                matching: ScopeMatch::ObjectRevision,
                observed_at: MonoInstant { clock, nanos: 5 },
                enqueued_at: MonoInstant { clock, nanos: 6 },
                causal: Some(causal),
                target: context.resolved.object,
                revision: context.resolved.revision,
                text_revision: None,
                sensitivity: Sensitivity::Ordinary,
            };
            let mut region = LiveRegionEvent::new("Knight f3", Politeness::Assertive);
            region.atomic = true;
            region.region_id = Some("notation".into());
            let alert = AccessibilityEvent::AppNotification {
                text: "Knight f3".into(),
                politeness: Politeness::Assertive,
                app: Some("fixture".into()),
            };
            let region_event = AccessibilityEvent::LiveRegion(region);

            let seq = SourceSequence::FIRST;
            let ma = meta(a, seq, CausalId::FIRST, ClockId::FIRST);
            let mb = meta(b, seq, CausalId::FIRST, ClockId::FIRST);
            let pair = sink
                .pair_confirmed_foreground_reports(
                    generation,
                    LiveEnvelope::new(generation, ma, region_event)?,
                    LiveEnvelope::new(generation, mb, alert)?,
                )
                .map_err(|_| ErrorCode::Fault)?;
            assert!(matches!(
                sink.send_live(pair, &b.resolved, None),
                Admission::Accepted(_)
            ));
            let (stale, fresh) = {
                let state = sink.live.read().map_err(|_| ErrorCode::Fault)?;
                let a_order = state.source(ma.source).ok_or(ErrorCode::Fault)?;
                let b_order = state.source(mb.source).ok_or(ErrorCode::Fault)?;
                if stale_first {
                    (a_order, b_order)
                } else {
                    (b_order, a_order)
                }
            };
            // Deterministically inject an already-consumed member AFTER admission
            // and BEFORE dequeue. There is only one real reduction consumer;
            // deliberately bypass it to test the negative invariant.
            assert!(stale.reduce(seq));
            assert!(fresh.can_reduce(seq));
            assert!(rx.recv_scoped().await.is_none());
            assert!(
                fresh.can_reduce(seq),
                "the remaining valid watermark was consumed"
            );
            assert_eq!(fault_count.load(Ordering::Acquire), 1);
            assert!(sink.is_closed());
            assert_eq!(sink.ingress_bytes().map(|v| v.0), Some(0));
        }
        Ok(())
    }

    #[tokio::test]
    async fn repeated_start_shutdown_releases_ingress_and_rejects_previous_session(
    ) -> Result<(), ErrorCode> {
        use okur_core::semantic_contract::*;
        let mut session = SessionId::FIRST;
        let mut old: Option<(EventSink, LiveEnvelope)> = None;
        for _ in 0..32 {
            let (sink, mut rx) = EventSink::bounded(8, || {});
            let scope = Scope {
                provider: Some(ProviderInstanceId::FIRST),
                process: Some(ProcessIncarnation::FIRST),
                window: Some(WindowIncarnation::FIRST),
                focus: Some(FocusGeneration::FIRST),
                ..Scope::session(session)
            };
            let current = ScopeState {
                scope,
                object: None,
                revision: None,
                text_revision: None,
            };
            let generation = sink.publish_live_scope(0, current)?;
            let source = SourceRef {
                session,
                provider: scope.provider,
                source: SourceId::FIRST,
            };
            sink.register_live_source(generation, source)?;
            let metadata = LiveMetadata {
                schema: LIVE_VERSION,
                source,
                source_seq: SourceSequence::FIRST,
                scope,
                matching: ScopeMatch::Focus,
                observed_at: MonoInstant {
                    clock: ClockId::FIRST,
                    nanos: 1,
                },
                enqueued_at: MonoInstant {
                    clock: ClockId::FIRST,
                    nanos: 2,
                },
                causal: None,
                target: None,
                revision: None,
                text_revision: None,
                sensitivity: Sensitivity::Ordinary,
            };
            if let Some((old_sink, delayed)) = old.take() {
                assert!(old_sink.is_closed());
                assert_eq!(old_sink.ingress_bytes().map(|v| v.0), Some(0));
                assert_eq!(sink.send_live(delayed, &current, None), Admission::Stale);
            }
            let event = AccessibilityEvent::Focus(FocusEvent::new(Role::Button));
            assert!(matches!(
                sink.send_live(
                    LiveEnvelope::new(generation, metadata, event.clone())?,
                    &current,
                    None
                ),
                Admission::Accepted(_)
            ));
            assert!(sink.ingress_bytes().is_some_and(|v| v.0 > 0));
            sink.retire_on_shutdown();
            sink.retire_on_shutdown();
            rx.receiver.close();
            assert!(rx.recv_scoped().await.is_none());
            assert_eq!(sink.ingress_bytes().map(|v| v.0), Some(0));
            old = Some((sink, LiveEnvelope::new(generation, metadata, event)?));
            session = session.checked_next().ok_or(ErrorCode::Fault)?;
        }
        Ok(())
    }

    #[tokio::test]
    async fn capture_ticket_prevents_aba_when_foreground_returns() -> Result<(), ErrorCode> {
        use okur_core::semantic_contract::*;
        let (sink, mut rx) = EventSink::bounded(8, || {});
        let scope = Scope {
            provider: Some(ProviderInstanceId::FIRST),
            process: Some(ProcessIncarnation::FIRST),
            window: Some(WindowIncarnation::FIRST),
            focus: Some(FocusGeneration::FIRST),
            ..Scope::session(SessionId::FIRST)
        };
        let current = ScopeState {
            scope,
            object: None,
            revision: None,
            text_revision: None,
        };
        let a = sink.publish_live_scope(0, current)?;
        let source = SourceRef {
            session: scope.session,
            provider: scope.provider,
            source: SourceId::FIRST,
        };
        sink.register_live_source(a, source)?;
        let metadata = LiveMetadata {
            schema: LIVE_VERSION,
            source,
            source_seq: SourceSequence::FIRST,
            scope,
            matching: ScopeMatch::Focus,
            observed_at: MonoInstant {
                clock: ClockId::FIRST,
                nanos: 1,
            },
            enqueued_at: MonoInstant {
                clock: ClockId::FIRST,
                nanos: 2,
            },
            causal: None,
            target: None,
            revision: None,
            text_revision: None,
            sensitivity: Sensitivity::Ordinary,
        };
        let event = AccessibilityEvent::Focus(FocusEvent::new(Role::Button));
        let delayed = LiveEnvelope::new(a, metadata, event.clone())?;
        let b = sink.publish_live_scope(
            a,
            ScopeState {
                scope: Scope {
                    provider: ProviderInstanceId::FIRST.checked_next(),
                    ..scope
                },
                ..current
            },
        )?;
        let c = sink.publish_live_scope(b, current)?;
        assert_ne!(a, c);
        assert_eq!(sink.send_live(delayed, &current, None), Admission::Stale);
        assert!(matches!(
            sink.send_live(
                LiveEnvelope::new(c, metadata, event.clone())?,
                &current,
                None
            ),
            Admission::Accepted(_)
        ));
        assert_eq!(rx.recv().await, Some(event));
        assert_eq!(sink.live_source_gaps(), Some(0));
        Ok(())
    }

    #[tokio::test]
    async fn scoped_mouse_coalescing_preserves_alerts_and_charges() -> Result<(), ErrorCode> {
        use okur_core::event::Politeness;
        use okur_core::semantic_contract::*;
        let (sink, mut rx) = EventSink::bounded(8, || {});
        let scope = Scope {
            provider: Some(ProviderInstanceId::FIRST),
            process: Some(ProcessIncarnation::FIRST),
            window: Some(WindowIncarnation::FIRST),
            focus: Some(FocusGeneration::FIRST),
            ..Scope::session(SessionId::FIRST)
        };
        let state = ScopeState {
            scope,
            object: None,
            revision: None,
            text_revision: None,
        };
        let generation = sink.publish_live_scope(0, state)?;
        let source = SourceRef {
            session: scope.session,
            provider: scope.provider,
            source: SourceId::FIRST,
        };
        sink.register_live_source(generation, source)?;
        let mut source_seq = SourceSequence::FIRST;
        let mut send = |event, causal| -> Result<Admission, ErrorCode> {
            let metadata = LiveMetadata {
                schema: LIVE_VERSION,
                source,
                source_seq,
                scope,
                matching: ScopeMatch::Focus,
                observed_at: MonoInstant {
                    clock: ClockId::FIRST,
                    nanos: source_seq.get(),
                },
                enqueued_at: MonoInstant {
                    clock: ClockId::FIRST,
                    nanos: source_seq.get(),
                },
                causal,
                target: None,
                revision: None,
                text_revision: None,
                sensitivity: Sensitivity::Ordinary,
            };
            source_seq = source_seq.checked_next().ok_or(ErrorCode::Fault)?;
            Ok(sink.send_live(LiveEnvelope::new(1, metadata, event)?, &state, None))
        };
        let mut samples = Vec::with_capacity(10_000);
        let mut original_slot = None;
        for x in 0..10_000 {
            // Renew unchanged authoritative state, not the generation.
            if x % 1000 == 0 {
                sink.publish_live_scope(generation, state)?;
            }
            let start = std::time::Instant::now();
            let outcome = send(AccessibilityEvent::MouseMoved { x, y: 0 }, None)?;
            samples.push(start.elapsed().as_nanos());
            if x == 0 {
                if let Admission::Accepted(slot) = outcome {
                    original_slot = Some(slot);
                }
                assert!(original_slot.is_some());
            } else {
                assert_eq!(Some(outcome), original_slot.map(Admission::Coalesced));
            }
        }
        assert_eq!(rx.len(), 1);
        let charge = sink.ingress_bytes().ok_or(ErrorCode::Fault)?.0;
        assert!(charge > 0);
        let alert = AccessibilityEvent::AppNotification {
            text: "same synthetic move".into(),
            politeness: Politeness::Assertive,
            app: None,
        };
        assert!(matches!(
            send(alert.clone(), Some(CausalId::FIRST))?,
            Admission::Accepted(_)
        ));
        assert!(matches!(
            send(alert.clone(), CausalId::FIRST.checked_next())?,
            Admission::Accepted(_)
        ));
        assert!(matches!(
            send(AccessibilityEvent::MouseMoved { x: 10000, y: 0 }, None)?,
            Admission::Accepted(_)
        ));
        assert_eq!(rx.len(), 4);
        assert_eq!(
            rx.recv().await,
            Some(AccessibilityEvent::MouseMoved { x: 9999, y: 0 })
        );
        assert_eq!(rx.recv().await, Some(alert.clone()));
        assert_eq!(rx.recv().await, Some(alert));
        assert_eq!(
            rx.recv().await,
            Some(AccessibilityEvent::MouseMoved { x: 10000, y: 0 })
        );
        assert_eq!(sink.ingress_bytes().ok_or(ErrorCode::Fault)?.0, 0);
        samples.sort_unstable();
        let percentile = |p: usize| samples.get(p * 100 - 1).copied().unwrap_or_default();
        println!("scoped mouse: offers=10000 coalesced=9999 first_slot_charge_bytes={charge} p50/p95/p99/max_ns={}/{}/{}/{} peak_bytes={}",
            percentile(50), percentile(95), percentile(99), percentile(100),
            sink.ingress_bytes().ok_or(ErrorCode::Fault)?.1);
        Ok(())
    }

    #[tokio::test]
    async fn byte_capacity_faults_before_count_and_releases_on_drop() {
        let (sink, rx) = EventSink::bounded(256, || {});
        let text = "x".repeat(3 * 1024 * 1024);
        assert!(matches!(
            sink.send_typed(AccessibilityEvent::ConsoleText(text.clone()), None),
            Admission::Accepted(_)
        ));
        assert_eq!(
            sink.send_typed(AccessibilityEvent::ConsoleText(text), None),
            Admission::FullFault
        );
        assert_eq!(rx.len(), 1);
        assert!(sink
            .ingress_bytes()
            .is_some_and(|(used, peak)| used > 3 * 1024 * 1024 && peak <= 4 * 1024 * 1024));
        drop(rx);
        assert!(sink.ingress_bytes().is_some_and(|(used, _)| used == 0));
    }

    #[test]
    fn fault_during_logical_dispatch_fence_rejects_permit() -> Result<(), ErrorCode> {
        use okur_core::semantic_contract::*;
        let (sink, _receiver) = EventSink::bounded(8, || {});
        let scope = Scope {
            provider: Some(ProviderInstanceId::FIRST),
            process: Some(ProcessIncarnation::FIRST),
            window: Some(WindowIncarnation::FIRST),
            focus: Some(FocusGeneration::FIRST),
            ..Scope::session(SessionId::FIRST)
        };
        let context = LiveContext {
            resolved: ScopeState {
                scope,
                object: None,
                revision: None,
                text_revision: None,
            },
            permission: Permission::Granted,
            sensitivity: Sensitivity::Ordinary,
            editable: Fact::Known(false),
            health: ProviderHealth::Healthy,
        };
        let generation = sink.publish_live_contexts(0, &[context])?;
        let result = sink.fence_dispatch(generation, context, || {
            sink.invalidate_live(LiveInvalidation::EmergencyStop);
            Ok(7_u32)
        });
        assert_eq!(result, Err(ErrorCode::Stale));
        let called = std::cell::Cell::new(false);
        assert_eq!(
            sink.fence_dispatch(generation, context, || {
                called.set(true);
                Ok(())
            }),
            Err(ErrorCode::Stale)
        );
        assert!(!called.get());
        Ok(())
    }

    #[tokio::test]
    async fn combined_document_retirement_wakes_both_owners() -> Result<(), ErrorCode> {
        use std::sync::atomic::AtomicUsize;
        use std::task::{Wake, Waker};
        struct Counter(AtomicUsize);
        impl Wake for Counter {
            fn wake(self: Arc<Self>) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }

        let epoch = DocumentEpoch::default();
        let counter = Arc::new(Counter(AtomicUsize::new(0)));
        let waker = Waker::from(counter.clone());
        for expected_retirement in [true, false] {
            let before = epoch.current();
            epoch.register_output_cancel_waker(&waker);
            let first = epoch.0.revoked.notified();
            let second = epoch.0.revoked.notified();
            let previous_wakes = counter.0.load(Ordering::Relaxed);
            if expected_retirement {
                assert_eq!(epoch.retire_if_current(before), Ok(before + 1));
            } else {
                assert_eq!(epoch.try_advance(), Some(before + 1));
            }
            assert_eq!(epoch.current(), before + 1);
            assert_eq!(counter.0.load(Ordering::Relaxed), previous_wakes + 1);
            tokio::time::timeout(std::time::Duration::from_secs(1), async {
                tokio::join!(first, second);
            })
            .await
            .map_err(|_| ErrorCode::Deadline)?;
            epoch.register_output_cancel_waker(&waker);
            let mut stale_notification = std::pin::pin!(epoch.0.revoked.notified());
            let mut cx = std::task::Context::from_waker(Waker::noop());
            assert_eq!(epoch.retire_if_current(before), Err(ErrorCode::Stale));
            assert_eq!(epoch.current(), before + 1);
            assert_eq!(counter.0.load(Ordering::Relaxed), previous_wakes + 1);
            assert!(std::future::Future::poll(stale_notification.as_mut(), &mut cx).is_pending());
        }
        Ok(())
    }

    #[test]
    fn document_epoch_exhaustion_never_wraps() {
        let epoch = DocumentEpoch(Arc::new(DocumentEpochState {
            value: AtomicU64::new(u64::MAX - 2),
            ..DocumentEpochState::default()
        }));
        assert_eq!(epoch.try_advance(), Some(u64::MAX - 1));
        assert_eq!(epoch.try_advance(), None);
        assert_eq!(epoch.advance(), u64::MAX);
        assert!(!epoch.accepts(Some(u64::MAX)));
        assert!(!epoch.accepts(Some(0)));
        assert!(!epoch.accepts(None));
    }

    #[tokio::test]
    async fn queued_old_page_is_discarded_after_source_invalidation() {
        let (sink, mut rx) = EventSink::bounded(8, || {});
        let epoch = sink.document_epoch();
        let old = epoch.current();
        assert!(sink.send_scoped(AccessibilityEvent::PagePartsLoaded(Vec::new()), Some(old)));
        let focus = AccessibilityEvent::Focus(FocusEvent::new(Role::Edit));
        assert!(sink.send(focus.clone()));
        let new = epoch.advance();
        assert!(sink.send_scoped(AccessibilityEvent::PagePartsLoaded(Vec::new()), Some(old)));
        assert!(sink.send_scoped(AccessibilityEvent::PagePartsLoaded(Vec::new()), Some(new)));
        assert_eq!(rx.recv().await, Some(focus));
        let item = rx.recv_scoped().await;
        assert!(item.is_some_and(|item| item.scope == Some(new)));
        assert_eq!(rx.len(), 0);
    }

    #[tokio::test]
    async fn a_mouse_storm_reserves_space_for_focus() {
        let faults = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let observed = faults.clone();
        let (sink, mut rx) = EventSink::bounded(8, move || {
            observed.fetch_add(1, Ordering::SeqCst);
        });
        for _ in 0..10_000 {
            assert!(sink.send(AccessibilityEvent::MouseMoved { x: 10, y: 20 }));
        }
        assert_eq!(rx.len(), 7);
        let focus = AccessibilityEvent::Focus(FocusEvent::new(Role::Edit));
        assert!(sink.send(focus.clone()));
        for _ in 0..7 {
            assert!(matches!(
                rx.recv().await,
                Some(AccessibilityEvent::MouseMoved { .. })
            ));
        }
        assert_eq!(rx.recv().await, Some(focus));
        assert_eq!(faults.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn native_worker_fault_closes_ingress_once() {
        let faults = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let observed = faults.clone();
        let (sink, rx) = EventSink::bounded(2, move || {
            observed.fetch_add(1, Ordering::SeqCst);
        });
        sink.fault("synthetic worker");
        sink.fault("duplicate fault");
        assert!(sink.is_closed());
        assert!(!sink.send(AccessibilityEvent::Focus(FocusEvent::new(Role::Edit))));
        assert_eq!(faults.load(Ordering::SeqCst), 1);
        assert_eq!(rx.len(), 0);
    }

    #[tokio::test]
    async fn a_saturated_stream_faults_once_without_waiting_or_displacing_events() {
        let faults = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = faults.clone();
        let (sink, mut rx) = EventSink::bounded(2, move || {
            count.fetch_add(1, Ordering::SeqCst);
        });
        let first = AccessibilityEvent::Focus(FocusEvent::new(Role::Edit).with_name("first"));
        let second = AccessibilityEvent::Focus(FocusEvent::new(Role::Edit).with_name("second"));
        assert!(sink.send(first.clone()));
        assert!(sink.send(second.clone()));
        for _ in 0..10_000 {
            assert!(!sink.send(second.clone()));
        }
        assert!(sink.is_closed());
        assert_eq!(faults.load(Ordering::SeqCst), 1);
        assert_eq!(rx.recv().await, Some(first));
        assert_eq!(rx.recv().await, Some(second));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn synthetic_paused_consumer_queue_comparison() {
        let event = AccessibilityEvent::Focus(FocusEvent::new(Role::Edit).with_name("synthetic"));
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let legacy = EventSink::new(tx);
        let (bounded, bounded_rx) = EventSink::bounded(256, || {});
        let measure = |sink: &EventSink| {
            let mut samples = Vec::with_capacity(10_000);
            let mut accepted = 0;
            for _ in 0..10_000 {
                let started = std::time::Instant::now();
                accepted += usize::from(sink.send(event.clone()));
                samples.push(started.elapsed().as_nanos());
            }
            samples.sort_unstable();
            let percentile = |p: usize| samples.get(p * 100 - 1).copied().unwrap_or_default();
            (accepted, percentile(50), percentile(95), percentile(99))
        };
        let before = measure(&legacy);
        let after = measure(&bounded);
        println!(
            "legacy accepted={} queue={} enqueue_ns_p50_p95_p99={:?}",
            before.0,
            rx.len(),
            (before.1, before.2, before.3)
        );
        println!(
            "bounded accepted={} queue={} enqueue_ns_p50_p95_p99={:?}",
            after.0,
            bounded_rx.len(),
            (after.1, after.2, after.3)
        );
        assert_eq!(rx.len(), 10_000);
        assert_eq!(bounded_rx.len(), 256);
        assert_eq!(after.0, 256);
        assert!(bounded.is_closed());
    }

    /// Fixed-size histogram: the soak itself must not retain a sample per event.
    #[derive(Default)]
    struct LatencyHistogram {
        buckets: [u64; 32],
        count: u64,
    }

    impl LatencyHistogram {
        fn record(&mut self, elapsed: std::time::Duration) {
            let micros = u32::try_from(elapsed.as_micros()).unwrap_or(u32::MAX);
            let bucket = (u32::BITS - micros.leading_zeros()).saturating_sub(1);
            if let Some(count) = self.buckets.get_mut(bucket as usize) {
                *count += 1;
                self.count += 1;
            }
        }

        fn upper_percentile_us(&self, percentile: u64) -> u64 {
            let rank = (self.count * percentile).div_ceil(100);
            let mut cumulative = 0;
            for (index, count) in self.buckets.iter().enumerate() {
                cumulative += count;
                if cumulative >= rank {
                    return (1_u64 << (index + 1)) - 1;
                }
            }
            0
        }
    }

    /// Mixed load with a paced consumer. Each round saturates the mouse budget
    /// and preserves 16 ordered essential events. Check identities, not just
    /// counts, across repeated queue drains and source transitions.
    async fn mixed_ingress_soak(round_limit: u64, duration: std::time::Duration) {
        use std::time::{Duration, Instant};
        const CAPACITY: usize = 256;
        const FOCUS_PER_ROUND: u64 = 16;
        const MOUSE_PER_ROUND: i32 = 320;
        let faults = Arc::new(AtomicU64::new(0));
        let count = faults.clone();
        let (sink, mut rx) = EventSink::bounded(CAPACITY, move || {
            count.fetch_add(1, Ordering::SeqCst);
        });
        let started = Instant::now();
        let mut latency = LatencyHistogram::default();
        let mut rounds = 0;
        let mut mouse_received = 0_u64;
        let mut max_depth = 0;
        while rounds < round_limit && (duration.is_zero() || started.elapsed() < duration) {
            for x in 0..MOUSE_PER_ROUND {
                assert!(sink.send(AccessibilityEvent::MouseMoved { x, y: 1 }));
            }
            let old = sink.document_epoch().current();
            assert!(sink.send_scoped(AccessibilityEvent::PagePartsLoaded(Vec::new()), Some(old)));
            let new = sink.document_epoch().advance();
            for sequence in 0..FOCUS_PER_ROUND {
                let name = format!("{rounds}:{sequence}");
                assert!(sink.send(AccessibilityEvent::Focus(
                    FocusEvent::new(Role::Edit).with_name(&name)
                )));
            }
            assert!(sink.send_scoped(AccessibilityEvent::PagePartsLoaded(Vec::new()), Some(new)));
            max_depth = max_depth.max(rx.len());
            let mut delivered = 0;
            loop {
                let next = tokio::time::timeout(Duration::from_secs(1), rx.recv_scoped()).await;
                assert!(next.is_ok(), "consumer stalled");
                assert!(matches!(next, Ok(Some(_))), "stream closed");
                let Ok(Some(item)) = next else {
                    return;
                };
                match item.event {
                    AccessibilityEvent::MouseMoved { .. } => mouse_received += 1,
                    AccessibilityEvent::Focus(focus) => {
                        assert_eq!(
                            focus.name.as_deref(),
                            Some(format!("{rounds}:{delivered}").as_str())
                        );
                        delivered += 1;
                        latency.record(item.queued_at.elapsed());
                    }
                    AccessibilityEvent::PagePartsLoaded(_) => {
                        assert_eq!(item.scope, Some(new));
                        assert_eq!(delivered, FOCUS_PER_ROUND);
                        break;
                    }
                    other => assert_eq!(
                        other,
                        AccessibilityEvent::PagePartsLoaded(Vec::new()),
                        "unexpected event"
                    ),
                }
            }
            assert_eq!(rx.len(), 0);
            assert_eq!(sink.ingress_bytes().map(|v| v.0), Some(0));
            assert!(!sink.is_closed());
            rounds += 1;
            if !duration.is_zero() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
        assert!(rounds > 0);
        assert_eq!(latency.count, rounds * FOCUS_PER_ROUND);
        assert_eq!(faults.load(Ordering::SeqCst), 0);
        assert_eq!(
            max_depth,
            CAPACITY - CAPACITY / 8 + FOCUS_PER_ROUND as usize + 2
        );
        assert_eq!(mouse_received, rounds * (CAPACITY - CAPACITY / 8) as u64);
        let attempted_mouse = rounds * MOUSE_PER_ROUND as u64;
        println!(
            "mixed ingress: elapsed={:?} rounds={} critical={} mouse_delivered={} mouse_shed={} max_depth={} retained_bytes_peak={} stale_pages_discarded={} current_pages_delivered={} queue_wait_us_upper_p50/p95/p99={}/{}/{}",
            started.elapsed(), rounds, latency.count, mouse_received, attempted_mouse - mouse_received,
            max_depth, sink.ingress_bytes().map_or(0, |v| v.1), rounds, rounds, latency.upper_percentile_us(50), latency.upper_percentile_us(95),
            latency.upper_percentile_us(99)
        );
    }

    #[tokio::test]
    async fn mixed_ingress_preserves_critical_order_and_rejects_stale_pages() {
        mixed_ingress_soak(1000, std::time::Duration::ZERO).await;
    }

    #[tokio::test]
    #[ignore = "30-minute controlled synthetic ingress soak"]
    async fn mixed_ingress_thirty_minute_soak() {
        mixed_ingress_soak(u64::MAX, std::time::Duration::from_secs(1800)).await;
    }

    #[tokio::test]
    async fn test_mock_event_listener_lifecycle() {
        let mut listener = MockEventSource::new();
        assert!(!listener.is_active());

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        assert!(listener.start(EventSink::new(tx)).is_ok(), "Start listener");
        assert!(listener.is_active());

        // Inject focus event
        let ev = AccessibilityEvent::Focus(FocusEvent::new(Role::Edit).with_name("Test Input"));
        assert!(listener.inject_event(ev.clone()).is_ok(), "Inject event");

        let received = rx.recv().await;
        assert_eq!(received, Some(ev));

        assert!(listener.stop().is_ok(), "Stop listener");
        assert!(!listener.is_active());
    }
}

#[cfg(any(test, feature = "native-refetch-qualification"))]
pub(crate) mod qualification;
