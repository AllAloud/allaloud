//! Transfer-lifetime native traversal ownership, distinct from a page worker.
//! The original cache ledger accounts for bounded ancestor/identity storage
//! while the provider consumes successive page credits. No native identity,
//! provider call, transport or extra outstanding-work capacity is issued here.
use super::*;
use okur_core::semantic_contract::MAX_LIVE_NATIVE_TOKENS;
use std::{marker::PhantomData, rc::Rc};

pub(super) const UNCLAIMED: usize = 0;
pub(super) const OWNED: usize = 1;
pub(super) const DRAINED: usize = 2;

/// One bounded native-owner storage allocation. The adapter must account
/// for all its frame/identity capacities and separately qualify opaque OS
/// allocations. Page-specific scratch and results require their own credit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DocumentTraversalAllowance {
    bytes: usize,
    handles: usize,
}

impl DocumentTraversalAllowance {
    pub fn new(bytes: usize, handles: usize) -> Result<Self, Rejection> {
        if bytes == 0
            || bytes > DOCUMENT_CACHE_BYTES
            || handles == 0
            || handles > MAX_LIVE_NATIVE_TOKENS
        {
            return Err(Rejection::InvalidChunk);
        }
        Ok(Self { bytes, handles })
    }

    pub fn bytes(self) -> usize {
        self.bytes
    }

    pub fn handles(self) -> usize {
        self.handles
    }
}

struct TraversalRegistration(Arc<TransferState>);

impl Drop for TraversalRegistration {
    fn drop(&mut self) {
        // A transfer cannot restart its traversal at the same continuation.
        // A drained owner requires a fresh original transfer to replace it.
        self.0.native_traversal.store(DRAINED, Ordering::Release);
        self.0._lease.0.document_wake.notify_waiters();
    }
}

/// Non-cloneable, transferable reservation BEFORE native storage is created.
/// The bound owner below is apartment/thread-local. This unbound permit
/// holds no native objects and grants no independent native-call authority.
pub struct DocumentNativeTraversalPermit {
    allowance: DocumentTraversalAllowance,
    sink: EventSink,
    // Native storage must have drained before the permit is released.
    // Drop bytes before marking the exclusive registration drained.
    _cache: CacheLease,
    registration: TraversalRegistration,
}

/// The native owner lives and drains on its owning thread/apartment. The
/// adapter must not detach native frames, clone uncharged native storage,
/// or move releases to deferred work after this wrapper is dropped.
pub struct DocumentNativeTraversal<T> {
    // Rust drops fields in declaration order: native releases precede
    // release of both the cache reservation and traversal registration.
    native: T,
    permit: DocumentNativeTraversalPermit,
    _thread_local: PhantomData<Rc<()>>,
}

impl DocumentTransaction {
    /// Reserve the single traversal owner of this ORIGINAL transfer. This
    /// does not take a page worker slot: retaining ancestors must not stall
    /// progression between accepted pages. Native calls still require the
    /// original per-page credit and its existing worker exclusion.
    pub fn reserve_native_traversal(
        &self,
        allowance: DocumentTraversalAllowance,
    ) -> Result<DocumentNativeTraversalPermit, Rejection> {
        self.state.validate(&self.sink)?;
        if self.declared_end() {
            return Err(Rejection::Stale);
        }
        let bytes = allowance
            .bytes
            .checked_add(std::mem::size_of::<DocumentNativeTraversal<()>>())
            .and_then(|n| n.checked_add(32))
            .filter(|n| *n <= DOCUMENT_CACHE_BYTES)
            .ok_or(Rejection::InvalidChunk)?;
        let cache = CacheBudget::reserve(&self.state._lease.0, bytes)?;
        // Serialize with termination and end confirmation, never hold a
        // lifecycle guard across native construction, traversal or release.
        let _commit = self
            .state
            .commit
            .try_lock()
            .map_err(|_| Rejection::WouldBlock)?;
        self.state.validate(&self.sink)?;
        self.state
            .native_traversal
            .compare_exchange(UNCLAIMED, OWNED, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|old| {
                if old == OWNED {
                    Rejection::WouldBlock
                } else {
                    Rejection::Stale
                }
            })?;
        Ok(DocumentNativeTraversalPermit {
            allowance,
            sink: self.sink.clone(),
            _cache: cache,
            registration: TraversalRegistration(self.state.clone()),
        })
    }
}

impl DocumentNativeTraversalPermit {
    pub fn allowance(&self) -> DocumentTraversalAllowance {
        self.allowance
    }

    pub fn key(&self) -> DocumentTransferKey {
        self.registration.0.key
    }

    pub fn validate(&self) -> Result<(), Rejection> {
        self.registration.0.validate(&self.sink)
    }

    pub fn validate_page(&self, credit: &DocumentCredit) -> Result<(), Rejection> {
        if !Arc::ptr_eq(&self.registration.0, &credit.worker.0) {
            return Err(Rejection::Stale);
        }
        self.validate()?;
        credit.validate()
    }

    pub fn terminal(&self) -> Option<DocumentTerminal> {
        self.registration.0.terminal.get().copied()
    }

    pub async fn revoked(&self) -> DocumentTerminal {
        self.registration.0.wait_revoked(&self.sink).await
    }

    /// Create owned native state only after both original reservations exist.
    /// The factory must honor the pre-reserved capacities; size_of covers
    /// inline storage only, not the capacity of arbitrary heap/OS objects.
    /// A failed factory must drain all partially acquired objects itself.
    pub fn bind<T>(
        self,
        credit: &DocumentCredit,
        create: impl FnOnce(DocumentTraversalAllowance) -> Result<T, Rejection>,
    ) -> Result<DocumentNativeTraversal<T>, Rejection> {
        if std::mem::size_of::<T>() > self.allowance.bytes {
            return Err(Rejection::InvalidChunk);
        }
        self.validate_page(credit)?;
        let native = create(self.allowance)?;
        let owner = DocumentNativeTraversal {
            native,
            permit: self,
            _thread_local: PhantomData,
        };
        // Invalidation during construction still drops native objects first.
        owner.validate_page(credit)?;
        Ok(owner)
    }
}

impl<T> DocumentNativeTraversal<T> {
    pub fn allowance(&self) -> DocumentTraversalAllowance {
        self.permit.allowance()
    }

    pub fn key(&self) -> DocumentTransferKey {
        self.permit.key()
    }

    pub fn validate_page(&self, credit: &DocumentCredit) -> Result<(), Rejection> {
        self.permit.validate_page(credit)
    }

    /// Borrow mutable native state only under the same transfer's active
    /// page credit. Adapter must validate again after an opaque native call;
    /// validation is not an atomic native-effect or cancellation fence.
    pub fn native_mut<'a>(
        &'a mut self,
        credit: &'a DocumentCredit,
    ) -> Result<&'a mut T, Rejection> {
        self.validate_page(credit)?;
        Ok(&mut self.native)
    }

    pub fn terminal(&self) -> Option<DocumentTerminal> {
        self.permit.terminal()
    }

    pub async fn revoked(&self) -> DocumentTerminal {
        self.permit.revoked().await
    }
}
