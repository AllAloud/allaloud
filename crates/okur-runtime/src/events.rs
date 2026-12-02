//! A system's accessibility events: the focus, menus, text and values, as the engine takes them.

use crate::RuntimeError;
use okur_core::event::AccessibilityEvent;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc::UnboundedSender;

/// Where a system's events go, in order: the runtime's event loop.
#[derive(Clone)]
pub struct EventSink {
    sender: EventSender,
}

#[derive(Clone)]
enum EventSender {
    Unbounded(UnboundedSender<AccessibilityEvent>),
    Bounded {
        sender: tokio::sync::mpsc::Sender<AccessibilityEvent>,
        failed: Arc<AtomicBool>,
        on_overflow: Arc<dyn Fn() + Send + Sync>,
    },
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
        }
    }

    /// Nonblocking, bounded ingress. A full queue is a runtime fault, not permission
    /// to silently lose a focus, UI response or document event. The host's fault
    /// callback must disable interception and request shutdown without taking the engine.
    pub(crate) fn bounded(
        capacity: usize,
        on_overflow: impl Fn() + Send + Sync + 'static,
    ) -> (Self, tokio::sync::mpsc::Receiver<AccessibilityEvent>) {
        let (sender, receiver) = tokio::sync::mpsc::channel(capacity);
        (
            Self {
                sender: EventSender::Bounded {
                    sender,
                    failed: Arc::new(AtomicBool::new(false)),
                    on_overflow: Arc::new(on_overflow),
                },
            },
            receiver,
        )
    }

    /// Passes an event on without blocking its producer. False if the receiver
    /// has gone or the bounded stream has faulted.
    pub fn send(&self, event: AccessibilityEvent) -> bool {
        match &self.sender {
            EventSender::Unbounded(sender) => sender.send(event).is_ok(),
            EventSender::Bounded {
                sender,
                failed,
                on_overflow,
            } => {
                if failed.load(Ordering::Acquire) {
                    return false;
                }
                match sender.try_send(event) {
                    Ok(()) => {
                        tracing::trace!(
                            depth = sender.max_capacity() - sender.capacity(),
                            "runtime event queue"
                        );
                        true
                    }
                    Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => false,
                    Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {
                        if !failed.swap(true, Ordering::AcqRel) {
                            tracing::error!(
                                capacity = sender.max_capacity(),
                                "runtime event queue exhausted; stopping reader"
                            );
                            on_overflow();
                        }
                        false
                    }
                }
            }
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
