//! Isolated, end-to-end closed rich unit consumer. Actual admitted metadata,
//! structural order and text bytes build the existing AOM/VirtualBuffer.
//! The admitted page is borrowed under its original lease throughout build.
//! One small complete top-level block per page is supported; arbitrary open
//! rich containers, native refetch and production allocation proof are not.
use super::*;
use okur_core::linearize::{
    ClosedBlockPosition, CLOSED_BLOCK_MAX_FIELD, CLOSED_BLOCK_MAX_NODES, CLOSED_BLOCK_MAX_STRINGS,
    CLOSED_BLOCK_RETAINED_RESERVATION, CLOSED_BLOCK_SCRATCH_RESERVATION,
};
use okur_core::semantic_contract::DocumentTextField;
use okur_core::AomNode;

const ROOT_CONTEXT_BYTES: usize = 64 * 1024;

/// All derived ranges in this isolated directory use preorder occurrences,
/// not normalized UTF-8 offsets or native text coordinates.
pub struct ClosedDocumentAssembly {
    state: Arc<TransferState>,
    root: Option<AomNode>,
    position: ClosedBlockPosition,
    next_sequence: Option<Sequence>,
    next_continuation: Option<DocumentContinuation>,
    next_occurrence: u64,
    next_child: u64,
    source_bytes: u64,
    final_sequence: Option<Sequence>,
    pending: Option<Prepared>,
    _lease: CacheLease,
}
struct Prepared {
    segment: RequestedDocumentSegment,
    root: Option<AomNode>,
    position: ClosedBlockPosition,
    end_occurrence: u64,
    source_bytes: u64,
    header: DocumentPageHeader,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClosedSemanticCoverage {
    key: DocumentTransferKey,
    nodes: u64,
    source_utf8_bytes: u64,
    position: ClosedBlockPosition,
    final_sequence: Sequence,
}
impl ClosedSemanticCoverage {
    pub fn key(self) -> DocumentTransferKey {
        self.key
    }
    pub fn nodes(self) -> u64 {
        self.nodes
    }
    pub fn source_utf8_bytes(self) -> u64 {
        self.source_utf8_bytes
    }
    pub fn position(self) -> ClosedBlockPosition {
        self.position
    }
    pub fn final_sequence(self) -> Sequence {
        self.final_sequence
    }
}

pub enum ClosedBlockInstallation {
    Installed {
        retired: Option<Arc<PublishedDocumentSegment>>,
    },
    Retry,
    Rejected(Rejection),
}

impl DocumentDirectory {
    pub fn reserve_closed_assembly(
        &mut self,
        transaction: &DocumentTransaction,
    ) -> Result<ClosedDocumentAssembly, Rejection> {
        self.validate(transaction)?;
        if self.closed_mode || !self.entries.is_empty() || self.next_request().is_some() {
            return Err(Rejection::InvalidChunk);
        }
        let bytes = ROOT_CONTEXT_BYTES
            .checked_add(std::mem::size_of::<ClosedDocumentAssembly>())
            .ok_or(Rejection::InvalidChunk)?;
        let lease = CacheBudget::reserve(&self.state._lease.0, bytes)?;
        self.state.validate(&transaction.sink)?;
        self.closed_mode = true;
        Ok(ClosedDocumentAssembly {
            state: self.state.clone(),
            root: None,
            position: ClosedBlockPosition::default(),
            next_sequence: Some(Sequence::FIRST),
            next_continuation: None,
            next_occurrence: 0,
            next_child: 0,
            source_bytes: 0,
            final_sequence: None,
            pending: None,
            _lease: lease,
        })
    }
}

struct PageShape {
    first: bool,
    end: u64,
    anchor: DocumentWindowAnchor,
}

impl ClosedDocumentAssembly {
    fn page_shape(&self, page: &AdmittedDocumentPage) -> Result<PageShape, Rejection> {
        let header = page.header();
        if !Arc::ptr_eq(&self.state, page.state())
            || header.key != self.state.key
            || self.next_sequence != Some(header.sequence)
            || self.next_continuation != header.requested
        {
            return Err(Rejection::Stale);
        }
        if page.aom_headers().is_empty()
            || page.aom_headers().len() > CLOSED_BLOCK_MAX_NODES
            || page.bytes().len() > CLOSED_BLOCK_MAX_STRINGS
        {
            return Err(Rejection::Unsupported);
        }
        let first = self.next_occurrence == 0;
        let mut end = self.next_occurrence;
        let mut block = None;
        let mut root_enter = false;
        let mut root_leave = false;
        let mut depth = 0usize;
        for record in page.records() {
            match *record {
                DocumentPageRecord::Enter(node) => {
                    if node.occurrence != end || root_leave {
                        return Err(Rejection::InvalidChunk);
                    }
                    end = end.checked_add(1).ok_or(Rejection::InvalidChunk)?;
                    if node.occurrence == 0 {
                        if !first
                            || root_enter
                            || node.position.object != self.state.key.root.object
                        {
                            return Err(Rejection::InvalidChunk);
                        }
                        root_enter = true;
                        continue;
                    }
                    if depth == 0 {
                        if block.is_some()
                            || node.parent_occurrence != Some(0)
                            || node.position.parent != Some(self.state.key.root.object)
                            || node.position.ordinal != self.next_child
                        {
                            return Err(Rejection::Unsupported);
                        }
                        block = Some(node.position.object);
                    }
                    depth = depth.checked_add(1).ok_or(Rejection::InvalidChunk)?;
                    if depth >= CLOSED_BLOCK_MAX_NODES {
                        return Err(Rejection::Unsupported);
                    }
                }
                DocumentPageRecord::Leave { occurrence: 0, .. } => {
                    if root_leave || depth != 0 || block.is_none() {
                        return Err(Rejection::InvalidChunk);
                    }
                    root_leave = true;
                }
                DocumentPageRecord::Leave { .. } => {
                    depth = depth.checked_sub(1).ok_or(Rejection::Unsupported)?;
                }
                DocumentPageRecord::Fragment { occurrence, .. } => {
                    if root_leave
                        || (occurrence == 0 && (!first || !root_enter || block.is_some()))
                        || (occurrence != 0 && depth == 0)
                    {
                        return Err(Rejection::Unsupported);
                    }
                }
            }
        }
        if depth != 0
            || first != root_enter
            || root_leave != header.next.is_none()
            || end - self.next_occurrence > CLOSED_BLOCK_MAX_NODES as u64
        {
            return Err(Rejection::Unsupported);
        }
        let block = block.ok_or(Rejection::Unsupported)?;
        Ok(PageShape {
            first,
            end,
            anchor: DocumentWindowAnchor {
                range: DocumentSegmentRange {
                    first: if first {
                        self.state.key.root.object
                    } else {
                        block
                    },
                    logical_start: self.next_occurrence,
                    logical_end: end,
                },
                continuation: header.requested,
            },
        })
    }

    /// Reserve build ownership before copying any admitted field or metadata.
    /// On WouldBlock, the original admitted page is still owned by the caller.
    pub fn prepare(
        &mut self,
        transaction: &DocumentTransaction,
        directory: &mut DocumentDirectory,
        page: &AdmittedDocumentPage,
    ) -> Result<(), Rejection> {
        if !Arc::ptr_eq(&self.state, &transaction.state)
            || !Arc::ptr_eq(&self.state, &directory.state)
        {
            return Err(Rejection::Stale);
        }
        self.state.validate(&transaction.sink)?;
        if self.pending.is_some() {
            return Err(Rejection::WouldBlock);
        }
        let shape = self.page_shape(page)?;
        let request = directory.request_inner(
            transaction,
            shape.anchor,
            DocumentWindowPriority::Demand,
            true,
        )?;
        let build = match directory.reserve_build_inner(
            transaction,
            request,
            CLOSED_BLOCK_RETAINED_RESERVATION,
            CLOSED_BLOCK_SCRATCH_RESERVATION,
            true,
        ) {
            Ok(build) => build,
            Err(reason) => {
                directory.abandon(request);
                return Err(reason);
            }
        };
        let result = (|| {
            let (new_root, block) = assemble(page, shape.first)?;
            let context = new_root
                .as_ref()
                .or(self.root.as_ref())
                .ok_or(Rejection::InvalidChunk)?;
            if crate::event_budget::retained_aom_bytes(context, ROOT_CONTEXT_BYTES).is_none() {
                return Err(Rejection::InvalidChunk);
            }
            // Bounded original root metadata, copied under build reservation.
            let mut root = context.clone();
            root.children
                .try_reserve_exact(1)
                .map_err(|_| Rejection::WouldBlock)?;
            root.children.push(block);
            let mut segment = build.build_closed_block(root, shape.first)?;
            let mut position = self.position;
            let start = position
                .append(segment.pending.segment.buffer())
                .map_err(|_| Rejection::Unsupported)?;
            let sealed =
                Arc::get_mut(&mut segment.pending.segment).ok_or(Rejection::InvalidChunk)?;
            sealed.closed_position = Some(start);
            sealed.closed_sequence = Some(page.header().sequence);
            let source_bytes = self
                .source_bytes
                .checked_add(page.bytes().len() as u64)
                .ok_or(Rejection::InvalidChunk)?;
            Ok(Prepared {
                segment,
                root: new_root,
                position,
                end_occurrence: shape.end,
                source_bytes,
                header: page.header(),
            })
        })();
        match result {
            Ok(prepared) => {
                self.pending = Some(prepared);
                Ok(())
            }
            Err(reason) => {
                directory.abandon(request);
                Err(reason)
            }
        }
    }

    /// Install and advance semantic coverage together on the exclusive
    /// consumer. Directory Busy retains the same pending window and lease.
    pub fn install(
        &mut self,
        transaction: &DocumentTransaction,
        directory: &mut DocumentDirectory,
    ) -> ClosedBlockInstallation {
        if !Arc::ptr_eq(&self.state, &transaction.state)
            || !Arc::ptr_eq(&self.state, &directory.state)
        {
            return ClosedBlockInstallation::Rejected(Rejection::Stale);
        }
        let Some(prepared) = self.pending.take() else {
            return ClosedBlockInstallation::Rejected(Rejection::InvalidChunk);
        };
        let Prepared {
            segment,
            root,
            position,
            end_occurrence,
            source_bytes,
            header,
        } = prepared;
        let request = segment.request;
        match directory.install_inner(transaction, segment, true) {
            DirectoryInstallation::Installed { retired } => {
                if root.is_some() {
                    self.root = root;
                }
                self.position = position;
                self.next_occurrence = end_occurrence;
                self.next_child += 1; // <= next_occurrence, already checked
                self.source_bytes = source_bytes;
                self.next_continuation = header.next;
                self.next_sequence = if header.next.is_some() {
                    header.sequence.checked_next()
                } else {
                    None
                };
                if header.next.is_none() {
                    self.final_sequence = Some(header.sequence);
                }
                ClosedBlockInstallation::Installed { retired }
            }
            DirectoryInstallation::Retry(segment) => {
                self.pending = Some(Prepared {
                    segment,
                    root,
                    position,
                    end_occurrence,
                    source_bytes,
                    header,
                });
                ClosedBlockInstallation::Retry
            }
            DirectoryInstallation::Rejected(reason) => {
                directory.abandon(request);
                ClosedBlockInstallation::Rejected(reason)
            }
        }
    }

    /// Only actually installed sequential semantic windows count, even when
    /// later evicted. This is a receipt for the supported fixture subset,
    /// not native provider-end attestation, refetch capability or Complete.
    pub fn coverage(
        &self,
        transaction: &DocumentTransaction,
        structural: AcceptedDocumentCoverage,
    ) -> Result<ClosedSemanticCoverage, Rejection> {
        if !Arc::ptr_eq(&self.state, &transaction.state) {
            return Err(Rejection::Stale);
        }
        self.state.validate(&transaction.sink)?;
        let final_sequence = self.final_sequence.ok_or(Rejection::InvalidChunk)?;
        let proof = structural.proof();
        if self.pending.is_some()
            || self.next_sequence.is_some()
            || structural.final_sequence() != final_sequence
            || proof.key() != self.state.key
            || proof.nodes() != self.next_occurrence
            || proof.utf8_bytes() != self.source_bytes
        {
            return Err(Rejection::InvalidChunk);
        }
        Ok(ClosedSemanticCoverage {
            key: self.state.key,
            nodes: self.next_occurrence,
            source_utf8_bytes: self.source_bytes,
            position: self.position,
            final_sequence,
        })
    }
}

fn append_field(node: &mut AomNode, field: DocumentTextField, text: &str) -> Result<(), Rejection> {
    let value = match field {
        DocumentTextField::Name => &mut node.name,
        DocumentTextField::Text => &mut node.text,
        DocumentTextField::Value => &mut node.value,
    };
    let value = value.get_or_insert_with(String::new);
    if value
        .len()
        .checked_add(text.len())
        .is_none_or(|len| len > CLOSED_BLOCK_MAX_FIELD)
    {
        return Err(Rejection::Unsupported);
    }
    value
        .try_reserve_exact(text.len())
        .map_err(|_| Rejection::WouldBlock)?;
    if value.capacity() > CLOSED_BLOCK_MAX_FIELD {
        return Err(Rejection::Unsupported);
    }
    value.push_str(text);
    Ok(())
}

/// Existing AOM assembly only, not a role interpreter. All dynamic work is
/// under build credit; no full document allocation and no giant field copy.
fn assemble(
    page: &AdmittedDocumentPage,
    first: bool,
) -> Result<(Option<AomNode>, AomNode), Rejection> {
    let mut root = None;
    let mut block = None;
    let mut stack: Vec<(u64, AomNode)> = Vec::new();
    stack
        .try_reserve_exact(CLOSED_BLOCK_MAX_NODES)
        .map_err(|_| Rejection::WouldBlock)?;
    for (index, record) in page.records().iter().enumerate() {
        match *record {
            DocumentPageRecord::Enter(enter) => {
                let header = page
                    .aom_headers()
                    .iter()
                    .find(|header| {
                        header.occurrence == enter.occurrence
                            && header.object == enter.position.object
                    })
                    .ok_or(Rejection::InvalidChunk)?;
                let node = header.node.clone();
                if enter.occurrence == 0 {
                    if !first || root.is_some() {
                        return Err(Rejection::InvalidChunk);
                    }
                    root = Some(node);
                } else {
                    if stack.len() >= CLOSED_BLOCK_MAX_NODES {
                        return Err(Rejection::Unsupported);
                    }
                    stack.push((enter.occurrence, node));
                }
            }
            DocumentPageRecord::Fragment {
                occurrence, field, ..
            } => {
                let (_, fragment) = page.fragment_at(index)?;
                let node = if occurrence == 0 {
                    root.as_mut().ok_or(Rejection::InvalidChunk)?
                } else {
                    let (active, node) = stack.last_mut().ok_or(Rejection::InvalidChunk)?;
                    if *active != occurrence {
                        return Err(Rejection::InvalidChunk);
                    }
                    node
                };
                append_field(node, field, fragment.text)?;
            }
            DocumentPageRecord::Leave { occurrence: 0, .. } => {}
            DocumentPageRecord::Leave { occurrence, .. } => {
                let (active, node) = stack.pop().ok_or(Rejection::InvalidChunk)?;
                if active != occurrence {
                    return Err(Rejection::InvalidChunk);
                }
                if let Some((_, parent)) = stack.last_mut() {
                    if parent.children.len() >= CLOSED_BLOCK_MAX_NODES {
                        return Err(Rejection::Unsupported);
                    }
                    parent
                        .children
                        .try_reserve_exact(1)
                        .map_err(|_| Rejection::WouldBlock)?;
                    parent.children.push(node);
                } else if block.replace(node).is_some() {
                    return Err(Rejection::Unsupported);
                }
            }
        }
    }
    if !stack.is_empty() || first != root.is_some() {
        return Err(Rejection::InvalidChunk);
    }
    Ok((root, block.ok_or(Rejection::Unsupported)?))
}
