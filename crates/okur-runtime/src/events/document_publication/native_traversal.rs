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
pub(super) const DRAINED_COMPLETE: usize = 3;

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

struct TraversalRegistration {
    state: Arc<TransferState>,
    final_ack: bool,
}

impl Drop for TraversalRegistration {
    fn drop(&mut self) {
        // A drained owner cannot restart its original traversal.
        self.state.native_traversal.store(
            if self.final_ack {
                DRAINED_COMPLETE
            } else {
                DRAINED
            },
            Ordering::Release,
        );
        self.state._lease.0.document_wake.notify_waiters();
    }
}

/// Private-construction, exact accepted page instance. Borrowed from the
/// original retained page; no extra allocation, clone or refresh of authority.
pub struct AcceptedTraversalPage {
    state: Arc<TransferState>,
    header: DocumentPageHeader,
    serial: usize,
}
impl AcceptedTraversalPage {
    pub(super) fn new(
        state: Arc<TransferState>,
        header: DocumentPageHeader,
        serial: usize,
    ) -> Self {
        Self {
            state,
            header,
            serial,
        }
    }
    pub fn header(&self) -> DocumentPageHeader {
        self.header
    }
}

/// Native-owner implementation of local cursor/frame retirement ONLY.
/// No provider query, new handle acquisition, output/action or retry of
/// native work is authorized by this callback. Native release remains
/// charged, synchronous and owner-thread local. Rust cannot prove an
/// implementation obeys this boundary: native adapter review is required.
pub trait NativeTraversalCommit {
    fn commit_accepted(&mut self, header: &DocumentPageHeader) -> Result<(), Rejection>;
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
    order: DocumentPageOrder,
    pending_serial: Option<usize>,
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
        if self.order.next_page() != Some((Sequence::FIRST, None)) {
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
            registration: TraversalRegistration {
                state: self.state.clone(),
                final_ack: false,
            },
        })
    }
}

impl DocumentNativeTraversalPermit {
    pub fn allowance(&self) -> DocumentTraversalAllowance {
        self.allowance
    }

    pub fn key(&self) -> DocumentTransferKey {
        self.registration.state.key
    }

    pub fn validate(&self) -> Result<(), Rejection> {
        self.registration.state.validate(&self.sink)
    }

    pub fn validate_page(&self, credit: &DocumentCredit) -> Result<(), Rejection> {
        if !Arc::ptr_eq(&self.registration.state, &credit.worker.0) {
            return Err(Rejection::Stale);
        }
        self.validate()?;
        credit.validate()
    }

    pub fn terminal(&self) -> Option<DocumentTerminal> {
        self.registration.state.terminal.get().copied()
    }

    pub async fn revoked(&self) -> DocumentTerminal {
        self.registration.state.wait_revoked(&self.sink).await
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
        if credit.request().sequence != Sequence::FIRST || credit.request().continuation.is_some() {
            return Err(Rejection::Stale);
        }
        let order = DocumentPageOrder::new(self.key());
        let native = create(self.allowance)?;
        let owner = DocumentNativeTraversal {
            native,
            permit: self,
            order,
            pending_serial: Some(credit.serial),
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
        self.permit.validate_page(credit)?;
        let request = credit.request();
        if self.order.next_page() != Some((request.sequence, request.continuation))
            || self
                .pending_serial
                .is_some_and(|serial| serial != credit.serial)
        {
            return Err(Rejection::Stale);
        }
        Ok(())
    }

    /// Borrow mutable native state only under the same transfer's active
    /// page credit. Adapter must validate again after an opaque native call;
    /// validation is not an atomic native-effect or cancellation fence.
    pub fn native_mut<'a>(
        &'a mut self,
        credit: &'a DocumentCredit,
    ) -> Result<&'a mut T, Rejection> {
        self.validate_page(credit)?;
        self.pending_serial = Some(credit.serial);
        Ok(&mut self.native)
    }

    pub fn terminal(&self) -> Option<DocumentTerminal> {
        self.permit.terminal()
    }

    pub async fn revoked(&self) -> DocumentTerminal {
        self.permit.revoked().await
    }
}

impl<T: NativeTraversalCommit> DocumentNativeTraversal<T> {
    /// Advance the local cursor only for the exact acquired-and-admitted
    /// page, including a final page with no following credit. Lifecycle
    /// contention before retirement is retryable; once native retirement
    /// starts, a failure poisons the transfer rather than replaying it.
    pub fn acknowledge_accepted(
        &mut self,
        receipt: &AcceptedTraversalPage,
    ) -> Result<(), Rejection> {
        self.permit.validate()?;
        if !Arc::ptr_eq(&receipt.state, &self.permit.registration.state)
            || self.pending_serial != Some(receipt.serial)
        {
            return Err(Rejection::Stale);
        }
        self.order.validate(&receipt.header)?;
        // No lifecycle/engine lock held across native Release.
        if let Err(reason) = self.native.commit_accepted(&receipt.header) {
            self.permit
                .registration
                .state
                .terminate(DocumentTerminal::Failed(ErrorCode::Fault));
            return Err(reason);
        }
        self.order.accepted(&receipt.header)?;
        self.pending_serial = None;
        self.permit.registration.final_ack = self.order.declared_end();
        // Success is local retirement only. A subsequent acquisition must
        // validate its original page credit again even if retirement raced
        // cancellation. Native end observation remains independent.
        Ok(())
    }
}
