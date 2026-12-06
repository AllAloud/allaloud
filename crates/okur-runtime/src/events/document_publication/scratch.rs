//! D0-authorized subordinate scratch ownership proposal for the existing
//! native transport. One original cache reservation, no independent ledger.
//! The backing allocation (including clones/slices in the native dependency)
//! holds the returned Arc lease until actual local drain. This is not remote
//! provider cancellation or permission to recover a retired connection.
use super::*;

const ALLOCATION_OVERHEAD: usize = 32;
// The closed bit and used bytes are ONE atomic state. The existing 32 MiB
// budget fits even on 32-bit targets. A parent close and child reservation
// now have a single linearization order without a blocking lock.
const CLOSED: usize = 1usize << (usize::BITS - 1);
const USED_MASK: usize = CLOSED - 1;

pub(super) struct ScratchOwner {
    direct: Option<CacheLease>,
    shared: Option<Arc<ScratchBacking>>,
}
impl ScratchOwner {
    pub(super) fn new(lease: CacheLease) -> Self {
        Self {
            direct: Some(lease),
            shared: None,
        }
    }

    /// Direct header/decode users cannot also spend a converted pool.
    pub(super) fn direct_bytes(&self) -> usize {
        self.direct.as_ref().map_or(0, |lease| lease.bytes)
    }
}
impl Drop for ScratchOwner {
    fn drop(&mut self) {
        if let Some(shared) = &self.shared {
            shared.state.fetch_or(CLOSED, Ordering::AcqRel);
            shared.closed.notify_waiters();
        }
        // The original cache charge belongs to the shared backing until
        // every pool and allocation owner has actually drained.
    }
}

struct ScratchBacking {
    state: AtomicUsize,
    closed: tokio::sync::Notify,
    usable: usize,
    sink: EventSink,
    // Drop the cache charge before releasing the worker's last active
    // registration. No new acquisition may race a still-owned native backing.
    _lease: CacheLease,
    worker: Arc<WorkerLease>,
}

impl ScratchBacking {
    fn is_closed(&self) -> bool {
        self.state.load(Ordering::Acquire) & CLOSED != 0
    }

    fn reserve(&self, charged: usize) -> Result<(), Rejection> {
        self.state
            .try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                if old & CLOSED != 0 {
                    return None;
                }
                old.checked_add(charged).filter(|next| *next <= self.usable)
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

    fn validate(&self) -> Result<(), Rejection> {
        if self.is_closed() {
            return Err(Rejection::Stale);
        }
        self.worker.0.validate(&self.sink)
    }
}

/// A handle to the original credit's finite scratch allowance. Cloning a
/// handle creates no new allowance. Native transport owners must separately
/// account for their own handle/wrapper/queue allocations, and must drop all
/// pool handles on retirement. The pool itself keeps original scratch charged.
#[derive(Clone)]
pub struct DocumentScratchPool {
    backing: Arc<ScratchBacking>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DocumentScratchEnd {
    ParentReleased,
    Terminal(DocumentTerminal),
}

/// A backing-store lease. The native owner attaches this Arc to the final
/// allocation owner, not just a transient Message wrapper. Actual payload
/// and wrapper allocations must fit the requested bytes. Cloning/slicing a
/// native backing must clone the Arc, never reserve again for the same data.
pub struct DocumentScratchLease {
    backing: Arc<ScratchBacking>,
    charged: usize,
    payload: usize,
}

fn arc_charge<T>() -> usize {
    std::mem::size_of::<T>() + 2 * std::mem::size_of::<usize>() + ALLOCATION_OVERHEAD
}

impl DocumentCredit {
    /// Convert the original direct scratch reservation into a shared pool.
    /// Pool and child Arc metadata consume that SAME reserved allowance.
    /// Once converted, do not separately spend the original scratch size.
    /// No native work, lock wait, new global reservation or identity renewal.
    pub fn scratch_pool(&mut self) -> Result<DocumentScratchPool, Rejection> {
        self.validate()?;
        if let Some(backing) = &self._scratch.shared {
            return Ok(DocumentScratchPool {
                backing: backing.clone(),
            });
        }
        let direct = self
            ._scratch
            .direct
            .as_ref()
            .ok_or(Rejection::InvalidChunk)?;
        let usable = direct
            .bytes
            .checked_sub(arc_charge::<ScratchBacking>())
            .filter(|bytes| *bytes >= arc_charge::<DocumentScratchLease>() && *bytes <= USED_MASK)
            .ok_or(Rejection::InvalidChunk)?;
        let lease = self._scratch.direct.take().ok_or(Rejection::InvalidChunk)?;
        let backing = Arc::new(ScratchBacking {
            state: AtomicUsize::new(0),
            closed: tokio::sync::Notify::new(),
            usable,
            sink: self.sink.clone(),
            _lease: lease,
            worker: self.worker.clone(),
        });
        self._scratch.shared = Some(backing.clone());
        Ok(DocumentScratchPool { backing })
    }
}

impl DocumentScratchPool {
    /// Charged child allocation bytes (including lease metadata), and the
    /// usable original scratch capacity after pool metadata. Diagnostic only.
    pub fn usage(&self) -> (usize, usize) {
        (
            self.backing.state.load(Ordering::Acquire) & USED_MASK,
            self.backing.usable,
        )
    }

    pub fn validate(&self) -> Result<(), Rejection> {
        self.backing.validate()
    }

    /// Independent wake even if no backing allocation has drained. Parent
    /// release and transfer revocation are different from native remote drain.
    pub async fn wait_closed(&self) -> DocumentScratchEnd {
        let closed = self.backing.closed.notified();
        if let Some(terminal) = self.backing.worker.0.terminal.get() {
            return DocumentScratchEnd::Terminal(*terminal);
        }
        if self.backing.is_closed() {
            return DocumentScratchEnd::ParentReleased;
        }
        tokio::select! {
            _ = closed => DocumentScratchEnd::ParentReleased,
            terminal = self.backing.worker.0.wait_revoked(&self.backing.sink) =>
                DocumentScratchEnd::Terminal(terminal),
        }
    }

    /// Nonblocking reservation before native receive allocation. Exhaustion
    /// is WouldBlock; it does not create a replacement connection or retry a
    /// consumed native range. The provider layer owns pressure policy.
    pub fn try_reserve(&self, payload: usize) -> Result<Arc<DocumentScratchLease>, Rejection> {
        self.backing.validate()?;
        let charged = payload
            .checked_add(arc_charge::<DocumentScratchLease>())
            .ok_or(Rejection::InvalidChunk)?;
        self.backing.reserve(charged)?;
        let lease = DocumentScratchLease {
            backing: self.backing.clone(),
            charged,
            payload,
        };
        // If parent release or native authority changed after the atomic
        // reservation, Drop returns the exact charge without allocating.
        lease.validate()?;
        Ok(Arc::new(lease))
    }
}

impl DocumentScratchLease {
    pub fn payload_bytes(&self) -> usize {
        self.payload
    }
    pub fn validate(&self) -> Result<(), Rejection> {
        self.backing.validate()
    }
    pub fn terminal(&self) -> Option<DocumentTerminal> {
        self.backing.worker.0.terminal.get().copied()
    }
}
impl Drop for DocumentScratchLease {
    fn drop(&mut self) {
        // The low bits own at least this lease's charge; subtraction never
        // borrows from or clears the closed bit.
        self.backing.state.fetch_sub(self.charged, Ordering::AcqRel);
    }
}
