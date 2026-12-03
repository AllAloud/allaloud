//! A system's accessibility events: the focus, menus, text and values, as the engine takes them.

use crate::RuntimeError;
use okur_core::event::AccessibilityEvent;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc::UnboundedSender;

/// Where a system's events go, in order: the runtime's event loop.
#[derive(Clone)]
pub struct EventSink {
    sender: EventSender,
    document: DocumentEpoch,
    workers: crate::watchdog::Registry,
}

/// Shared, monotonically advancing source-side document identity. This is
/// separate from replay event types and from the engine's build generation.
#[derive(Clone, Debug, Default)]
pub struct DocumentEpoch(Arc<AtomicU64>);

impl DocumentEpoch {
    pub fn current(&self) -> u64 {
        self.0.load(Ordering::Acquire)
    }

    pub fn advance(&self) -> u64 {
        self.0.fetch_add(1, Ordering::AcqRel).wrapping_add(1)
    }

    pub fn accepts(&self, scope: Option<u64>) -> bool {
        scope.is_none_or(|epoch| epoch == self.current())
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

/// Timestamped envelope is private to live runtime; replay/event contracts are unchanged.
pub(crate) struct QueuedEvent {
    pub(crate) event: AccessibilityEvent,
    pub(crate) scope: Option<u64>,
    queued_at: std::time::Instant,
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
        if !self.document.accepts(scope) {
            return !self.is_closed();
        }
        match &self.sender {
            EventSender::Unbounded(sender) => sender.send(event).is_ok(),
            EventSender::Bounded {
                sender,
                failed,
                mouse_shed,
                on_overflow,
            } => {
                if failed.load(Ordering::Acquire) {
                    return false;
                }
                // Mouse position is a replaceable observation, not a keyboard
                // command or focus transition. Reserve one eighth of the queue
                // for all other events; no other event class is shed here.
                let mouse = matches!(event, AccessibilityEvent::MouseMoved { .. });
                let reserve = (sender.max_capacity() / 8).max(1);
                if mouse && sender.capacity() <= reserve {
                    if sender.is_closed() {
                        return false;
                    }
                    let count = mouse_shed.fetch_add(1, Ordering::Relaxed) + 1;
                    if count.is_power_of_two() {
                        tracing::warn!(count, "low-priority mouse events shed");
                    }
                    return true;
                }
                let item = QueuedEvent {
                    event,
                    scope,
                    queued_at: std::time::Instant::now(),
                };
                match sender.try_send(item) {
                    Ok(()) => {
                        tracing::trace!(
                            depth = sender.max_capacity() - sender.capacity(),
                            "runtime event queue"
                        );
                        true
                    }
                    Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => false,
                    Err(tokio::sync::mpsc::error::TrySendError::Full(_)) if mouse => {
                        let count = mouse_shed.fetch_add(1, Ordering::Relaxed) + 1;
                        if count.is_power_of_two() {
                            tracing::warn!(count, "low-priority mouse events shed");
                        }
                        true
                    }
                    Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {
                        if !failed.swap(true, Ordering::AcqRel) {
                            // Safety signaling must precede optional diagnostics.
                            on_overflow();
                            tracing::error!(
                                capacity = sender.max_capacity(),
                                "runtime event queue exhausted; stopping reader"
                            );
                        }
                        false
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
