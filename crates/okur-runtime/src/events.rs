//! A system's accessibility events: the focus, menus, text and values, as the engine takes them.

use crate::RuntimeError;
use okur_core::event::AccessibilityEvent;
use okur_core::semantic_contract::{
    Admission, ErrorCode, LiveMetadata, ScopeState, Sensitivity, Sequence, ShedReason,
};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc::UnboundedSender;

/// Where a system's events go, in order: the runtime's event loop.
#[derive(Clone)]
pub struct EventSink {
    sender: EventSender,
    document: DocumentEpoch,
    workers: crate::watchdog::Registry,
    admission_sequence: Arc<AtomicU64>,
}

/// Shared, monotonically advancing source-side document identity. This is
/// separate from replay event types and from the engine's build generation.
#[derive(Clone, Debug, Default)]
pub struct DocumentEpoch(Arc<AtomicU64>);

impl DocumentEpoch {
    pub fn current(&self) -> u64 {
        self.0.load(Ordering::Acquire)
    }

    /// MAX is a retired sentinel, never a valid epoch. Legacy callers retain
    /// their signature; typed callers can explicitly detect exhaustion.
    pub fn try_advance(&self) -> Option<u64> {
        let old = self
            .0
            .try_update(Ordering::AcqRel, Ordering::Acquire, |value| {
                value.checked_add(1)
            })
            .ok()?;
        let next = old + 1;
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
    },
}

/// Versioned live payload. No Debug/Serialize implementation deliberately:
/// diagnostics get structural metadata only. Raw protected/unknown payloads
/// cannot enter the legacy reducer through this adapter.
pub struct LiveEnvelope {
    metadata: LiveMetadata,
    event: AccessibilityEvent,
}

impl LiveEnvelope {
    pub fn new(metadata: LiveMetadata, event: AccessibilityEvent) -> Result<Self, ErrorCode> {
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
        Ok(Self { metadata, event })
    }

    pub fn metadata(&self) -> &LiveMetadata {
        &self.metadata
    }
}

/// Timestamped envelope is private to live runtime; replay/event contracts are unchanged.
pub(crate) struct QueuedEvent {
    pub(crate) event: AccessibilityEvent,
    pub(crate) scope: Option<u64>,
    queued_at: std::time::Instant,
    pub(crate) live_metadata: Option<LiveMetadata>,
}

pub(crate) struct EventReceiver {
    receiver: tokio::sync::mpsc::Receiver<QueuedEvent>,
    document: DocumentEpoch,
}

impl EventReceiver {
    pub(crate) async fn recv_scoped(&mut self) -> Option<QueuedEvent> {
        while let Some(item) = self.receiver.recv().await {
            if !self.document.accepts(item.scope) {
                tracing::debug!("superseded scoped event discarded at ingress");
                continue;
            }
            tracing::debug!(
                event = crate::logging::event_kind(&item.event),
                queue_wait_us = item.queued_at.elapsed().as_micros(),
                depth = self.receiver.len(),
                live = item.live_metadata.is_some(),
                "runtime event dequeued"
            );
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
        Self {
            sender: EventSender::Unbounded(sender),
            document: DocumentEpoch::default(),
            workers: crate::watchdog::Registry::default(),
            admission_sequence: Arc::new(AtomicU64::new(0)),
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
        (
            Self {
                sender: EventSender::Bounded {
                    sender,
                    failed: Arc::new(AtomicBool::new(false)),
                    mouse_shed: Arc::new(AtomicU64::new(0)),
                    on_overflow: Arc::new(on_overflow),
                },
                document: document.clone(),
                workers: crate::watchdog::Registry::default(),
                admission_sequence: Arc::new(AtomicU64::new(0)),
            },
            EventReceiver { receiver, document },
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
        self.admit(event, scope, None)
    }

    /// The native owner supplies a current resolved scope snapshot and, for
    /// page captures, the existing source-side document epoch. Metadata travels
    /// on the original bounded queue. C1 must revalidate semantic scope on
    /// dequeue and implement per-source ordering and byte budgets.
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
        if envelope.metadata.validate(current).is_err() {
            return Admission::Stale;
        }
        self.admit(
            envelope.event,
            legacy_document_epoch,
            Some(envelope.metadata),
        )
    }

    fn admit(
        &self,
        event: AccessibilityEvent,
        scope: Option<u64>,
        live_metadata: Option<LiveMetadata>,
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
            } => {
                if failed.load(Ordering::Acquire) {
                    return Admission::Closed;
                }
                let mouse = matches!(event, AccessibilityEvent::MouseMoved { .. });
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
                let item = QueuedEvent {
                    event,
                    scope,
                    queued_at: std::time::Instant::now(),
                    live_metadata,
                };
                match sender.try_send(item) {
                    Ok(()) => {
                        tracing::trace!(
                            depth = sender.max_capacity() - sender.capacity(),
                            "runtime event queue"
                        );
                        Admission::Accepted(sequence)
                    }
                    Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => Admission::Closed,
                    Err(tokio::sync::mpsc::error::TrySendError::Full(_)) if mouse => {
                        let count = mouse_shed.fetch_add(1, Ordering::Relaxed) + 1;
                        if count.is_power_of_two() {
                            tracing::warn!(count, "low-priority mouse events shed");
                        }
                        Admission::Shed(ShedReason::ReplaceableObservation)
                    }
                    Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {
                        if !failed.swap(true, Ordering::AcqRel) {
                            on_overflow();
                            tracing::error!(
                                capacity = sender.max_capacity(),
                                "runtime event queue exhausted; stopping reader"
                            );
                        }
                        Admission::FullFault
                    }
                }
            }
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
            if sink.is_closed() {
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

    /// Report loss of a required native processing boundary. The live host
    /// releases keyboard interception instead of continuing with missing actions.
    pub fn fault(&self, boundary: &'static str) {
        if let EventSender::Bounded {
            failed,
            on_overflow,
            ..
        } = &self.sender
        {
            if !failed.swap(true, Ordering::AcqRel) {
                on_overflow();
                tracing::error!(boundary, "required native processing boundary failed");
            }
        } else {
            tracing::error!(boundary, "standalone processing boundary failed");
        }
    }

    /// Whether the event loop has gone or ingress has faulted.
    pub fn is_closed(&self) -> bool {
        match &self.sender {
            EventSender::Unbounded(sender) => sender.is_closed(),
            EventSender::Bounded { sender, failed, .. } => {
                sender.is_closed() || failed.load(Ordering::Acquire)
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
                std::hint::black_box(metadata),
                AccessibilityEvent::MouseMoved { x: 1, y: 2 },
            )?;
            std::hint::black_box(envelope);
        }
        println!("C0 runtime envelope_bytes={} queued_event_bytes={} legacy_payload_bytes={} envelope_creation_ns_mean={} iterations={samples}",
            std::mem::size_of::<LiveEnvelope>(), std::mem::size_of::<QueuedEvent>(),
            std::mem::size_of::<AccessibilityEvent>(), started.elapsed().as_nanos() / samples);
        let envelope = LiveEnvelope::new(metadata, event.clone())?;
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
            sink.send_live(LiveEnvelope::new(metadata, event.clone())?, &newer, None),
            Admission::Stale
        );
        assert!(LiveEnvelope::new(
            LiveMetadata {
                sensitivity: Sensitivity::Protected,
                ..metadata
            },
            AccessibilityEvent::ConsoleText("synthetic protected canary".into())
        )
        .is_err());
        let mut focus = FocusEvent::new(Role::Edit).with_value("synthetic protected canary");
        focus.password = true;
        assert!(LiveEnvelope::new(metadata, AccessibilityEvent::Focus(focus)).is_err());
        let (tx, _) = tokio::sync::mpsc::unbounded_channel();
        let legacy = EventSink::new(tx);
        assert_eq!(
            legacy.send_live(LiveEnvelope::new(metadata, event)?, &state, None),
            Admission::Closed
        );
        Ok(())
    }

    #[test]
    fn document_epoch_exhaustion_never_wraps() {
        let epoch = DocumentEpoch(Arc::new(AtomicU64::new(u64::MAX - 2)));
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
            "mixed ingress: elapsed={:?} rounds={} critical={} mouse_delivered={} mouse_shed={} max_depth={} queue_wait_us_upper_p50/p95/p99={}/{}/{}",
            started.elapsed(), rounds, latency.count, mouse_received, attempted_mouse - mouse_received,
            max_depth, latency.upper_percentile_us(50), latency.upper_percentile_us(95),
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
