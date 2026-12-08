//! Proposed DOC-P01 credit/transaction seam, not wired to live browse.
//! Bulk acquisition occupies real ingress permits and the existing byte
//! ledger; no independent channel. The document cache ledger covers retained
//! pages, including active workers, across all transfers on the sink.
mod coverage;
mod native_connection;
mod native_traversal;
pub use native_connection::*;
mod reading_binding;
pub use native_traversal::*;
pub use reading_binding::*;
mod scratch;
mod segments;
pub use coverage::*;
pub use scratch::{DocumentScratchEnd, DocumentScratchLease, DocumentScratchPool};
pub use segments::*;

use super::*;
use crate::event_budget::MAX_EVENT_BYTES;
use okur_core::semantic_contract::{
    DocumentAdmissionError as Rejection, DocumentBegin, DocumentContinuation,
    DocumentPageAllowance, DocumentPageHeader, DocumentPageOrder, DocumentSnapshot,
    DocumentTerminal, DocumentTransferKey, Permission, DOCUMENT_CACHE_BYTES, DOCUMENT_PAGE_BYTES,
};
use std::sync::atomic::AtomicUsize;
use tokio::sync::mpsc::OwnedPermit;

// Proposed initial partition, not an increase. Must be stress-qualified.
const CRITICAL_BYTES: usize = 1024 * 1024;
const MAX_TRANSFERS: usize = 8;
const CREDIT_OVERHEAD: usize = std::mem::size_of::<AcquiredDocumentBytes>()
    + std::mem::size_of::<RetainedDocumentBytes>()
    + 32;

#[derive(Default)]
pub(crate) struct CacheBudget {
    bytes: AtomicUsize,
    high_water: AtomicUsize,
    transactions: AtomicUsize,
    builds: AtomicUsize,
    connections: AtomicUsize,
}

impl CacheBudget {
    pub(crate) fn has_transfers(&self) -> bool {
        self.transactions.load(Ordering::Acquire) != 0
    }

    fn reserve(owner: &Arc<QueueBudget>, bytes: usize) -> Result<CacheLease, Rejection> {
        let ledger = &owner.document_cache;
        let old = ledger
            .bytes
            .try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                old.checked_add(bytes)
                    .filter(|next| *next <= DOCUMENT_CACHE_BYTES)
            })
            .map_err(|_| Rejection::WouldBlock)?;
        ledger.high_water.fetch_max(old + bytes, Ordering::Relaxed);
        Ok(CacheLease {
            owner: owner.clone(),
            bytes,
        })
    }

    fn acquire_transfer(owner: &Arc<QueueBudget>) -> Result<TransferLease, Rejection> {
        owner
            .document_cache
            .transactions
            .try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                old.checked_add(1).filter(|next| *next <= MAX_TRANSFERS)
            })
            .map_err(|_| Rejection::WouldBlock)?;
        Ok(TransferLease(owner.clone()))
    }
}

struct CacheLease {
    owner: Arc<QueueBudget>,
    bytes: usize,
}

impl CacheLease {
    // Only release unused reservation, never allocate or transfer ownership.
    fn reduce_to(&mut self, bytes: usize) {
        if let Some(released) = self.bytes.checked_sub(bytes) {
            if released != 0 {
                self.bytes = bytes;
                self.owner
                    .document_cache
                    .bytes
                    .fetch_sub(released, Ordering::AcqRel);
                self.owner.document_wake.notify_waiters();
            }
        }
    }
}

impl Drop for CacheLease {
    fn drop(&mut self) {
        self.owner
            .document_cache
            .bytes
            .fetch_sub(self.bytes, Ordering::AcqRel);
        self.owner.document_wake.notify_one();
    }
}

struct TransferLease(Arc<QueueBudget>);

impl Drop for TransferLease {
    fn drop(&mut self) {
        self.0
            .document_cache
            .transactions
            .fetch_sub(1, Ordering::AcqRel);
        self.0.document_wake.notify_one();
    }
}

/// No source content, native handles or callbacks. Clones keep the transfer
/// registration charged while a worker owns a ticket, even after cancellation.
struct TransferState {
    key: DocumentTransferKey,
    generation: u64,
    epoch: u64,
    terminal: std::sync::OnceLock<DocumentTerminal>,
    commit: Mutex<()>,
    revoked: tokio::sync::Notify,
    worker_active: AtomicBool,
    native_traversal: AtomicUsize,
    acquisition_serial: AtomicUsize,
    publication_created: AtomicBool,
    _lease: TransferLease,
    _metadata: CacheLease,
}

impl TransferState {
    fn terminate(&self, outcome: DocumentTerminal) -> bool {
        if outcome == DocumentTerminal::Complete {
            return false;
        }
        // Never used on the keyboard callback. Commit guards only cover
        // bounded metadata/pointer operations, never acquisition or build.
        let commit = match self.commit.lock() {
            Ok(guard) => guard,
            Err(poison) => poison.into_inner(),
        };
        if self.terminal.set(outcome).is_err() {
            return false;
        }
        drop(commit);
        self.revoked.notify_waiters();
        self._lease.0.document_wake.notify_waiters();
        tracing::debug!(
            source = ?self.key.source, source_sequence = ?self.key.source_sequence,
            transfer = ?self.key.transfer, generation = self.generation, ?outcome,
            "document transaction terminated"
        );
        true
    }

    async fn wait_revoked(&self, sink: &EventSink) -> DocumentTerminal {
        loop {
            // Register both notifications BEFORE checking current authority;
            // Notify::notify_waiters wakes every existing Notified future.
            let terminal = self.revoked.notified();
            let epoch = sink.document.0.revoked.notified();
            if let Some(outcome) = self.terminal.get() {
                return *outcome;
            }
            match self.validate(sink) {
                Err(Rejection::Stale) => {
                    self.terminate(DocumentTerminal::Superseded);
                }
                Err(Rejection::Protected) => {
                    self.terminate(DocumentTerminal::Failed(ErrorCode::Protected));
                }
                _ => {}
            }
            if let Some(outcome) = self.terminal.get() {
                return *outcome;
            }
            // Health lease expiry without an epoch transition is also a
            // revocation. This is not a retry scheduler or a native wait.
            tokio::select! {
                _ = terminal => {},
                _ = epoch => {},
                _ = tokio::time::sleep(HEALTH_LEASE) => {},
            }
        }
    }

    fn validate(&self, sink: &EventSink) -> Result<(), Rejection> {
        if self.terminal.get().is_some()
            || sink.is_closed()
            || !sink.document.accepts(Some(self.epoch))
        {
            return Err(Rejection::Stale);
        }
        let state = sink.live.try_read().map_err(|error| match error {
            std::sync::TryLockError::WouldBlock => Rejection::WouldBlock,
            std::sync::TryLockError::Poisoned(_) => Rejection::Stale,
        })?;
        validate_locked(sink, &state, self.key, self.generation, self.epoch)
    }
}

fn validate_locked(
    sink: &EventSink,
    state: &LiveState,
    key: DocumentTransferKey,
    generation: u64,
    epoch: u64,
) -> Result<(), Rejection> {
    if sink.is_closed()
        || !sink.document.accepts(Some(epoch))
        || state.generation != generation
        || !state.fresh(std::time::Instant::now())
        || state.source(key.source).is_none()
    {
        return Err(Rejection::Stale);
    }
    let context = state.context(key.source.provider).ok_or(Rejection::Stale)?;
    if context.permission != Permission::Granted || context.sensitivity != Sensitivity::Ordinary {
        return Err(Rejection::Protected);
    }
    key.validate(&context.resolved, context.sensitivity)
        .map_err(|_| Rejection::Stale)
}

/// Candidate single-consumer transaction. Does not authorize actions/output.
/// Only one provider call per transaction may remain active; retired workers
/// retain their lease until they really return.
/// Independent revocation handle. Owning it keeps transaction metadata
/// charged, not native content or provider handles.
#[derive(Clone)]
pub struct DocumentCancellation {
    state: Arc<TransferState>,
    sink: EventSink,
}
impl DocumentCancellation {
    pub fn cancel(&self) -> bool {
        self.state.terminate(DocumentTerminal::Cancelled)
    }
    pub async fn revoked(&self) -> DocumentTerminal {
        self.state.wait_revoked(&self.sink).await
    }
}

pub struct DocumentTransaction {
    sink: EventSink,
    state: Arc<TransferState>,
    begin: DocumentBegin,
    order: DocumentPageOrder,
}

impl EventSink {
    /// Proposed D0-reviewed entry point. A separate native owner source is
    /// registered through C1 before Begin; never stamp identity on arrival.
    pub fn begin_document_transfer(
        &self,
        begin: DocumentBegin,
        installed_base: Option<okur_core::semantic_contract::RevisionRef>,
        generation: u64,
        epoch: u64,
    ) -> Result<DocumentTransaction, Rejection> {
        if matches!(begin.snapshot, DocumentSnapshot::Delta { base } if Some(base) != installed_base)
        {
            return Err(Rejection::Stale);
        }
        let EventSender::Bounded { budget, .. } = &self.sender else {
            return Err(Rejection::Unsupported);
        };
        let state = self.live.try_read().map_err(|_| Rejection::WouldBlock)?;
        validate_locked(self, &state, begin.key, generation, epoch)?;
        let source = state.source(begin.key.source).ok_or(Rejection::Stale)?;
        let _publication = source
            .publication
            .try_lock()
            .map_err(|_| Rejection::WouldBlock)?;
        let lease = CacheBudget::acquire_transfer(budget)?;
        let metadata = CacheBudget::reserve(
            budget,
            std::mem::size_of::<TransferState>()
                + std::mem::size_of::<DocumentTransaction>()
                + CREDIT_OVERHEAD
                + std::mem::size_of::<WorkerLease>()
                + 2 * std::mem::size_of::<usize>()
                + 32,
        )?;
        if !source.offer(begin.key.source_sequence) {
            return Err(Rejection::Stale);
        }
        let transfer = Arc::new(TransferState {
            key: begin.key,
            generation,
            epoch,
            terminal: std::sync::OnceLock::new(),
            commit: Mutex::new(()),
            revoked: tokio::sync::Notify::new(),
            worker_active: AtomicBool::new(false),
            native_traversal: AtomicUsize::new(native_traversal::UNCLAIMED),
            acquisition_serial: AtomicUsize::new(0),
            publication_created: AtomicBool::new(false),
            _lease: lease,
            _metadata: metadata,
        });
        Ok(DocumentTransaction {
            sink: self.clone(),
            state: transfer,
            begin,
            order: DocumentPageOrder::new(begin.key),
        })
    }

    /// Current and high-water document cache bytes; same session ledger for
    /// all transactions, not a second ingress limit.
    pub fn document_cache_usage(&self) -> Option<(usize, usize)> {
        let EventSender::Bounded { budget, .. } = &self.sender else {
            return None;
        };
        let ledger = &budget.document_cache;
        Some((
            ledger.bytes.load(Ordering::Acquire),
            ledger.high_water.load(Ordering::Relaxed),
        ))
    }
}

struct WorkerLease(Arc<TransferState>);

impl Drop for WorkerLease {
    fn drop(&mut self) {
        self.0.worker_active.store(false, Ordering::Release);
        self.0._lease.0.document_wake.notify_one();
    }
}

/// Non-cloneable credit; owns a real queue slot and byte reservation before
/// allocation. Dropping an abandoned/stalled worker's credit is the only
/// release; cancellation cannot prematurely recycle that storage.
pub struct DocumentCredit {
    // Drop storage/permit before signaling the next producer.
    _slot: OwnedPermit<QueuedEvent>,
    _ingress: Reservation,
    cache: CacheLease,
    _scratch: scratch::ScratchOwner,
    worker: Arc<WorkerLease>,
    request: DocumentAcquisitionRequest,
    serial: usize,
    sink: EventSink,
}

/// Immutable acquisition request carried by its non-cloneable credit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DocumentAcquisitionRequest {
    pub key: DocumentTransferKey,
    pub sequence: Sequence,
    pub continuation: Option<DocumentContinuation>,
    pub allowance: DocumentPageAllowance,
    /// Reserved against the same cache budget, not an additional allowance.
    pub scratch_bytes: usize,
}

impl DocumentCredit {
    pub fn request(&self) -> DocumentAcquisitionRequest {
        self.request
    }

    pub fn allowance(&self) -> DocumentPageAllowance {
        self.request.allowance
    }

    /// A worker can observe the terminal even after the consumer has dropped.
    pub fn terminal(&self) -> Option<DocumentTerminal> {
        self.worker.0.terminal.get().copied()
    }

    /// Called immediately before native acquisition, and again after return.
    pub fn validate(&self) -> Result<(), Rejection> {
        self.worker.0.validate(&self.sink)
    }

    /// Fixed-size owned staging storage for the compile-checked byte producer.
    /// All bytes, including unused capacity, remain charged. Native providers
    /// must reserve additional real copies/scratch/handles before acquiring.
    pub fn allocate_bytes(self, len: usize) -> Result<AcquiredDocumentBytes, Rejection> {
        self.validate()?;
        if len
            > self
                .request
                .allowance
                .bytes()
                .saturating_sub(CREDIT_OVERHEAD)
        {
            return Err(Rejection::InvalidChunk);
        }
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(len)
            .map_err(|_| Rejection::WouldBlock)?;
        if bytes.capacity()
            > self
                .request
                .allowance
                .bytes()
                .saturating_sub(CREDIT_OVERHEAD)
        {
            return Err(Rejection::InvalidChunk);
        }
        bytes.resize(len, 0);
        Ok(AcquiredDocumentBytes {
            bytes,
            credit: self,
        })
    }
}

pub struct AcquiredDocumentBytes {
    bytes: Vec<u8>,
    credit: DocumentCredit,
}
impl AcquiredDocumentBytes {
    /// Borrow the original credit and its actual reserved destination
    /// together. Native adapters can validate and decode directly into
    /// bounded storage without cloning a credit or making another copy.
    /// Revalidate after the native call before marking initialized length.
    pub fn native_destination(&mut self) -> Result<(&DocumentCredit, &mut [u8]), Rejection> {
        self.validate()?;
        Ok((&self.credit, &mut self.bytes))
    }

    pub fn bytes_mut(&mut self) -> &mut [u8] {
        &mut self.bytes
    }

    /// Mark the actual initialized reply length in already-reserved storage.
    /// The provider must attest this is the complete returned range, not a
    /// clipped logical response. An oversized reply is rejected, never
    /// silently truncated. Unused allocation capacity remains charged.
    pub fn set_reply_len(&mut self, initialized: usize) -> Result<(), Rejection> {
        self.validate()?;
        if initialized > self.bytes.len() {
            return Err(Rejection::InvalidChunk);
        }
        self.bytes.truncate(initialized);
        Ok(())
    }
    pub fn validate(&self) -> Result<(), Rejection> {
        self.credit.validate()
    }

    /// No conversion or copy: native owners must decode bounded native units
    /// into this reserved UTF-8 storage, then prove their original coordinates.
    pub fn text(&self) -> Result<&str, Rejection> {
        self.validate()?;
        std::str::from_utf8(&self.bytes).map_err(|_| Rejection::InvalidChunk)
    }
}

/// Accepted owned payload; ingress slot/bytes released, cache lease moves
/// with the allocation. Borrow-only access prevents uncharged extraction.
/// Not a published VirtualBuffer or completeness proof.
pub struct RetainedDocumentBytes {
    bytes: Vec<u8>,
    traversal_receipt: Option<AcceptedTraversalPage>,
    _cache: CacheLease,
}
impl RetainedDocumentBytes {
    /// Borrow the actual admitted receipt when this transfer opted into
    /// the native traversal owner. Rejected/retry pages cannot mint one.
    pub fn traversal_receipt(&self) -> Option<&AcceptedTraversalPage> {
        self.traversal_receipt.as_ref()
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Retry retains ownership; rejected pages are dropped and cannot publish.
// Keep the acquired lease inline on Retry; boxing it would introduce an
// additional allocation at the exact point where the consumer is blocked.
#[allow(clippy::large_enum_variant)]
pub enum PageAcceptance {
    Accepted(RetainedDocumentBytes),
    Retry(AcquiredDocumentBytes),
    Rejected(Rejection),
}

impl DocumentTransaction {
    /// Isolated cross-crate native refetch qualification only. Uses the
    /// same W1-HOST bounded writer fixture; no duplicate lock implementation,
    /// lock handle, provider call, speech or production authority.
    #[cfg(feature = "native-refetch-qualification")]
    #[doc(hidden)]
    pub fn qualify_refetch_writer(&self, assertion: impl FnOnce()) -> Result<(), &'static str> {
        self.state
            .validate(&self.sink)
            .map_err(|_| "original transaction not current")?;
        super::qualification::with_live_writer(&self.sink, assertion)
    }

    pub fn cancellation(&self) -> DocumentCancellation {
        DocumentCancellation {
            state: self.state.clone(),
            sink: self.sink.clone(),
        }
    }

    pub fn reserve_page(
        &self,
        allowance: DocumentPageAllowance,
    ) -> Result<DocumentCredit, Rejection> {
        self.reserve_page_with_scratch(allowance, 0)
    }

    /// Scratch/copy reservations remain held until the producer truly returns.
    /// An opaque OS allocation is not made safe by this number; the native
    /// adapter must independently bound or classify its actual API.
    pub fn reserve_page_with_scratch(
        &self,
        allowance: DocumentPageAllowance,
        scratch_bytes: usize,
    ) -> Result<DocumentCredit, Rejection> {
        self.state.validate(&self.sink)?;
        if self.terminal().is_some() {
            return Err(Rejection::Stale);
        }
        // A transfer that opted into a traversal owner may not restart
        // forward acquisition after that owner's actual drain. Refetch uses
        // the distinct fresh-query path and does not revive this owner.
        if matches!(
            self.state.native_traversal.load(Ordering::Acquire),
            native_traversal::DRAINED | native_traversal::DRAINED_COMPLETE
        ) {
            return Err(Rejection::Stale);
        }
        let (sequence, continuation) = self.order.next_page().ok_or(Rejection::Stale)?;
        self.reserve_acquisition(allowance, scratch_bytes, sequence, continuation)
    }

    // Shared resource reservation. Refetch wraps this credit privately and
    // never feeds it into the sequential page consumer or reuses a token.
    fn reserve_acquisition(
        &self,
        allowance: DocumentPageAllowance,
        scratch_bytes: usize,
        sequence: Sequence,
        continuation: Option<DocumentContinuation>,
    ) -> Result<DocumentCredit, Rejection> {
        self.state.validate(&self.sink)?;
        if scratch_bytes > DOCUMENT_CACHE_BYTES {
            return Err(Rejection::InvalidChunk);
        }
        if allowance.bytes() < CREDIT_OVERHEAD || allowance.bytes() > DOCUMENT_PAGE_BYTES {
            return Err(Rejection::InvalidChunk);
        }
        let EventSender::Bounded { sender, budget, .. } = &self.sink.sender else {
            return Err(Rejection::Unsupported);
        };
        // Serialize the bounded worker claim with the common end/terminal
        // fence. Never hold this guard across resource reservation or native
        // construction. An end observation samples actual owner drain.
        {
            let _commit = self
                .state
                .commit
                .try_lock()
                .map_err(|_| Rejection::WouldBlock)?;
            if self.terminal().is_some() {
                return Err(Rejection::Stale);
            }
            self.state
                .worker_active
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .map_err(|_| Rejection::WouldBlock)?;
        }
        let worker = WorkerLease(self.state.clone());
        let headroom = (sender.max_capacity() / 8).max(1);
        if sender.capacity() <= headroom {
            return Err(Rejection::WouldBlock);
        }
        let slot = sender
            .clone()
            .try_reserve_owned()
            .map_err(|_| Rejection::WouldBlock)?;
        if sender.capacity() < headroom {
            return Err(Rejection::WouldBlock);
        }
        let ingress = budget
            .reserve_below(allowance.bytes(), MAX_EVENT_BYTES - CRITICAL_BYTES)
            .map_err(|_| Rejection::WouldBlock)?;
        let cache = CacheBudget::reserve(budget, allowance.bytes())?;
        let scratch = CacheBudget::reserve(budget, scratch_bytes)?;
        self.state.validate(&self.sink)?;
        let serial = self
            .state
            .acquisition_serial
            .try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                old.checked_add(1)
            })
            .map_err(|_| Rejection::Stale)?
            + 1;
        Ok(DocumentCredit {
            _slot: slot,
            _ingress: ingress,
            cache,
            _scratch: scratch::ScratchOwner::new(scratch),
            worker: Arc::new(worker),
            serial,
            request: DocumentAcquisitionRequest {
                key: self.state.key,
                sequence,
                continuation,
                allowance,
                scratch_bytes,
            },
            sink: self.sink.clone(),
        })
    }

    /// Shared negative/owner-end fence for both supported publication
    /// modes. Evidence is independently observed by the native owner;
    /// this returns a charged metadata lease, not a Complete transition.
    fn confirm_observed_end(
        &self,
        observation: ClosedProviderEndObservation,
        final_sequence: Sequence,
        nodes: u64,
        raw_bytes: u64,
        receipt_bytes: usize,
    ) -> Result<CacheLease, Rejection> {
        let key = self.state.key;
        if observation.source != key.source {
            return Err(Rejection::Stale);
        }
        if observation.permission != Permission::Granted
            || observation.sensitivity != Sensitivity::Ordinary
        {
            return Err(Rejection::Protected);
        }
        for resolved in [&observation.before, &observation.after] {
            key.validate(resolved, observation.sensitivity)
                .map_err(|_| Rejection::Stale)?;
        }
        if !self.declared_end()
            || !observation.root_exhausted
            || observation.final_sequence != final_sequence
            || observation.observed_nodes != nodes
            || observation.observed_utf8_bytes != raw_bytes
        {
            return Err(Rejection::InvalidChunk);
        }
        let lease = CacheBudget::reserve(&self.state._lease.0, receipt_bytes)?;
        let live = self
            .sink
            .live
            .try_read()
            .map_err(|_| Rejection::WouldBlock)?;
        validate_locked(
            &self.sink,
            &live,
            key,
            self.state.generation,
            self.state.epoch,
        )?;
        let _commit = self
            .state
            .commit
            .try_lock()
            .map_err(|_| Rejection::WouldBlock)?;
        if self.terminal().is_some() {
            return Err(Rejection::Stale);
        }
        if self.state.worker_active.load(Ordering::Acquire) {
            return Err(Rejection::WouldBlock);
        }
        match self.state.native_traversal.load(Ordering::Acquire) {
            native_traversal::OWNED => return Err(Rejection::WouldBlock),
            native_traversal::DRAINED => return Err(Rejection::InvalidChunk),
            _ => {}
        }
        Ok(lease)
    }

    /// Coalesced release wake. Always retry reservation/authority after wake;
    /// cancellation/lease expiry must also be observed by the caller.
    pub async fn credit_released(&self) {
        let credit = self.state._lease.0.document_wake.notified();
        tokio::select! {
            _ = credit => {},
            _ = self.state.wait_revoked(&self.sink) => {},
        }
    }

    /// Admission is separate from publication. On lifecycle-lock contention,
    /// return the original acquired page with every lease intact; never make
    /// a native owner re-read a consumed continuation merely to retry admission.
    pub fn accept_bytes(
        &mut self,
        page: &DocumentPageHeader,
        nodes: usize,
        acquired: AcquiredDocumentBytes,
    ) -> PageAcceptance {
        if self.terminal().is_some() || !Arc::ptr_eq(&self.state, &acquired.credit.worker.0) {
            return PageAcceptance::Rejected(Rejection::Stale);
        }
        let request = acquired.credit.request();
        if page.key != request.key
            || page.sequence != request.sequence
            || page.requested != request.continuation
        {
            return PageAcceptance::Rejected(Rejection::Stale);
        }
        let Ok(state) = self.sink.live.try_read() else {
            return PageAcceptance::Retry(acquired);
        };
        if let Err(reason) = validate_locked(
            &self.sink,
            &state,
            self.state.key,
            self.state.generation,
            self.state.epoch,
        ) {
            return PageAcceptance::Rejected(reason);
        }
        let Some(retained_bytes) = acquired.bytes.capacity().checked_add(CREDIT_OVERHEAD) else {
            return PageAcceptance::Rejected(Rejection::InvalidChunk);
        };
        if !acquired.credit.allowance().accepts(nodes, retained_bytes) {
            return PageAcceptance::Rejected(Rejection::InvalidChunk);
        }
        let Ok(_commit) = self.state.commit.try_lock() else {
            return PageAcceptance::Retry(acquired);
        };
        if self.state.terminal.get().is_some() {
            return PageAcceptance::Rejected(Rejection::Stale);
        }
        if let Err(reason) = self.order.accepted(page) {
            return PageAcceptance::Rejected(reason);
        }
        let traversal_receipt = (self.state.native_traversal.load(Ordering::Acquire)
            == native_traversal::OWNED)
            .then(|| AcceptedTraversalPage::new(self.state.clone(), *page, acquired.credit.serial));
        let AcquiredDocumentBytes { bytes, credit } = acquired;
        let DocumentCredit { cache, .. } = credit;
        PageAcceptance::Accepted(RetainedDocumentBytes {
            bytes,
            traversal_receipt,
            _cache: cache,
        })
    }

    pub fn declared_end(&self) -> bool {
        self.order.declared_end()
    }
    pub fn terminal(&self) -> Option<DocumentTerminal> {
        self.state.terminal.get().copied()
    }

    /// Complete is deliberately not available until verified structural
    /// coverage and the atomic VirtualBuffer installation are implemented.
    pub fn terminate(&mut self, outcome: DocumentTerminal) -> bool {
        self.state.terminate(outcome)
    }
}
impl Drop for DocumentTransaction {
    fn drop(&mut self) {
        self.terminate(DocumentTerminal::Cancelled);
    }
}

#[cfg(test)]
mod tests {
    mod review_tests;
    use super::*;
    use okur_core::semantic_contract::*;

    fn fixture() -> Result<(EventSink, super::super::EventReceiver, LiveContext, u64), ErrorCode> {
        let (sink, rx) = EventSink::bounded(256, || {});
        let scope = Scope {
            session: SessionId::FIRST,
            provider: Some(ProviderInstanceId::FIRST),
            process: Some(ProcessIncarnation::FIRST),
            window: Some(WindowIncarnation::FIRST),
            root: Some(RootIncarnation::FIRST),
            document: Some(DocumentGeneration::FIRST),
            focus: Some(FocusGeneration::FIRST),
        };
        let object = ObjectRef {
            scope: ObjectScope {
                session: scope.session,
                provider: ProviderInstanceId::FIRST,
                process: ProcessIncarnation::FIRST,
                window: WindowIncarnation::FIRST,
                root: scope.root,
                generation: ObjectGeneration::FIRST,
            },
            token: ObjectToken::FIRST,
        };
        let context = LiveContext {
            resolved: ScopeState {
                scope,
                object: Some(object),
                revision: Some(RevisionRef {
                    object,
                    revision: Revision::FIRST,
                }),
                text_revision: None,
            },
            permission: Permission::Granted,
            sensitivity: Sensitivity::Ordinary,
            editable: Fact::Known(false),
            health: ProviderHealth::Healthy,
        };
        let generation = sink.publish_live_contexts(0, &[context])?;
        Ok((sink, rx, context, generation))
    }

    fn begin(
        sink: &EventSink,
        context: LiveContext,
        generation: u64,
        source: SourceId,
    ) -> Result<(DocumentTransaction, DocumentTransferKey), ErrorCode> {
        let scope = context.resolved.scope;
        let key = DocumentTransferKey {
            source: SourceRef {
                session: scope.session,
                provider: scope.provider,
                source,
            },
            scope,
            root: context.resolved.revision.ok_or(ErrorCode::Fault)?,
            transfer: RequestId::FIRST,
            source_sequence: SourceSequence::FIRST,
        };
        sink.register_live_source(generation, key.source)?;
        let transaction = sink
            .begin_document_transfer(
                DocumentBegin {
                    key,
                    snapshot: DocumentSnapshot::Full,
                    known_nodes: None,
                },
                None,
                generation,
                sink.document_epoch().current(),
            )
            .map_err(|_| ErrorCode::Fault)?;
        Ok((transaction, key))
    }

    fn page_allowance() -> Result<DocumentPageAllowance, ErrorCode> {
        DocumentPageAllowance::new(1000, DOCUMENT_PAGE_BYTES)
    }
    fn reserve(t: &DocumentTransaction) -> Result<DocumentCredit, ErrorCode> {
        t.reserve_page(page_allowance()?)
            .map_err(|_| ErrorCode::Fault)
    }
    fn ingress(sink: &EventSink) -> Result<(usize, usize), ErrorCode> {
        let EventSender::Bounded { sender, budget, .. } = &sink.sender else {
            return Err(ErrorCode::Fault);
        };
        Ok((sender.capacity(), budget.usage().0))
    }

    #[test]
    fn credit_partition_stalled_worker_and_critical_headroom() -> Result<(), ErrorCode> {
        let (sink, mut rx, context, generation) = fixture()?;
        let one = SourceId::FIRST;
        let two = one.checked_next().ok_or(ErrorCode::Fault)?;
        let three = two.checked_next().ok_or(ErrorCode::Fault)?;
        let four = three.checked_next().ok_or(ErrorCode::Fault)?;
        let (mut a, _) = begin(&sink, context, generation, one)?;
        let (b, _) = begin(&sink, context, generation, two)?;
        let (c, _) = begin(&sink, context, generation, three)?;
        let (d, _) = begin(&sink, context, generation, four)?;
        let ca = reserve(&a)?;
        let cb = reserve(&b)?;
        let cc = reserve(&c)?;
        assert_eq!(ingress(&sink)?, (253, 3 * DOCUMENT_PAGE_BYTES));
        assert_eq!(
            d.reserve_page(page_allowance()?).err(),
            Some(Rejection::WouldBlock)
        );
        assert_eq!(
            a.reserve_page(page_allowance()?).err(),
            Some(Rejection::WouldBlock)
        );
        let before = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
        assert!(a.terminate(DocumentTerminal::Cancelled));
        assert!(!a.terminate(DocumentTerminal::Superseded));
        drop(a);
        assert_eq!(ca.validate(), Err(Rejection::Stale));
        assert_eq!(ca.terminal(), Some(DocumentTerminal::Cancelled));
        assert_eq!(
            sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
            before
        );
        assert!(sink.send(AccessibilityEvent::PageChanged));
        assert!(!sink.is_closed());
        drop(ca);
        // Critical occupancy counts toward the same ledger. The bulk cap
        // remains conservative until the queued critical event is drained.
        assert_eq!(
            d.reserve_page(page_allowance()?).err(),
            Some(Rejection::WouldBlock)
        );
        assert!(matches!(rx.try_recv(), Ok(AccessibilityEvent::PageChanged)));
        let cd = reserve(&d)?;
        drop((cb, cc, cd, b, c, d));
        assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
        Ok(())
    }

    #[test]
    fn stream_past_cache_limit_without_claiming_completion() -> Result<(), ErrorCode> {
        let (sink, _rx, context, generation) = fixture()?;
        let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
        let mut sequence = Sequence::FIRST;
        let mut requested = None;
        let mut id = ContinuationId::FIRST;
        let mut checksum = 0u64;
        let mut reference = 0u64;
        let mut total = 0usize;
        // Deterministic 100,000 logical records, 40+ MiB of byte payload.
        // This tests the credit carrier, not AOM traversal or buffer semantics.
        for index in 0..100u64 {
            // Renew existing authority; no identity changes.
            assert_eq!(
                sink.publish_live_contexts(generation, &[context])?,
                generation
            );
            let mut acquired = reserve(&t)?
                .allocate_bytes(420_000)
                .map_err(|_| ErrorCode::Fault)?;
            let value = (index % 251) as u8;
            acquired.bytes_mut().fill(value);
            let next = (index < 99).then_some(DocumentContinuation {
                key,
                id,
                native_range: None,
            });
            let header = DocumentPageHeader {
                key,
                sequence,
                requested,
                next,
            };
            let retained = match t.accept_bytes(&header, 1000, acquired) {
                PageAcceptance::Accepted(retained) => retained,
                _ => return Err(ErrorCode::Fault),
            };
            checksum += retained.bytes().iter().map(|b| u64::from(*b)).sum::<u64>();
            reference += u64::from(value) * 420_000;
            total += retained.bytes().len();
            assert_eq!(ingress(&sink)?.1, 0);
            drop(retained);
            sequence = sequence.checked_next().ok_or(ErrorCode::Fault)?;
            id = id.checked_next().ok_or(ErrorCode::Fault)?;
            requested = next;
        }
        assert!(total > DOCUMENT_CACHE_BYTES);
        assert_eq!(checksum, reference);
        assert!(t.declared_end());
        assert_eq!(t.terminal(), None);
        assert!(!t.terminate(DocumentTerminal::Complete));
        assert!(t.terminate(DocumentTerminal::Cancelled));
        drop(t);
        let (current, high) = sink.document_cache_usage().ok_or(ErrorCode::Fault)?;
        assert_eq!(current, 0);
        assert!(high <= DOCUMENT_CACHE_BYTES);
        Ok(())
    }

    #[test]
    fn late_revision_and_busy_admission_do_not_reuse_native_page() -> Result<(), ErrorCode> {
        let (sink, _rx, context, generation) = fixture()?;
        let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
        let acquired = reserve(&t)?
            .allocate_bytes(4096)
            .map_err(|_| ErrorCode::Fault)?;
        let header = DocumentPageHeader {
            key,
            sequence: Sequence::FIRST,
            requested: None,
            next: None,
        };
        let guard = sink.live.write().map_err(|_| ErrorCode::Fault)?;
        let acquired = match t.accept_bytes(&header, 1, acquired) {
            PageAcceptance::Retry(acquired) => acquired,
            _ => return Err(ErrorCode::Fault),
        };
        drop(guard);
        assert_eq!(ingress(&sink)?.1, DOCUMENT_PAGE_BYTES);
        let mut changed = context;
        let revision = changed.resolved.revision.as_mut().ok_or(ErrorCode::Fault)?;
        revision.revision = revision.revision.checked_next().ok_or(ErrorCode::Fault)?;
        assert_ne!(
            sink.publish_live_contexts(generation, &[changed])?,
            generation
        );
        assert_eq!(acquired.validate(), Err(Rejection::Stale));
        assert!(matches!(
            t.accept_bytes(&header, 1, acquired),
            PageAcceptance::Rejected(Rejection::Stale)
        ));
        assert_eq!(ingress(&sink)?.1, 0);
        assert!(!t.declared_end());
        assert!(t.terminate(DocumentTerminal::Superseded));
        drop(t);
        assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
        Ok(())
    }

    #[test]
    fn cache_and_slot_saturation_release_real_ownership() -> Result<(), ErrorCode> {
        let (sink, mut rx, context, generation) = fixture()?;
        let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
        // Fill the existing ingress until only the critical slot reserve
        // remains. No second channel or separately invented slot counter.
        for _ in 0..224 {
            assert!(sink.send(AccessibilityEvent::PageChanged));
        }
        assert_eq!(ingress(&sink)?.0, 32);
        assert_eq!(
            t.reserve_page(page_allowance()?).err(),
            Some(Rejection::WouldBlock)
        );
        assert!(sink.send(AccessibilityEvent::PageChanged));
        assert!(!sink.is_closed());
        for _ in 0..225 {
            assert!(matches!(rx.try_recv(), Ok(AccessibilityEvent::PageChanged)));
        }
        let mut held = Vec::new();
        let mut sequence = Sequence::FIRST;
        let mut id = ContinuationId::FIRST;
        let mut requested = None;
        for _ in 0..31 {
            let acquired = reserve(&t)?
                .allocate_bytes(4096)
                .map_err(|_| ErrorCode::Fault)?;
            let next = Some(DocumentContinuation {
                key,
                id,
                native_range: None,
            });
            let header = DocumentPageHeader {
                key,
                sequence,
                requested,
                next,
            };
            let retained = match t.accept_bytes(&header, 1, acquired) {
                PageAcceptance::Accepted(retained) => retained,
                _ => return Err(ErrorCode::Fault),
            };
            held.push(retained);
            sequence = sequence.checked_next().ok_or(ErrorCode::Fault)?;
            id = id.checked_next().ok_or(ErrorCode::Fault)?;
            requested = next;
        }
        assert_eq!(
            t.reserve_page(page_allowance()?).err(),
            Some(Rejection::WouldBlock)
        );
        assert_eq!(ingress(&sink)?.1, 0);
        drop(held.pop());
        let credit = reserve(&t)?;
        drop(credit);
        assert!(t.terminate(DocumentTerminal::Cancelled));
        drop(t);
        assert!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0 > 0);
        drop(held);
        assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
        Ok(())
    }

    #[test]
    fn native_fragment_producer_consumer_uses_original_credit_request() -> Result<(), ErrorCode> {
        let (sink, _rx, context, generation) = fixture()?;
        let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
        let object = key.root.object;
        let mut coverage = DocumentFragmentCoverage::new(
            key,
            object,
            DocumentTextField::Name,
            FragmentCoordinate::Numeric {
                unit: OffsetUnit::Utf16,
                start: 0,
                end: 0,
            },
        )?;
        let mut native_offset = 0u64;
        let mut continuation = ContinuationId::FIRST;
        // Small bounded fixture strings; no whole logical field is allocated.
        let piece = "e\u{301}😀 ".repeat(1024);
        let mut checksum = 0u64;
        let mut expected = 0u64;
        for index in 0..256 {
            assert_eq!(
                sink.publish_live_contexts(generation, &[context])?,
                generation
            );
            let credit = t
                .reserve_page_with_scratch(page_allowance()?, 32 * 1024)
                .map_err(|_| ErrorCode::Fault)?;
            let request = credit.request();
            assert_eq!(request.key, key);
            let mut acquired = credit
                .allocate_bytes(piece.len() + 64)
                .map_err(|_| ErrorCode::Fault)?;
            assert_eq!(
                acquired.set_reply_len(piece.len() + 65),
                Err(Rejection::InvalidChunk)
            );
            acquired
                .bytes_mut()
                .get_mut(..piece.len())
                .ok_or(ErrorCode::InvalidBoundary)?
                .copy_from_slice(piece.as_bytes());
            acquired
                .set_reply_len(piece.len())
                .map_err(|_| ErrorCode::Fault)?;
            let text = acquired.text().map_err(|_| ErrorCode::InvalidBoundary)?;
            let end = native_offset
                .checked_add(document_fragment_units(text, OffsetUnit::Utf16)?)
                .ok_or(ErrorCode::InvalidBoundary)?;
            let last = index == 255;
            let fragment = DocumentTextFragment {
                key,
                object,
                field: DocumentTextField::Name,
                utf8_start: coverage.utf8_end(),
                coordinate: FragmentCoordinate::Numeric {
                    unit: OffsetUnit::Utf16,
                    start: native_offset,
                    end,
                },
                text,
                last,
            };
            coverage.accept(&fragment, false)?;
            let next = (!last).then_some(DocumentContinuation {
                key,
                id: continuation,
                native_range: None,
            });
            let header = DocumentPageHeader {
                key,
                sequence: request.sequence,
                requested: request.continuation,
                next,
            };
            let retained = match t.accept_bytes(&header, 0, acquired) {
                PageAcceptance::Accepted(retained) => retained,
                _ => return Err(ErrorCode::Fault),
            };
            checksum += retained
                .bytes()
                .iter()
                .map(|byte| u64::from(*byte))
                .sum::<u64>();
            expected += piece.bytes().map(u64::from).sum::<u64>();
            native_offset = end;
            continuation = continuation.checked_next().ok_or(ErrorCode::Fault)?;
            drop(retained);
        }
        assert!(coverage.is_complete());
        assert!(coverage.utf8_end() > DOCUMENT_PAGE_BYTES as u64);
        assert_eq!(checksum, expected);
        assert!(t.declared_end());
        assert!(!t.terminate(DocumentTerminal::Complete)); // field coverage is not document coverage
        drop(t);
        assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
        Ok(())
    }

    #[test]
    fn immutable_existing_buffer_window_replacement_and_late_install() -> Result<(), ErrorCode> {
        use okur_core::{AomNode, Role, VirtualBuffer};
        let (sink, _rx, context, generation) = fixture()?;
        let (mut transaction, key) = begin(&sink, context, generation, SourceId::FIRST)?;
        let build = |start: u64| -> Result<PendingDocumentSegment, ErrorCode> {
            let credit = transaction
                .reserve_segment_build(512 * 1024, 512 * 1024)
                .map_err(|_| ErrorCode::Fault)?;
            // Fixed synthetic fixture only. Existing linearizer has not yet
            // been made allocation-bounded for arbitrary live AOM content.
            let node = AomNode::new(0, Role::Document).with_children(vec![
                AomNode::new(1, Role::Heading { level: 2 }).with_text(format!("section {start}")),
                AomNode::new(
                    2,
                    Role::Link {
                        href: Some("https://example.invalid/".into()),
                    },
                )
                .with_text("link"),
            ]);
            let buffer = VirtualBuffer::from_aom_owned(node);
            buffer.prepare_segment_indices();
            credit
                .finish(
                    DocumentSegmentRange {
                        first: key.root.object,
                        logical_start: start,
                        logical_end: start + 2,
                    },
                    buffer,
                )
                .map_err(|_| ErrorCode::Fault)
        };
        let mut slot = DocumentPublicationSlot::default();
        let first = build(0)?;
        assert!(matches!(
            transaction.install_segment(&mut slot, first),
            SegmentInstallation::Installed { .. }
        ));
        let pin = transaction
            .pin_segment(&slot)
            .map_err(|_| ErrorCode::Fault)?
            .ok_or(ErrorCode::Fault)?;
        assert_eq!(pin.buffer().headings.len(), 1);
        assert_eq!(pin.buffer().links.len(), 1);
        assert!(pin.buffer().text.contains("section 0"));
        let second = build(2)?;
        assert!(matches!(
            transaction.install_segment(&mut slot, second),
            SegmentInstallation::Installed { .. }
        ));
        let current = transaction
            .pin_segment(&slot)
            .map_err(|_| ErrorCode::Fault)?
            .ok_or(ErrorCode::Fault)?;
        assert!(current.buffer().text.contains("section 2"));
        assert!(pin.buffer().text.contains("section 0"));
        let before = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
        drop(pin);
        assert_eq!(
            sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
            before - 512 * 1024
        );
        let late = build(4)?;
        let mut changed = context;
        let revision = changed.resolved.revision.as_mut().ok_or(ErrorCode::Fault)?;
        revision.revision = revision.revision.checked_next().ok_or(ErrorCode::Fault)?;
        assert_ne!(
            sink.publish_live_contexts(generation, &[changed])?,
            generation
        );
        assert!(matches!(
            transaction.install_segment(&mut slot, late),
            SegmentInstallation::Rejected(Rejection::Stale)
        ));
        assert_eq!(transaction.pin_segment(&slot).err(), Some(Rejection::Stale));
        assert!(!transaction.terminate(DocumentTerminal::Complete));
        assert!(transaction.terminate(DocumentTerminal::Superseded));
        drop(slot.clear());
        drop(transaction);
        assert_eq!(
            sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
            512 * 1024
        );
        drop(current);
        assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
        Ok(())
    }

    #[test]
    fn structural_coverage_storage_is_charged_and_single_use() -> Result<(), ErrorCode> {
        let (sink, _rx, context, generation) = fixture()?;
        let (mut transaction, key) = begin(&sink, context, generation, SourceId::FIRST)?;
        let baseline = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
        let mut storage = transaction
            .reserve_coverage_storage(128)
            .map_err(|_| ErrorCode::Fault)?;
        let charged = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
        assert!(charged >= baseline + 128 * std::mem::size_of::<DocumentCoverageFrame>());
        {
            let mut verifier = storage.start().map_err(|_| ErrorCode::Fault)?;
            let fields = DocumentFieldDeclarations {
                name: DocumentFieldPresence::Absent,
                text: DocumentFieldPresence::Absent,
                value: DocumentFieldPresence::Absent,
            };
            verifier.enter(DocumentNodeEnter {
                position: DocumentNodePosition {
                    object: key.root.object,
                    parent: None,
                    ordinal: 0,
                },
                occurrence: 0,
                parent_occurrence: None,
                known_children: Some(0),
                fields,
            })?;
            verifier.leave(key.root.object, 0)?;
            assert_eq!(verifier.proof()?.nodes(), 1);
        }
        assert_eq!(storage.start().err(), Some(Rejection::InvalidChunk));
        assert!(transaction.terminate(DocumentTerminal::Cancelled));
        drop(transaction);
        assert_eq!(
            sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
            charged
        );
        drop(storage);
        assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
        Ok(())
    }

    #[test]
    fn completed_uninstalled_segments_hold_build_permits() -> Result<(), ErrorCode> {
        use okur_core::{AomNode, Role, VirtualBuffer};
        let (sink, _rx, context, generation) = fixture()?;
        let (mut transaction, key) = begin(&sink, context, generation, SourceId::FIRST)?;
        let mut pending = Vec::new();
        for index in 0..4 {
            let credit = transaction
                .reserve_segment_build(256 * 1024, 256 * 1024)
                .map_err(|_| ErrorCode::Fault)?;
            let buffer =
                VirtualBuffer::from_aom_owned(AomNode::new(0, Role::Document).with_text("fixture"));
            buffer.prepare_segment_indices();
            pending.push(
                credit
                    .finish(
                        DocumentSegmentRange {
                            first: key.root.object,
                            logical_start: index,
                            logical_end: index + 1,
                        },
                        buffer,
                    )
                    .map_err(|_| ErrorCode::Fault)?,
            );
        }
        assert_eq!(
            transaction.reserve_segment_build(256 * 1024, 0).err(),
            Some(Rejection::WouldBlock)
        );
        drop(pending.pop());
        let next = transaction
            .reserve_segment_build(256 * 1024, 0)
            .map_err(|_| ErrorCode::Fault)?;
        assert!(transaction.terminate(DocumentTerminal::Cancelled));
        drop(transaction);
        assert_eq!(next.validate(), Err(Rejection::Stale));
        drop(next);
        drop(pending);
        assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
        Ok(())
    }
}
