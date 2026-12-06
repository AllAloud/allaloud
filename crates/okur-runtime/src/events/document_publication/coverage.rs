//! Reserve logical coverage scratch in the same document cache ledger before
//! allocating the caller-owned iterative verifier stack.
mod linked;
mod plain_field;
pub use linked::*;
pub use plain_field::*;

use super::*;
use okur_core::semantic_contract::{
    DocumentCoverageFrame, DocumentCoverageVerifier, MAX_LIVE_NATIVE_TOKENS,
};

pub struct DocumentCoverageStorage {
    frames: Vec<DocumentCoverageFrame>,
    begin: DocumentBegin,
    started: bool,
    state: Arc<TransferState>,
    sink: EventSink,
    _lease: CacheLease,
}

impl DocumentTransaction {
    /// The caller supplies the existing independently negotiated provider
    /// depth limit. A larger stack does not grant larger native query limits.
    pub fn reserve_coverage_storage(
        &self,
        depth: usize,
    ) -> Result<DocumentCoverageStorage, Rejection> {
        self.state.validate(&self.sink)?;
        if self.begin.snapshot != DocumentSnapshot::Full
            || depth == 0
            || depth > MAX_LIVE_NATIVE_TOKENS
        {
            return Err(Rejection::InvalidChunk);
        }
        let bytes = depth
            .checked_mul(std::mem::size_of::<DocumentCoverageFrame>())
            .and_then(|bytes| bytes.checked_add(std::mem::size_of::<DocumentCoverageStorage>()))
            .and_then(|bytes| bytes.checked_add(std::mem::size_of::<LinkedDocumentConsumer<'_>>()))
            .and_then(|bytes| bytes.checked_add(32))
            .ok_or(Rejection::InvalidChunk)?;
        let lease = CacheBudget::reserve(&self.state._lease.0, bytes)?;
        let mut frames = Vec::new();
        frames
            .try_reserve_exact(depth)
            .map_err(|_| Rejection::WouldBlock)?;
        if frames.capacity() != depth {
            return Err(Rejection::InvalidChunk);
        }
        frames.resize(depth, DocumentCoverageFrame::default());
        self.state.validate(&self.sink)?;
        Ok(DocumentCoverageStorage {
            frames,
            begin: self.begin,
            started: false,
            state: self.state.clone(),
            sink: self.sink.clone(),
            _lease: lease,
        })
    }
}

impl DocumentCoverageStorage {
    /// A verifier borrows the reserved storage for its whole lifetime. No
    /// second mutable verifier or uncharged allocation. Proof is structural
    /// only; every page still needs its original owner/admission fence.
    pub fn start(&mut self) -> Result<DocumentCoverageVerifier<'_>, Rejection> {
        self.state.validate(&self.sink)?;
        if self.started {
            return Err(Rejection::InvalidChunk);
        }
        self.started = true;
        DocumentCoverageVerifier::new(self.begin, &mut self.frames)
            .map_err(|_| Rejection::InvalidChunk)
    }
}
