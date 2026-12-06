//! D0-authorized subordinate scratch ownership proposal for the existing
//! native transport. One original cache reservation, no independent ledger.
//! The backing allocation (including clones/slices in the native dependency)
//! holds the returned Arc lease until actual local drain. This is not remote
//! provider cancellation or permission to recover a retired connection.
use super::*;

const ALLOCATION_OVERHEAD: usize = 32;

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
            shared.open.store(false, Ordering::Release);
            shared.closed.notify_waiters();
        }
        // The original cache charge belongs to the shared backing until
        // every pool and allocation owner has actually drained.
    }
}

struct ScratchBacking {
    open: AtomicBool,
    closed: tokio::sync::Notify,
    used: AtomicUsize,
    usable: usize,
    sink: EventSink,
    // Drop the cache charge before releasing the worker's last active
    // registration. No new acquisition may race a still-owned native backing.
    _lease: CacheLease,
    worker: Arc<WorkerLease>,
}

impl ScratchBacking {
    fn validate(&self) -> Result<(), Rejection> {
        if !self.open.load(Ordering::Acquire) {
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
            .filter(|bytes| *bytes >= arc_charge::<DocumentScratchLease>())
            .ok_or(Rejection::InvalidChunk)?;
        let lease = self._scratch.direct.take().ok_or(Rejection::InvalidChunk)?;
        let backing = Arc::new(ScratchBacking {
            open: AtomicBool::new(true),
            closed: tokio::sync::Notify::new(),
            used: AtomicUsize::new(0),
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
            self.backing.used.load(Ordering::Acquire),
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
        if !self.backing.open.load(Ordering::Acquire) {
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
        self.backing
            .used
            .try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                old.checked_add(charged)
                    .filter(|next| *next <= self.backing.usable)
            })
            .map_err(|_| Rejection::WouldBlock)?;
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
        self.backing.used.fetch_sub(self.charged, Ordering::AcqRel);
    }
}
