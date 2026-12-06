//! Structured native adapter fixture: one page owns its byte allocation and
//! decoded records under the original credit. Coverage is advanced only by
//! this exclusive consumer; Busy preserves the validated original page.
use super::*;
use okur_core::semantic_contract::{
    DocumentNodeEnter, DocumentStructuralCoverage, DocumentTextField, DocumentTextFragment,
    FragmentCoordinate, ObjectRef,
};
use okur_core::AomNode;

#[derive(Clone, Copy)]
pub enum DocumentPageRecord {
    Enter(DocumentNodeEnter),
    Fragment {
        object: ObjectRef,
        occurrence: u64,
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
    headers: Vec<DocumentAomHeader>,
    header_bytes: usize,
    wide_list: Option<WideListObservation>,
    wide_table: Option<WideTableObservation>,
    streamed_region: Option<StreamedRegionObservation>,
}
/// Native owner-supplied original AOM metadata, separate from logical text
/// fragments and parent/child records. No substitute role or synthetic id.
pub struct DocumentAomHeader {
    pub occurrence: u64,
    pub object: ObjectRef,
    pub node: AomNode,
}

/// Content-free, owner-observed count of direct list items. A raw child
/// count alone does not establish that every child is a list item.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct WideListObservation {
    occurrence: u64,
    object: ObjectRef,
    items: u64,
}

#[derive(Clone, Copy)]
struct StreamedRegionObservation {
    occurrence: u64,
    object: ObjectRef,
    children: u64,
}

struct WideTableObservation {
    occurrence: u64,
    object: ObjectRef,
    rows: u64,
    context: okur_core::linearize::TableColumnContext,
}

fn page_charge(bytes: usize, records: usize, headers: usize, header_bytes: usize) -> Option<usize> {
    records
        .checked_mul(std::mem::size_of::<DocumentPageRecord>())?
        .checked_add(headers.checked_mul(std::mem::size_of::<DocumentAomHeader>())?)?
        .checked_add(header_bytes)?
        .checked_add(bytes)?
        .checked_add(CREDIT_OVERHEAD)?
        .checked_add(std::mem::size_of::<StructuredDocumentPage>())?
        .checked_add(std::mem::size_of::<AdmittedDocumentPage>())?
        .checked_add(64)
}

impl AcquiredDocumentBytes {
    /// Allocate decoded records within the original page allowance, not an
    /// extra scratch allowance. Charge real capacity and wrapper metadata.
    pub fn allocate_records(self, capacity: usize) -> Result<StructuredDocumentPage, Rejection> {
        self.validate()?;
        if capacity == 0 {
            return Err(Rejection::InvalidChunk);
        }
        let charge = |capacity| {
            page_charge(self.bytes.capacity(), capacity, 0, 0).ok_or(Rejection::InvalidChunk)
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
            headers: Vec::new(),
            header_bytes: 0,
            wide_list: None,
            wide_table: None,
            streamed_region: None,
        })
    }
}
impl StructuredDocumentPage {
    /// Reserve bounded metadata slots before the owner supplies any headers.
    /// Header allocations must have been acquired under the original scratch
    /// credit, and are moved into the charged page without cloning.
    pub fn reserve_aom_headers(&mut self, capacity: usize) -> Result<(), Rejection> {
        self.acquired.validate()?;
        if self.headers.capacity() != 0
            || capacity == 0
            || capacity > okur_core::linearize::CLOSED_BLOCK_MAX_NODES
        {
            return Err(Rejection::InvalidChunk);
        }
        if page_charge(
            self.acquired.bytes.capacity(),
            self.records.capacity(),
            capacity,
            0,
        )
        .is_none_or(|bytes| bytes > self.acquired.credit.allowance().bytes())
        {
            return Err(Rejection::InvalidChunk);
        }
        self.headers
            .try_reserve_exact(capacity)
            .map_err(|_| Rejection::WouldBlock)?;
        if self.headers.capacity() != capacity {
            self.headers = Vec::new();
            return Err(Rejection::InvalidChunk);
        }
        Ok(())
    }

    pub fn push_aom_header(&mut self, header: DocumentAomHeader) -> Result<(), Rejection> {
        // Moving an already acquired header into reserved slots performs no
        // native work or allocation. Stage rechecks the original authority;
        // do not lose this owned reply merely because C1 is momentarily busy.
        if self.headers.len() == self.headers.capacity()
            || self.headers.iter().any(|known| {
                known.occurrence == header.occurrence || known.node.id == header.node.id
            })
            || !self.records.iter().any(|record| {
                matches!(record, DocumentPageRecord::Enter(enter)
                if enter.occurrence == header.occurrence && enter.position.object == header.object)
            })
        {
            return Err(Rejection::InvalidChunk);
        }
        okur_core::linearize::inspect_closed_node_header(&header.node, header.occurrence == 0)
            .map_err(|_| Rejection::Unsupported)?;
        let retained = crate::event_budget::retained_aom_bytes(
            &header.node,
            self.acquired.credit._scratch.direct_bytes(),
        )
        .ok_or(Rejection::InvalidChunk)?;
        let next = self
            .header_bytes
            .checked_add(retained)
            .ok_or(Rejection::InvalidChunk)?;
        // Conservative charge includes all moved headers; provider scratch
        // stays reserved until the acquisition truly returns/admission occurs.
        if next > self.acquired.credit._scratch.direct_bytes()
            || page_charge(
                self.acquired.bytes.capacity(),
                self.records.capacity(),
                self.headers.capacity(),
                next,
            )
            .is_none_or(|bytes| bytes > self.acquired.credit.allowance().bytes())
        {
            return Err(Rejection::InvalidChunk);
        }
        self.header_bytes = next;
        self.headers.push(header);
        Ok(())
    }

    /// Isolated native-owner fixture seam: attest that an independently
    /// inspected direct-child extent consists only of list items, before
    /// its count is announced. Do not infer this from known_children.
    /// The original credit already binds source and revision. One new
    /// wide-list header can fit in a valid bounded rich page; a second
    /// observation must be placed on the next page.
    pub fn attest_wide_list_items(
        &mut self,
        occurrence: u64,
        object: ObjectRef,
        items: u64,
    ) -> Result<(), Rejection> {
        if items < okur_core::linearize::CLOSED_BLOCK_MAX_NODES as u64 {
            return Err(Rejection::InvalidChunk);
        }
        self.attest_streamed_list_items(occurrence, object, items)
    }

    /// Explicit native-owner choice for a nonempty direct-item extent
    /// whose total subtree may exceed a closed window even if narrow.
    pub fn attest_streamed_list_items(
        &mut self,
        occurrence: u64,
        object: ObjectRef,
        items: u64,
    ) -> Result<(), Rejection> {
        self.acquired.validate()?;
        if self.wide_list.is_some()
            || self.wide_table.is_some()
            || self.streamed_region.is_some()
            || items == 0
            || !self.records.iter().any(|record| {
                matches!(record,
                DocumentPageRecord::Enter(enter) if enter.occurrence == occurrence
                    && enter.position.object == object && enter.parent_occurrence.is_some()
                    && enter.known_children == Some(items))
            })
            || !self.headers.iter().any(|header| {
                header.occurrence == occurrence
                    && header.object == object
                    && header.node.role == okur_core::Role::List
            })
        {
            return Err(Rejection::InvalidChunk);
        }
        self.wide_list = Some(WideListObservation {
            occurrence,
            object,
            items,
        });
        Ok(())
    }

    /// Owner has independently inspected direct rows, maximum columns and
    /// first header/absence per column under the original revision. Context
    /// allocation belongs to original acquisition scratch until moved here.
    pub fn attest_wide_table(
        &mut self,
        occurrence: u64,
        object: ObjectRef,
        rows: u64,
        context: okur_core::linearize::TableColumnContext,
    ) -> Result<(), Rejection> {
        if rows < okur_core::linearize::CLOSED_BLOCK_MAX_NODES as u64 {
            return Err(Rejection::InvalidChunk);
        }
        self.attest_streamed_table(occurrence, object, rows, context)
    }

    /// Same independent row/header evidence, regardless of direct width.
    pub fn attest_streamed_table(
        &mut self,
        occurrence: u64,
        object: ObjectRef,
        rows: u64,
        context: okur_core::linearize::TableColumnContext,
    ) -> Result<(), Rejection> {
        self.acquired.validate()?;
        if self.wide_table.is_some()
            || self.wide_list.is_some()
            || self.streamed_region.is_some()
            || rows == 0
            || context.headers().is_empty()
            || !self.records.iter().any(|record| {
                matches!(record,
                DocumentPageRecord::Enter(enter) if enter.occurrence == occurrence
                && enter.position.object == object && enter.parent_occurrence.is_some()
                && enter.known_children == Some(rows))
            })
            || !self.headers.iter().any(|header| {
                header.occurrence == occurrence
                    && header.object == object
                    && header.node.role == okur_core::Role::Table
            })
        {
            return Err(Rejection::InvalidChunk);
        }
        let next = self
            .header_bytes
            .checked_add(
                context
                    .retained_heap_bytes()
                    .ok_or(Rejection::InvalidChunk)?,
            )
            .ok_or(Rejection::InvalidChunk)?;
        if next > self.acquired.credit._scratch.direct_bytes()
            || page_charge(
                self.acquired.bytes.capacity(),
                self.records.capacity(),
                self.headers.capacity(),
                next,
            )
            .is_none_or(|bytes| bytes > self.acquired.credit.allowance().bytes())
        {
            return Err(Rejection::InvalidChunk);
        }
        self.header_bytes = next;
        self.wide_table = Some(WideTableObservation {
            occurrence,
            object,
            rows,
            context,
        });
        Ok(())
    }

    /// The original owner independently observed a nonempty announced
    /// region with direct block children suitable for independent
    /// closure. This is not inferred from a small direct child count.
    /// At most one streamed-container observation per original page.
    pub fn attest_streamed_region(
        &mut self,
        occurrence: u64,
        object: ObjectRef,
        children: u64,
    ) -> Result<(), Rejection> {
        self.acquired.validate()?;
        if self.streamed_region.is_some()
            || self.wide_list.is_some()
            || self.wide_table.is_some()
            || children == 0
            || !self.records.iter().any(|record| {
                matches!(record,DocumentPageRecord::Enter(enter)
                if enter.occurrence==occurrence && enter.position.object==object
                && enter.parent_occurrence.is_some() && enter.known_children==Some(children))
            })
            || !self.headers.iter().any(|header| {
                header.occurrence == occurrence
                    && header.object == object
                    && matches!(
                        header.node.role,
                        okur_core::Role::Landmark { .. } | okur_core::Role::BlockQuote
                    )
            })
        {
            return Err(Rejection::InvalidChunk);
        }
        self.streamed_region = Some(StreamedRegionObservation {
            occurrence,
            object,
            children,
        });
        Ok(())
    }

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

#[allow(clippy::large_enum_variant)]
pub enum StructuredAdmission {
    Accepted(AdmittedDocumentPage),
    Retry,
    Rejected(Rejection),
}

/// Both decoded records and bytes remain owned by the same original cache
/// reservation after admission. Borrow-only access; no uncharged copies or
/// restamped identities. The semantic worker must consume this exact page.
pub struct AdmittedDocumentPage {
    records: Vec<DocumentPageRecord>,
    headers: Vec<DocumentAomHeader>,
    wide_list: Option<WideListObservation>,
    wide_table: Option<WideTableObservation>,
    streamed_region: Option<StreamedRegionObservation>,
    retained: RetainedDocumentBytes,
    header: DocumentPageHeader,
    state: Arc<TransferState>,
}
impl AdmittedDocumentPage {
    pub fn traversal_receipt(&self) -> Option<&AcceptedTraversalPage> {
        self.retained.traversal_receipt()
    }
    pub fn header(&self) -> DocumentPageHeader {
        self.header
    }
    pub fn bytes(&self) -> &[u8] {
        self.retained.bytes()
    }
    pub fn aom_headers(&self) -> &[DocumentAomHeader] {
        &self.headers
    }
    pub(crate) fn attested_wide_list_items(
        &self,
        occurrence: u64,
        object: ObjectRef,
    ) -> Option<u64> {
        self.wide_list
            .filter(|entry| entry.occurrence == occurrence && entry.object == object)
            .map(|entry| entry.items)
    }

    pub(crate) fn attested_wide_table(
        &self,
        occurrence: u64,
        object: ObjectRef,
    ) -> Option<(u64, &okur_core::linearize::TableColumnContext)> {
        self.wide_table
            .as_ref()
            .filter(|entry| entry.occurrence == occurrence && entry.object == object)
            .map(|entry| (entry.rows, &entry.context))
    }

    pub(crate) fn attested_streamed_region(
        &self,
        occurrence: u64,
        object: ObjectRef,
    ) -> Option<u64> {
        self.streamed_region
            .filter(|entry| entry.occurrence == occurrence && entry.object == object)
            .map(|entry| entry.children)
    }

    pub fn records(&self) -> &[DocumentPageRecord] {
        &self.records
    }

    pub(in crate::events::document_publication) fn state(&self) -> &Arc<TransferState> {
        &self.state
    }

    pub fn fragment_at(&self, index: usize) -> Result<(u64, DocumentTextFragment<'_>), Rejection> {
        let Some(DocumentPageRecord::Fragment {
            object,
            occurrence,
            field,
            utf8_start,
            coordinate,
            page_start,
            page_end,
            last,
            ..
        }) = self.records.get(index).copied()
        else {
            return Err(Rejection::InvalidChunk);
        };
        let text = std::str::from_utf8(
            self.bytes()
                .get(page_start..page_end)
                .ok_or(Rejection::InvalidChunk)?,
        )
        .map_err(|_| Rejection::InvalidChunk)?;
        Ok((
            occurrence,
            DocumentTextFragment {
                key: self.header.key,
                object,
                field,
                utf8_start,
                coordinate,
                text,
                last,
            },
        ))
    }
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
    pub(super) transaction: &'a mut DocumentTransaction,
    pending: Option<(DocumentPageHeader, usize, StructuredDocumentPage)>,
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
    /// Read-only access for the existing build/directory consumer. Raw page
    /// acceptance still requires the exclusive mutable linked consumer.
    pub fn transaction(&self) -> &DocumentTransaction {
        self.transaction
    }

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
                self.pending = Some((header, nodes, page));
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
                    occurrence,
                    field,
                    utf8_start,
                    coordinate,
                    page_start,
                    page_end,
                    last,
                    native_continuity_attested,
                } => {
                    if self.verifier.active_occurrence() != Some(occurrence)
                        || page_start != byte_end
                        || page_start > page_end
                    {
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
        if !page.headers.is_empty() && page.headers.len() != nodes {
            return Err(ErrorCode::InvalidBoundary);
        }
        if byte_end != bytes.len() {
            return Err(ErrorCode::InvalidBoundary);
        }
        Ok(nodes)
    }

    pub fn accept_pending(&mut self) -> StructuredAdmission {
        let Some((header, nodes, page)) = self.pending.take() else {
            return StructuredAdmission::Rejected(Rejection::InvalidChunk);
        };
        let StructuredDocumentPage {
            acquired,
            records,
            headers,
            header_bytes,
            wide_list,
            wide_table,
            streamed_region,
        } = page;
        match self.transaction.accept_bytes(&header, nodes, acquired) {
            PageAcceptance::Accepted(retained) => {
                self.last_accepted = Some(header.sequence);
                StructuredAdmission::Accepted(AdmittedDocumentPage {
                    records,
                    headers,
                    wide_list,
                    wide_table,
                    streamed_region,
                    retained,
                    header,
                    state: self.transaction.state.clone(),
                })
            }
            PageAcceptance::Retry(acquired) => {
                self.pending = Some((
                    header,
                    nodes,
                    StructuredDocumentPage {
                        acquired,
                        records,
                        headers,
                        header_bytes,
                        wide_list,
                        wide_table,
                        streamed_region,
                    },
                ));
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
