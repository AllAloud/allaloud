//! Structured native adapter fixture: one page owns its byte allocation and
//! decoded records under the original credit. Coverage is advanced only by
//! this exclusive consumer; Busy preserves the validated original page.
use super::*;
use okur_core::semantic_contract::{
    DocumentNodeEnter, DocumentStructuralCoverage, DocumentTextField, DocumentTextFragment,
    FragmentCoordinate, ObjectRef,
};

#[derive(Clone, Copy)]
pub enum DocumentPageRecord {
    Enter(DocumentNodeEnter),
    Fragment {
        object: ObjectRef,
        field: DocumentTextField,
        utf8_start: u64,
        coordinate: FragmentCoordinate,
        page_start: usize,
        page_end: usize,
        last: bool,
        native_continuity_attested: bool,
    },
    Leave {
        object: ObjectRef,
        occurrence: u64,
    },
}

pub struct StructuredDocumentPage {
    acquired: AcquiredDocumentBytes,
    records: Vec<DocumentPageRecord>,
}
impl AcquiredDocumentBytes {
    /// Allocate decoded records within the original page allowance, not an
    /// extra scratch allowance. Charge real capacity and wrapper metadata.
    pub fn allocate_records(self, capacity: usize) -> Result<StructuredDocumentPage, Rejection> {
        self.validate()?;
        if capacity == 0 {
            return Err(Rejection::InvalidChunk);
        }
        let charge = |capacity: usize| {
            capacity
                .checked_mul(std::mem::size_of::<DocumentPageRecord>())
                .and_then(|bytes| bytes.checked_add(self.bytes.capacity()))
                .and_then(|bytes| bytes.checked_add(CREDIT_OVERHEAD))
                .and_then(|bytes| bytes.checked_add(std::mem::size_of::<StructuredDocumentPage>()))
                .and_then(|bytes| bytes.checked_add(32))
                .ok_or(Rejection::InvalidChunk)
        };
        if charge(capacity)? > self.credit.allowance().bytes() {
            return Err(Rejection::InvalidChunk);
        }
        let mut records = Vec::new();
        records
            .try_reserve_exact(capacity)
            .map_err(|_| Rejection::WouldBlock)?;
        if charge(records.capacity())? > self.credit.allowance().bytes() {
            return Err(Rejection::InvalidChunk);
        }
        Ok(StructuredDocumentPage {
            acquired: self,
            records,
        })
    }
}
impl StructuredDocumentPage {
    pub fn push(&mut self, record: DocumentPageRecord) -> Result<(), Rejection> {
        if self.records.len() == self.records.capacity() {
            return Err(Rejection::InvalidChunk);
        }
        self.records.push(record);
        Ok(())
    }
}

#[allow(clippy::large_enum_variant)]
pub enum StructuredStage {
    Ready,
    Retry(StructuredDocumentPage),
    Rejected(Rejection),
}

pub enum StructuredAdmission {
    Accepted(RetainedDocumentBytes),
    Retry,
    Rejected(Rejection),
}

/// An admitted structural proof tied to the exact final accepted page.
/// This is not provider-end attestation, semantic navigation equivalence,
/// or document readiness.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AcceptedDocumentCoverage {
    proof: DocumentStructuralCoverage,
    final_sequence: Sequence,
}
impl AcceptedDocumentCoverage {
    pub fn proof(self) -> DocumentStructuralCoverage {
        self.proof
    }
    pub fn final_sequence(self) -> Sequence {
        self.final_sequence
    }
}

/// The transaction and verifier are exclusively borrowed for the whole
/// linked acquisition. No raw accept_bytes interleaving is possible.
pub struct LinkedDocumentConsumer<'a> {
    verifier: DocumentCoverageVerifier<'a>,
    transaction: &'a mut DocumentTransaction,
    pending: Option<(DocumentPageHeader, usize, AcquiredDocumentBytes)>,
    last_accepted: Option<Sequence>,
}

impl DocumentCoverageStorage {
    pub fn start_linked<'a>(
        &'a mut self,
        transaction: &'a mut DocumentTransaction,
    ) -> Result<LinkedDocumentConsumer<'a>, Rejection> {
        if !Arc::ptr_eq(&self.state, &transaction.state)
            || transaction.order.next_page() != Some((Sequence::FIRST, None))
        {
            return Err(Rejection::Stale);
        }
        let verifier = self.start()?;
        Ok(LinkedDocumentConsumer {
            verifier,
            transaction,
            pending: None,
            last_accepted: None,
        })
    }
}

impl LinkedDocumentConsumer<'_> {
    pub fn reserve_page(
        &self,
        allowance: DocumentPageAllowance,
        scratch: usize,
    ) -> Result<DocumentCredit, Rejection> {
        if self.pending.is_some() {
            return Err(Rejection::WouldBlock);
        }
        self.transaction
            .reserve_page_with_scratch(allowance, scratch)
    }

    pub fn stage(
        &mut self,
        header: DocumentPageHeader,
        page: StructuredDocumentPage,
    ) -> StructuredStage {
        if self.pending.is_some() {
            return StructuredStage::Retry(page);
        }
        if !Arc::ptr_eq(&page.acquired.credit.worker.0, &self.transaction.state) {
            return StructuredStage::Rejected(Rejection::Stale);
        }
        match page.acquired.validate() {
            Err(Rejection::WouldBlock) => return StructuredStage::Retry(page),
            Err(reason) => return StructuredStage::Rejected(reason),
            Ok(()) => {}
        }
        let request = page.acquired.credit.request();
        if header.key != request.key
            || header.sequence != request.sequence
            || header.requested != request.continuation
        {
            return StructuredStage::Rejected(Rejection::Stale);
        }
        if let Err(reason) = self.transaction.order.validate(&header) {
            return StructuredStage::Rejected(reason);
        }
        // From here a failure may have partially advanced the verifier.
        // Retire instead of retrying a mutated structural state.
        match self.verify_records(&page) {
            Ok(nodes) => {
                // A declared final page cannot conceal an unfinished tree
                // or field; a structurally finished tree cannot be followed
                // by a second root. Native provider-end proof is still separate.
                if self.verifier.proof().is_ok() != header.next.is_none() {
                    self.transaction
                        .terminate(DocumentTerminal::Failed(ErrorCode::Partial));
                    return StructuredStage::Rejected(Rejection::InvalidChunk);
                }
                let StructuredDocumentPage { acquired, records } = page;
                drop(records);
                self.pending = Some((header, nodes, acquired));
                StructuredStage::Ready
            }
            Err(error) => {
                self.transaction.terminate(DocumentTerminal::Failed(error));
                StructuredStage::Rejected(Rejection::InvalidChunk)
            }
        }
    }

    fn verify_records(&mut self, page: &StructuredDocumentPage) -> Result<usize, ErrorCode> {
        if page.records.is_empty() {
            return Err(ErrorCode::InvalidBoundary);
        }
        let mut nodes = 0usize;
        let mut byte_end = 0usize;
        let bytes =
            std::str::from_utf8(&page.acquired.bytes).map_err(|_| ErrorCode::InvalidBoundary)?;
        let max_nodes = page.acquired.credit.allowance().nodes();
        for record in &page.records {
            match *record {
                DocumentPageRecord::Enter(node) => {
                    nodes = nodes.checked_add(1).ok_or(ErrorCode::InvalidBudget)?;
                    if nodes > max_nodes {
                        return Err(ErrorCode::InvalidBudget);
                    }
                    self.verifier.enter(node)?;
                }
                DocumentPageRecord::Fragment {
                    object,
                    field,
                    utf8_start,
                    coordinate,
                    page_start,
                    page_end,
                    last,
                    native_continuity_attested,
                } => {
                    if page_start != byte_end || page_start > page_end {
                        return Err(ErrorCode::InvalidBoundary);
                    }
                    let text = bytes
                        .get(page_start..page_end)
                        .ok_or(ErrorCode::InvalidBoundary)?;
                    self.verifier.fragment(
                        &DocumentTextFragment {
                            key: self.transaction.state.key,
                            object,
                            field,
                            utf8_start,
                            coordinate,
                            text,
                            last,
                        },
                        native_continuity_attested,
                    )?;
                    byte_end = page_end;
                }
                DocumentPageRecord::Leave { object, occurrence } => {
                    self.verifier.leave(object, occurrence)?
                }
            }
        }
        if byte_end != bytes.len() {
            return Err(ErrorCode::InvalidBoundary);
        }
        Ok(nodes)
    }

    pub fn accept_pending(&mut self) -> StructuredAdmission {
        let Some((header, nodes, acquired)) = self.pending.take() else {
            return StructuredAdmission::Rejected(Rejection::InvalidChunk);
        };
        match self.transaction.accept_bytes(&header, nodes, acquired) {
            PageAcceptance::Accepted(retained) => {
                self.last_accepted = Some(header.sequence);
                StructuredAdmission::Accepted(retained)
            }
            PageAcceptance::Retry(acquired) => {
                self.pending = Some((header, nodes, acquired));
                StructuredAdmission::Retry
            }
            PageAcceptance::Rejected(reason) => {
                self.transaction.terminate(if reason == Rejection::Stale {
                    DocumentTerminal::Superseded
                } else {
                    DocumentTerminal::Failed(ErrorCode::InvalidBoundary)
                });
                StructuredAdmission::Rejected(reason)
            }
        }
    }

    pub fn accepted_coverage(&self) -> Result<AcceptedDocumentCoverage, Rejection> {
        self.transaction.state.validate(&self.transaction.sink)?;
        if self.pending.is_some() || !self.transaction.declared_end() {
            return Err(Rejection::InvalidChunk);
        }
        let proof = self.verifier.proof().map_err(|_| Rejection::InvalidChunk)?;
        let final_sequence = self.last_accepted.ok_or(Rejection::InvalidChunk)?;
        Ok(AcceptedDocumentCoverage {
            proof,
            final_sequence,
        })
    }
}
impl Drop for LinkedDocumentConsumer<'_> {
    fn drop(&mut self) {
        // An abandoned or incomplete verifier cannot be restarted at a later
        // continuation and cannot become Complete through the raw fixture API.
        if self.pending.is_some()
            || !self.transaction.declared_end()
            || self.last_accepted.is_none()
            || self.verifier.proof().is_err()
        {
            self.transaction.terminate(DocumentTerminal::Cancelled);
        }
    }
}
