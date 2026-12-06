//! D0-authorized isolated transport lifetime accounting seam.
//! Connection/control storage spends the existing document cache BEFORE
//! allocation, separately from per-page acquisition and traversal. No new
//! native request authority, scheduler, transport or global budget.
use super::*;
use crate::live_state::{SourceOrder, MAX_ACTIVE_PROVIDERS};

const CLOSED: usize = 1usize << (usize::BITS - 1);
const USED_MASK: usize = CLOSED - 1;
const OVERHEAD: usize = 32;

fn arc_charge<T>() -> usize {
    std::mem::size_of::<T>() + 2 * std::mem::size_of::<usize>() + OVERHEAD
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeConnectionAllowance {
    storage: usize,
    control: usize,
}
impl NativeConnectionAllowance {
    /// Both capacities include allocation/lease overhead. Control is
    /// permanently partitioned so data/queue pressure cannot spend it.
    /// The owner must reserve its actual teardown/control storage here
    /// BEFORE transport creation, not allocate on a retired source.
    pub fn new(storage: usize, control: usize) -> Result<Self, Rejection> {
        let minimum = arc_charge::<NativeConnectionLease>();
        if storage < minimum
            || control < minimum
            || storage
                .checked_add(control)
                .and_then(|n| n.checked_add(arc_charge::<ConnectionBacking>()))
                .is_none_or(|n| n > DOCUMENT_CACHE_BYTES)
        {
            return Err(Rejection::InvalidChunk);
        }
        Ok(Self { storage, control })
    }
    pub fn storage(self) -> usize {
        self.storage
    }
    pub fn control(self) -> usize {
        self.control
    }
}

struct ConnectionRegistration(Arc<QueueBudget>);
impl Drop for ConnectionRegistration {
    fn drop(&mut self) {
        self.0
            .document_cache
            .connections
            .fetch_sub(1, Ordering::AcqRel);
        self.0.document_wake.notify_waiters();
    }
}

struct Partition {
    state: AtomicUsize,
    capacity: usize,
}
impl Partition {
    fn new(capacity: usize) -> Self {
        Self {
            state: AtomicUsize::new(0),
            capacity,
        }
    }
    fn close(&self) {
        self.state.fetch_or(CLOSED, Ordering::AcqRel);
    }
    fn used(&self) -> usize {
        self.state.load(Ordering::Acquire) & USED_MASK
    }
    fn reserve(&self, bytes: usize) -> Result<(), Rejection> {
        self.state
            .try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                if old & CLOSED != 0 {
                    return None;
                }
                old.checked_add(bytes).filter(|n| *n <= self.capacity)
            })
            .map(|_| ())
            .map_err(|old| {
                if old & CLOSED != 0 {
                    Rejection::Stale
                } else {
                    Rejection::WouldBlock
                }
            })
    }
}

struct ConnectionBacking {
    sink: EventSink,
    source: SourceRef,
    registration: Arc<SourceOrder>,
    generation: u64,
    epoch: u64,
    retired: AtomicBool,
    wake: tokio::sync::Notify,
    storage: Partition,
    control: Partition,
    // All native backing owners must retain this Arc until their real
    // local release. The charge drops before the outstanding owner count.
    _cache: CacheLease,
    _owner: ConnectionRegistration,
}
impl ConnectionBacking {
    fn retire(&self) {
        if !self.retired.swap(true, Ordering::AcqRel) {
            self.storage.close();
            self.control.close();
            self.wake.notify_waiters();
        }
    }
    fn validate_page(&self, credit: &DocumentCredit) -> Result<(), Rejection> {
        let transfer = &credit.worker.0;
        if !Arc::ptr_eq(&self.sink.live, &credit.sink.live)
            || transfer.key.source != self.source
            || transfer.generation != self.generation
            || transfer.epoch != self.epoch
        {
            return Err(Rejection::Stale);
        }
        self.validate()?;
        credit.validate()
    }

    fn validate(&self) -> Result<(), Rejection> {
        if self.retired.load(Ordering::Acquire)
            || self.sink.is_closed()
            || !self.sink.document.accepts(Some(self.epoch))
        {
            return Err(Rejection::Stale);
        }
        let state = self.sink.live.try_read().map_err(|e| match e {
            std::sync::TryLockError::WouldBlock => Rejection::WouldBlock,
            std::sync::TryLockError::Poisoned(_) => Rejection::Stale,
        })?;
        validate_source(
            &self.sink,
            &state,
            self.source,
            self.generation,
            self.epoch,
            &self.registration,
        )?;
        if self.retired.load(Ordering::Acquire) {
            return Err(Rejection::Stale);
        }
        Ok(())
    }
}

fn validate_source(
    sink: &EventSink,
    state: &LiveState,
    source: SourceRef,
    generation: u64,
    epoch: u64,
    registration: &Arc<SourceOrder>,
) -> Result<(), Rejection> {
    if sink.is_closed()
        || !sink.document.accepts(Some(epoch))
        || state.generation != generation
        || !state.fresh(std::time::Instant::now())
        || !state
            .source(source)
            .is_some_and(|s| Arc::ptr_eq(&s, registration))
    {
        return Err(Rejection::Stale);
    }
    let context = state.context(source.provider).ok_or(Rejection::Stale)?;
    if context.permission != Permission::Granted || context.sensitivity != Sensitivity::Ordinary {
        return Err(Rejection::Protected);
    }
    Ok(())
}

/// Exclusive non-cloneable connection lifetime owner. Reserve first, then
/// construct the transport with the returned pool. Drop/retire stops new
/// reservations but never claims remote drain. The adapter must explicitly
/// attach leases to actual allocation owners, including clones and slices.
pub struct NativeConnectionOwner {
    backing: Arc<ConnectionBacking>,
}
impl Drop for NativeConnectionOwner {
    fn drop(&mut self) {
        self.backing.retire();
    }
}

/// Clones share the same finite original reservation.
#[derive(Clone)]
pub struct NativeConnectionPool {
    backing: Arc<ConnectionBacking>,
}
#[derive(Clone, Copy)]
enum Kind {
    Storage,
    Control,
}

/// Retained by actual native/transport allocation owners until local drain.
pub struct NativeConnectionLease {
    backing: Arc<ConnectionBacking>,
    kind: Kind,
    bytes: usize,
    payload: usize,
}
impl Drop for NativeConnectionLease {
    fn drop(&mut self) {
        self.partition()
            .state
            .fetch_sub(self.bytes, Ordering::AcqRel);
    }
}
impl NativeConnectionLease {
    fn partition(&self) -> &Partition {
        match self.kind {
            Kind::Storage => &self.backing.storage,
            Kind::Control => &self.backing.control,
        }
    }
    pub fn payload_bytes(&self) -> usize {
        self.payload
    }
    pub fn validate(&self) -> Result<(), Rejection> {
        self.backing.validate()
    }
}

impl EventSink {
    /// Isolated C1-bound reservation before connection setup. Only an
    /// existing original provider source is eligible. This does NOT
    /// register a provider or give permission to issue any native call.
    /// Outstanding connection owners use the existing provider ceiling;
    /// no increase in per-page workers or native-request capacity.
    pub fn reserve_native_connection(
        &self,
        source: SourceRef,
        generation: u64,
        epoch: u64,
        allowance: NativeConnectionAllowance,
    ) -> Result<NativeConnectionOwner, Rejection> {
        let EventSender::Bounded { budget, .. } = &self.sender else {
            return Err(Rejection::Unsupported);
        };
        let provider = source.provider.ok_or(Rejection::Stale)?;
        let state = self.live.try_read().map_err(|_| Rejection::WouldBlock)?;
        let registration = state.source(source).ok_or(Rejection::Stale)?;
        validate_source(self, &state, source, generation, epoch, &registration)?;
        budget
            .document_cache
            .connections
            .try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                old.checked_add(1).filter(|n| *n <= MAX_ACTIVE_PROVIDERS)
            })
            .map_err(|_| Rejection::WouldBlock)?;
        let owner = ConnectionRegistration(budget.clone());
        let bytes = allowance
            .storage
            .checked_add(allowance.control)
            .and_then(|n| n.checked_add(arc_charge::<ConnectionBacking>()))
            .ok_or(Rejection::InvalidChunk)?;
        let cache = CacheBudget::reserve(budget, bytes)?;
        // The registration is consumed only after all fallible capacity
        // reservations succeed. Failed pressure does not consume it.
        if !state.claim_connection(provider) {
            return Err(Rejection::Stale);
        }
        let backing = Arc::new(ConnectionBacking {
            sink: self.clone(),
            source,
            registration,
            generation,
            epoch,
            retired: AtomicBool::new(false),
            wake: tokio::sync::Notify::new(),
            storage: Partition::new(allowance.storage),
            control: Partition::new(allowance.control),
            _cache: cache,
            _owner: owner,
        });
        validate_source(
            self,
            &state,
            source,
            generation,
            epoch,
            &backing.registration,
        )?;
        Ok(NativeConnectionOwner { backing })
    }
}
impl NativeConnectionOwner {
    pub fn pool(&self) -> NativeConnectionPool {
        NativeConnectionPool {
            backing: self.backing.clone(),
        }
    }
    pub fn retire(&self) {
        self.backing.retire();
    }
    /// Connection ownership cannot replace the original per-page credit.
    pub fn validate_page(&self, credit: &DocumentCredit) -> Result<(), Rejection> {
        self.backing.validate_page(credit)
    }
    pub fn validate(&self) -> Result<(), Rejection> {
        self.backing.validate()
    }
}
/// Pre-reserved content-free notification for the exact original transfer.
/// A negative event or uncertainty in control delivery can retire it even
/// while live metadata is writer-locked or data/control capacity exhausted.
/// This handle cannot access payloads, acquire resources, or renew authority.
pub struct NativeConnectionRetirement {
    state: Arc<TransferState>,
    _control: Arc<NativeConnectionLease>,
}
impl NativeConnectionRetirement {
    /// Signal loss using the existing terminal fence, independently of the
    /// live-state lock. Call off the native keyboard callback. No native
    /// close/join occurs under this fence; actual backing must drain later.
    pub fn signal_loss(&self) -> bool {
        self._control.backing.retire();
        self.state
            .terminate(DocumentTerminal::Failed(ErrorCode::ProviderLost))
    }
}

impl NativeConnectionPool {
    /// Allocate this fixed-size negative-only capability before native work
    /// and retain it with the original observer until its actual drain.
    /// No allocation or live-state read is needed to signal later.
    pub fn reserve_retirement(
        &self,
        credit: &DocumentCredit,
    ) -> Result<NativeConnectionRetirement, Rejection> {
        self.validate_page(credit)?;
        let control = self.try_reserve_control(std::mem::size_of::<NativeConnectionRetirement>())?;
        self.validate_page(credit)?;
        Ok(NativeConnectionRetirement {
            state: credit.worker.0.clone(),
            _control: control,
        })
    }

    /// Reject a credit from a different runtime, source or original epoch.
    pub fn validate_page(&self, credit: &DocumentCredit) -> Result<(), Rejection> {
        self.backing.validate_page(credit)
    }
    pub fn validate(&self) -> Result<(), Rejection> {
        self.backing.validate()
    }
    /// Original storage and control charge/ceiling pairs, not allocator RSS.
    pub fn usage(&self) -> ((usize, usize), (usize, usize)) {
        (
            (self.backing.storage.used(), self.backing.storage.capacity),
            (self.backing.control.used(), self.backing.control.capacity),
        )
    }
    pub fn try_reserve_storage(
        &self,
        payload: usize,
    ) -> Result<Arc<NativeConnectionLease>, Rejection> {
        self.reserve(Kind::Storage, payload)
    }
    /// Exclusively reserved for bounded transport lifecycle/control.
    /// No content payload may spend this partition.
    pub fn try_reserve_control(
        &self,
        payload: usize,
    ) -> Result<Arc<NativeConnectionLease>, Rejection> {
        self.reserve(Kind::Control, payload)
    }
    fn reserve(&self, kind: Kind, payload: usize) -> Result<Arc<NativeConnectionLease>, Rejection> {
        self.validate()?;
        let bytes = payload
            .checked_add(arc_charge::<NativeConnectionLease>())
            .ok_or(Rejection::InvalidChunk)?;
        let partition = match kind {
            Kind::Storage => &self.backing.storage,
            Kind::Control => &self.backing.control,
        };
        partition.reserve(bytes)?;
        let lease = NativeConnectionLease {
            backing: self.backing.clone(),
            kind,
            bytes,
            payload,
        };
        lease.validate()?;
        Ok(Arc::new(lease))
    }
    /// Independent revocation/retirement, not a drain receipt. No page
    /// credit or queue slot is needed to observe cancellation.
    pub async fn revoked(&self) -> Rejection {
        loop {
            let retired = self.backing.wake.notified();
            let epoch = self.backing.sink.document.0.revoked.notified();
            match self.validate() {
                Ok(()) | Err(Rejection::WouldBlock) => {}
                Err(reason) => {
                    self.backing.retire();
                    return reason;
                }
            }
            tokio::select! {
                _=retired=>{},
                _=epoch=>{},
                _=tokio::time::sleep(HEALTH_LEASE)=>{},
            }
        }
    }
}
