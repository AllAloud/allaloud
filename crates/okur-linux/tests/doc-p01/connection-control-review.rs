// Proposed control-lifetime adapter for the existing ledger, isolated in the
// temporary exact-pin fixture. Not a shared API, provider grant or second budget.
use super::*;
use crate::live_state::SourceOrder;

const UNCLAIMED: usize = 0;
const OWNED: usize = 1;
const DRAINED: usize = 2;

// A provisional experimental capacity, NOT an established heap bound.
// No change to document cache or per-page scratch ceilings.
pub(super) const CONTROL_BYTES: usize = 128 * 1024;
// Carved OUT OF the provisional existing control reservation. No
// additional ledger charge or borrow from the page allowance.
const SIGNAL_BYTES: usize = 16 * 1024;

struct Registration {
    source: Arc<SourceOrder>,
    // Retains the original transfer slot and metadata across cancellation.
    state: Arc<TransferState>,
}
impl Drop for Registration {
    fn drop(&mut self) {
        self.source
            .fixture_connection_state
            .store(DRAINED, Ordering::Release);
        self.state._lease.0.document_wake.notify_waiters();
    }
}

pub(super) struct ControlLease {
    // Field order: release cache before marking exclusive source drained.
    _cache: CacheLease,
    registration: Registration,
    sink: EventSink,
    construction_claimed: AtomicBool,
    signal_used: AtomicUsize,
}
impl std::fmt::Debug for ControlLease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FixtureConnectionControlLease")
    }
}
impl ControlLease {
    pub(super) fn validate(&self, credit: &DocumentCredit) -> Result<(), Rejection> {
        if !Arc::ptr_eq(&self.registration.state, &credit.worker.0) {
            return Err(Rejection::Stale);
        }
        self.registration.state.validate(&self.sink)?;
        credit.validate()
    }
    /// Exactly one connection construction attempt per original charge.
    /// Clones retain ownership, not a second construction permission.
    /// A failed attempt must drain; it cannot reset the claimed bit.
    pub(super) fn claim_construction(&self, credit: &DocumentCredit) -> Result<(), Rejection> {
        self.validate(credit)?;
        self.construction_claimed
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| Rejection::Stale)?;
        self.validate(credit)
    }
    // Independent fixture event consumer, never on the input callback.
    // Use the existing original transaction commit fence; no new terminal
    // state or competing publication path.
    pub(super) fn revoke_original(&self) {
        self.registration
            .state
            .terminate(DocumentTerminal::Superseded);
    }
    pub(super) fn bytes(&self) -> usize {
        self._cache.bytes
    }
}

// Charge remains attached to the actual native Data backing. This
// reserve covers signal storage even during terminal draining; it is not
// an authority check and cannot authorize a document reply.
pub(super) struct SignalLease {
    control: Arc<ControlLease>,
    charged: usize,
}
impl std::fmt::Debug for SignalLease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FixtureSignalBacking")
    }
}
impl Drop for SignalLease {
    fn drop(&mut self) {
        self.control
            .signal_used
            .fetch_sub(self.charged, Ordering::AcqRel);
    }
}
impl ControlLease {
    pub(super) fn reserve_signal(
        self: &Arc<Self>,
        charge: usize,
    ) -> Result<SignalLease, Rejection> {
        let charged = charge
            .checked_add(std::mem::size_of::<SignalLease>() + 32)
            .ok_or(Rejection::InvalidChunk)?;
        self.signal_used
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |used| {
                used.checked_add(charged)
                    .filter(|next| *next <= SIGNAL_BYTES)
            })
            .map_err(|_| Rejection::WouldBlock)?;
        Ok(SignalLease {
            control: self.clone(),
            charged,
        })
    }
    pub(super) fn signal_usage(&self) -> usize {
        self.signal_used.load(Ordering::Acquire)
    }
}

pub(super) fn reserve_control(t: &DocumentTransaction) -> Result<Arc<ControlLease>, Rejection> {
    t.state.validate(&t.sink)?;
    let live = t.sink.live.try_read().map_err(|_| Rejection::WouldBlock)?;
    validate_locked(
        &t.sink,
        &live,
        t.state.key,
        t.state.generation,
        t.state.epoch,
    )?;
    let source = live.source(t.state.key.source).ok_or(Rejection::Stale)?;
    let bytes = CONTROL_BYTES
        .checked_add(std::mem::size_of::<ControlLease>() + 2 * std::mem::size_of::<usize>() + 32)
        .ok_or(Rejection::InvalidChunk)?;
    let cache = CacheBudget::reserve(&t.state._lease.0, bytes)?;
    let _commit = t
        .state
        .commit
        .try_lock()
        .map_err(|_| Rejection::WouldBlock)?;
    if t.state.terminal.get().is_some() {
        return Err(Rejection::Stale);
    }
    source
        .fixture_connection_state
        .compare_exchange(UNCLAIMED, OWNED, Ordering::AcqRel, Ordering::Acquire)
        .map_err(|old| {
            if old == OWNED {
                Rejection::WouldBlock
            } else {
                Rejection::Stale
            }
        })?;
    Ok(Arc::new(ControlLease {
        _cache: cache,
        registration: Registration {
            source,
            state: t.state.clone(),
        },
        sink: t.sink.clone(),
        construction_claimed: AtomicBool::new(false),
        signal_used: AtomicUsize::new(0),
    }))
}
