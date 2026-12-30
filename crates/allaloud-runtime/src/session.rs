//! Bounded, generation-fenced native session and event ingress contracts.
//! Platform-neutral: no OS handles or platform `cfg` gates live here.
use allaloud_core::event::AccessibilityEvent;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::Arc;

/// Default bounded capacity for admitted native events.
pub const DEFAULT_EVENT_CAPACITY: usize = 128;

/// Typed outcome of attempting to admit a native event into a bounded session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IngressOutcome {
    Admitted { generation: u64, causal_seq: u64 },
    StaleGeneration,
    ProtectedRefused,
    QueueFull,
    SessionRetired,
}

/// An admitted native accessibility event carrying its original generation and
/// monotonic causal sequence (so equal-text notifications remain distinct).
#[derive(Clone, Debug, PartialEq)]
pub struct AdmittedEvent {
    pub generation: u64,
    pub document_epoch: u64,
    pub causal_seq: u64,
    pub event: AccessibilityEvent,
}

/// Generation and authority fence shared between native producers and the reader loop.
#[derive(Debug)]
pub struct SessionGate {
    session_id: u64,
    generation: AtomicU64,
    document_epoch: AtomicU64,
    causal_seq: AtomicU64,
    output_epoch: AtomicU64,
    retired: AtomicBool,
    dropped_overflow: AtomicU64,
    rejected_stale: AtomicU64,
    refused_protected: AtomicU64,
}

impl SessionGate {
    pub fn new(session_id: u64) -> Arc<Self> {
        Arc::new(Self {
            session_id,
            generation: AtomicU64::new(1),
            document_epoch: AtomicU64::new(1),
            causal_seq: AtomicU64::new(0),
            output_epoch: AtomicU64::new(1),
            retired: AtomicBool::new(false),
            dropped_overflow: AtomicU64::new(0),
            rejected_stale: AtomicU64::new(0),
            refused_protected: AtomicU64::new(0),
        })
    }

    pub fn session_id(&self) -> u64 {
        self.session_id
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub fn document_epoch(&self) -> u64 {
        self.document_epoch.load(Ordering::Acquire)
    }

    pub fn output_epoch(&self) -> u64 {
        self.output_epoch.load(Ordering::Acquire)
    }

    pub fn is_retired(&self) -> bool {
        self.retired.load(Ordering::Acquire)
    }

    /// Advance the active generation (e.g. on foreground/target/authority change),
    /// invalidating any in-flight native captures stamped with an older generation.
    pub fn advance_generation(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// Advance the document epoch (e.g. on document navigation or reload).
    pub fn advance_document_epoch(&self) -> u64 {
        self.document_epoch.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// Advance the speech output epoch (e.g. on interrupt or stop), retiring
    /// all callbacks and marks from prior output generations.
    pub fn advance_output_epoch(&self) -> u64 {
        self.output_epoch.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// Permanently retire this session gate and invalidate output callbacks.
    pub fn retire(&self) {
        self.retired.store(true, Ordering::Release);
        let _ = self.advance_generation();
        let _ = self.advance_output_epoch();
    }

    /// Returns true iff `callback_epoch` matches the current live output epoch.
    pub fn accept_output_callback(&self, callback_epoch: u64) -> bool {
        !self.is_retired() && callback_epoch == self.output_epoch()
    }

    pub fn dropped_overflow(&self) -> u64 {
        self.dropped_overflow.load(Ordering::Relaxed)
    }

    pub fn rejected_stale(&self) -> u64 {
        self.rejected_stale.load(Ordering::Relaxed)
    }

    pub fn refused_protected(&self) -> u64 {
        self.refused_protected.load(Ordering::Relaxed)
    }

    fn next_causal_seq(&self) -> u64 {
        self.causal_seq.fetch_add(1, Ordering::AcqRel) + 1
    }
}

/// Bounded producer handle for native accessibility events.
#[derive(Clone, Debug)]
pub struct BoundedEventIngress {
    gate: Arc<SessionGate>,
    tx: SyncSender<AdmittedEvent>,
}

/// Bounded consumer handle for the reader session loop.
pub struct BoundedEventReceiver {
    gate: Arc<SessionGate>,
    rx: Receiver<AdmittedEvent>,
}

/// Create a paired bounded event ingress and receiver governed by `gate`.
pub fn bounded_event_channel(
    gate: Arc<SessionGate>,
    capacity: usize,
) -> (BoundedEventIngress, BoundedEventReceiver) {
    let (tx, rx) = sync_channel(capacity.max(1));
    (
        BoundedEventIngress {
            gate: Arc::clone(&gate),
            tx,
        },
        BoundedEventReceiver { gate, rx },
    )
}

fn event_carries_protected_payload(event: &AccessibilityEvent) -> bool {
    match event {
        AccessibilityEvent::Focus(f) => {
            (f.password || f.content_denied) && (f.value.is_some() || f.text.is_some())
        }
        _ => false,
    }
}

impl BoundedEventIngress {
    pub fn gate(&self) -> &Arc<SessionGate> {
        &self.gate
    }

    /// Admit an event captured under `capture_generation` and `doc_epoch`.
    /// Never blocks; rejects retired sessions, stale generations, and
    /// protected events that still carry text/value payloads.
    pub fn admit(
        &self,
        capture_generation: u64,
        doc_epoch: u64,
        event: AccessibilityEvent,
    ) -> IngressOutcome {
        if self.gate.is_retired() {
            return IngressOutcome::SessionRetired;
        }
        if capture_generation != self.gate.generation() {
            self.gate.rejected_stale.fetch_add(1, Ordering::Relaxed);
            return IngressOutcome::StaleGeneration;
        }
        if event_carries_protected_payload(&event) {
            self.gate.refused_protected.fetch_add(1, Ordering::Relaxed);
            return IngressOutcome::ProtectedRefused;
        }
        let causal_seq = self.gate.next_causal_seq();
        let envelope = AdmittedEvent {
            generation: capture_generation,
            document_epoch: doc_epoch,
            causal_seq,
            event,
        };
        match self.tx.try_send(envelope) {
            Ok(()) => IngressOutcome::Admitted {
                generation: capture_generation,
                causal_seq,
            },
            Err(TrySendError::Full(_)) => {
                self.gate.dropped_overflow.fetch_add(1, Ordering::Relaxed);
                IngressOutcome::QueueFull
            }
            Err(TrySendError::Disconnected(_)) => IngressOutcome::SessionRetired,
        }
    }
}

impl BoundedEventReceiver {
    /// Drain the next event that is still valid for the current generation.
    pub fn try_recv_current(&self) -> Option<AdmittedEvent> {
        while let Ok(item) = self.rx.try_recv() {
            if self.gate.is_retired() {
                return None;
            }
            if item.generation == self.gate.generation() {
                return Some(item);
            }
            self.gate.rejected_stale.fetch_add(1, Ordering::Relaxed);
        }
        None
    }
}

/// Content-free latency summary in milliseconds (p50/p95/p99/max).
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

/// Bounded ring of latency samples.
#[derive(Clone, Debug)]
pub struct LatencyRing {
    max: usize,
    values: VecDeque<u64>,
}

impl LatencyRing {
    pub fn new(max: usize) -> Self {
        Self {
            max: max.max(1),
            values: VecDeque::with_capacity(max.min(512)),
        }
    }

    pub fn push(&mut self, ms: u64) {
        if self.values.len() >= self.max {
            self.values.pop_front();
        }
        self.values.push_back(ms);
    }

    pub fn summary(&self) -> LatencySummary {
        let slice: Vec<u64> = self.values.iter().copied().collect();
        LatencySummary::from_samples(&slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use allaloud_core::event::{FocusEvent, Politeness, Role};

    #[test]
    fn generation_fencing_and_causal_sequence_for_equal_text_events() {
        let gate = SessionGate::new(7);
        let (ingress, rx) = bounded_event_channel(Arc::clone(&gate), 4);
        let g1 = gate.generation();
        let d1 = gate.document_epoch();

        // Two equal-text notification events receive distinct monotonic causal_seq IDs.
        let ev = AccessibilityEvent::AppNotification {
            text: "Saved".into(),
            politeness: Politeness::Polite,
            app: None,
        };
        let r1 = ingress.admit(g1, d1, ev.clone());
        let r2 = ingress.admit(g1, d1, ev);
        assert_eq!(
            r1,
            IngressOutcome::Admitted {
                generation: g1,
                causal_seq: 1
            }
        );
        assert_eq!(
            r2,
            IngressOutcome::Admitted {
                generation: g1,
                causal_seq: 2
            }
        );
        let a = rx.try_recv_current();
        let b = rx.try_recv_current();
        assert_eq!(a.map(|x| x.causal_seq), Some(1));
        assert_eq!(b.map(|x| x.causal_seq), Some(2));

        // Stale generation is rejected.
        let g2 = gate.advance_generation();
        assert_eq!(
            ingress.admit(
                g1,
                d1,
                AccessibilityEvent::Focus(FocusEvent::new(Role::Button))
            ),
            IngressOutcome::StaleGeneration
        );
        assert_eq!(gate.rejected_stale(), 1);
        assert!(matches!(
            ingress.admit(
                g2,
                d1,
                AccessibilityEvent::Focus(FocusEvent::new(Role::Button))
            ),
            IngressOutcome::Admitted { generation, .. } if generation == g2
        ));
    }

    #[test]
    fn protected_payload_overflow_and_retirement_are_enforced() {
        let gate = SessionGate::new(9);
        let (ingress, rx) = bounded_event_channel(Arc::clone(&gate), 2);
        let g = gate.generation();
        let d = gate.document_epoch();

        let mut bad = FocusEvent::new(Role::Edit);
        bad.password = true;
        bad.value = Some("leaked".into());
        assert_eq!(
            ingress.admit(g, d, AccessibilityEvent::Focus(bad)),
            IngressOutcome::ProtectedRefused
        );
        assert_eq!(gate.refused_protected(), 1);

        // Bounded capacity drops excess without blocking.
        for _ in 0..2 {
            assert!(matches!(
                ingress.admit(g, d, AccessibilityEvent::Focus(FocusEvent::new(Role::Edit))),
                IngressOutcome::Admitted { .. }
            ));
        }
        assert_eq!(
            ingress.admit(g, d, AccessibilityEvent::Focus(FocusEvent::new(Role::Edit))),
            IngressOutcome::QueueFull
        );
        assert_eq!(gate.dropped_overflow(), 1);

        // Output epoch & retirement invalidate stale callbacks and queued events.
        let oe = gate.output_epoch();
        assert!(gate.accept_output_callback(oe));
        let oe2 = gate.advance_output_epoch();
        assert!(!gate.accept_output_callback(oe));
        assert!(gate.accept_output_callback(oe2));

        gate.retire();
        assert!(!gate.accept_output_callback(oe2));
        assert_eq!(rx.try_recv_current(), None);
        assert_eq!(
            ingress.admit(
                gate.generation(),
                d,
                AccessibilityEvent::Focus(FocusEvent::new(Role::Edit))
            ),
            IngressOutcome::SessionRetired
        );
    }
}
