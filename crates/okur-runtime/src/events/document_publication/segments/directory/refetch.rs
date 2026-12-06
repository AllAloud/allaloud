//! Isolated bounded rich-window refetch consumer. A fresh owner query must
//! resolve the original native revision/range independently. Stored forward
//! continuations are NOT reusable tokens. This seam does not itself perform
//! a native query, establish native ownership, or qualify production refetch.
use super::*;
use okur_core::linearize::{
    inspect_closed_document_block, CLOSED_BLOCK_RETAINED_RESERVATION,
    CLOSED_BLOCK_SCRATCH_RESERVATION,
};
use okur_core::semantic_contract::{RevisionRef, ScopeState};
use sha2::{Digest, Sha256};

/// In-memory canonical AOM equality guard for the supported closed subset.
/// Only called under a reserved build scratch allowance. The bounded input
/// preflight precedes serialization. No content or digest is logged or spilled.
pub(super) fn closed_digest(root: &okur_core::AomNode) -> Result<[u8; 32], Rejection> {
    inspect_closed_document_block(root).map_err(|_| Rejection::Unsupported)?;
    // Non-finite native numeric values cannot be represented losslessly by JSON.
    fn finite(node: &okur_core::AomNode) -> bool {
        [node.value_min, node.value_max, node.value_now]
            .into_iter()
            .flatten()
            .all(f64::is_finite)
            && node.children.iter().all(finite)
    }
    if !finite(root) {
        return Err(Rejection::Unsupported);
    }
    let mut canonical = serde_json::to_value(root).map_err(|_| Rejection::InvalidChunk)?;
    canonical.sort_all_objects();
    struct HashWriter(Sha256);
    impl std::io::Write for HashWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.update(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut writer = HashWriter(Sha256::new());
    serde_json::to_writer(&mut writer, &canonical).map_err(|_| Rejection::InvalidChunk)?;
    Ok(writer.0.finalize().into())
}

pub(super) fn table_digest(
    root: &okur_core::AomNode,
    context: &okur_core::linearize::TableColumnContext,
) -> Result<[u8; 32], Rejection> {
    let mut digest = Sha256::new();
    digest.update(closed_digest(root)?);
    digest.update((context.headers().len() as u64).to_le_bytes());
    for header in context.headers() {
        match header {
            Some(text) => {
                digest.update([1]);
                digest.update((text.len() as u64).to_le_bytes());
                digest.update(text.as_bytes());
            }
            None => digest.update([0]),
        }
    }
    Ok(digest.finalize().into())
}

/// A demand selected by the existing directory, not a provider token.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClosedRefetchRequest {
    request: DocumentWindowRequest,
    descriptor: ClosedWindowDescriptor,
}
impl ClosedRefetchRequest {
    pub fn descriptor(self) -> ClosedWindowDescriptor {
        self.descriptor
    }
    pub fn revision(self) -> RevisionRef {
        self.request.key.root
    }
    pub fn source(self) -> SourceRef {
        self.request.key.source
    }
}

/// Independent native observations required from the registered owner
/// immediately before and after a fresh bounded query. Do not echo request
/// fields as observations. The synthetic tests supply fixture observations;
/// production adapter evidence is still required.
pub struct ClosedRefetchObservation {
    pub source: SourceRef,
    pub before: ScopeState,
    pub after: ScopeState,
    pub range: DocumentSegmentRange,
    pub sensitivity: Sensitivity,
}

/// Uses the same real ingress slot/byte, cache, scratch and worker leases as
/// forward acquisition, plus independent existing build credit. The ordinary
/// sequential credit is private and cannot be admitted or advance order.
pub struct ClosedRefetchCredit {
    request: ClosedRefetchRequest,
    digest: [u8; 32],
    acquisition: DocumentCredit,
    build: RequestedDocumentBuild,
}

pub struct PendingClosedRefetch {
    request: ClosedRefetchRequest,
    segment: RequestedDocumentSegment,
}

#[allow(clippy::large_enum_variant)]
pub enum ClosedRefetchInstallation {
    Installed,
    Retry(PendingClosedRefetch),
    Rejected(Rejection),
}

impl DocumentDirectory {
    /// Only an actually evicted committed extent may be requested. Unknown
    /// coverage requires a fresh snapshot, never a guessed native range.
    pub fn request_closed_refetch(
        &mut self,
        transaction: &DocumentTransaction,
        descriptor: ClosedWindowDescriptor,
    ) -> Result<ClosedRefetchRequest, Rejection> {
        self.validate(transaction)?;
        if !self.closed_mode {
            return Err(Rejection::Unsupported);
        }
        if self.next_request().is_some() {
            return Err(Rejection::WouldBlock);
        }
        if !self.entries.iter().any(|entry| {
            entry.resident.is_none()
                && entry.descriptor() == Some(descriptor)
                && entry.closed_digest.is_some()
        }) {
            return Err(Rejection::Stale);
        }
        let request = self.request_inner(
            transaction,
            descriptor.anchor,
            DocumentWindowPriority::Demand,
            true,
        )?;
        Ok(ClosedRefetchRequest {
            request,
            descriptor,
        })
    }

    pub fn abandon_closed_refetch(&mut self, request: ClosedRefetchRequest) -> bool {
        self.abandon(request.request)
    }

    /// Reserve before the fresh native query. The caller must fit its
    /// acquisition/decoded copies into the actual allowance and scratch.
    pub fn reserve_closed_refetch(
        &mut self,
        transaction: &DocumentTransaction,
        request: ClosedRefetchRequest,
        allowance: DocumentPageAllowance,
        scratch_bytes: usize,
    ) -> Result<ClosedRefetchCredit, Rejection> {
        self.validate(transaction)?;
        if self.next_request() != Some(request.request) {
            return Err(Rejection::Stale);
        }
        let digest = self
            .entries
            .iter()
            .find(|entry| {
                entry.resident.is_none() && entry.descriptor() == Some(request.descriptor)
            })
            .and_then(|entry| entry.closed_digest)
            .ok_or(Rejection::Stale)?;
        // Reserve using the common carrier without issuing any old native
        // continuation. Its internal sequence is never an admission key.
        let acquisition =
            transaction.reserve_acquisition(allowance, scratch_bytes, Sequence::FIRST, None)?;
        let build = self.reserve_build_inner(
            transaction,
            request.request,
            CLOSED_BLOCK_RETAINED_RESERVATION,
            CLOSED_BLOCK_SCRATCH_RESERVATION,
            true,
        )?;
        Ok(ClosedRefetchCredit {
            request,
            digest,
            acquisition,
            build,
        })
    }

    /// Only replace the exact still-evicted entry. If metadata was forgotten
    /// or a request abandoned, a late result cannot recreate that coverage.
    pub fn install_closed_refetch(
        &mut self,
        transaction: &DocumentTransaction,
        pending: PendingClosedRefetch,
    ) -> ClosedRefetchInstallation {
        let request = pending.request;
        if !self
            .entries
            .iter()
            .any(|entry| entry.resident.is_none() && entry.descriptor() == Some(request.descriptor))
        {
            self.abandon(request.request);
            return ClosedRefetchInstallation::Rejected(Rejection::Stale);
        }
        match self.install_inner(transaction, pending.segment, true) {
            DirectoryInstallation::Installed { retired: None } => {
                ClosedRefetchInstallation::Installed
            }
            DirectoryInstallation::Installed { retired: Some(_) } => {
                ClosedRefetchInstallation::Rejected(Rejection::InvalidChunk)
            }
            DirectoryInstallation::Retry(segment) => {
                ClosedRefetchInstallation::Retry(PendingClosedRefetch { request, segment })
            }
            DirectoryInstallation::Rejected(reason) => {
                self.abandon(request.request);
                ClosedRefetchInstallation::Rejected(reason)
            }
        }
    }
}

impl ClosedRefetchCredit {
    pub fn request(&self) -> ClosedRefetchRequest {
        self.request
    }
    pub fn validate(&self) -> Result<(), Rejection> {
        self.acquisition.validate()
    }
    pub fn allowance(&self) -> DocumentPageAllowance {
        self.acquisition.allowance()
    }
    pub fn scratch_bytes(&self) -> usize {
        self.acquisition.request().scratch_bytes
    }

    /// A fresh independently acquired bounded AOM unit, including original
    /// root context. Hash equality is an additional content check, not proof
    /// of native range/identity. Caller must not build a whole native tree.
    pub fn finish(
        self,
        observation: ClosedRefetchObservation,
        root: okur_core::AomNode,
    ) -> Result<PendingClosedRefetch, Rejection> {
        self.finish_inner(observation, root, None)
    }

    /// Fresh owner-observed column context, under the same original query
    /// credit; the original digest includes exact header/absence evidence.
    pub fn finish_table(
        self,
        observation: ClosedRefetchObservation,
        root: okur_core::AomNode,
        context: okur_core::linearize::TableColumnContext,
    ) -> Result<PendingClosedRefetch, Rejection> {
        self.finish_inner(observation, root, Some(context))
    }

    fn finish_inner(
        self,
        observation: ClosedRefetchObservation,
        root: okur_core::AomNode,
        context: Option<okur_core::linearize::TableColumnContext>,
    ) -> Result<PendingClosedRefetch, Rejection> {
        self.validate()?;
        let key = self.request.request.key;
        if observation.source != key.source
            || observation.range != self.request.descriptor.anchor.range
        {
            return Err(Rejection::Stale);
        }
        if observation.sensitivity != Sensitivity::Ordinary {
            return Err(Rejection::Protected);
        }
        for state in [&observation.before, &observation.after] {
            key.validate(state, observation.sensitivity)
                .map_err(|_| Rejection::Stale)?;
        }
        let shape = inspect_closed_document_block(&root).map_err(|_| Rejection::Unsupported)?;
        let retained = crate::event_budget::retained_aom_bytes(&root, self.allowance().bytes())
            .and_then(|bytes| bytes.checked_add(CREDIT_OVERHEAD))
            .ok_or(Rejection::InvalidChunk)?;
        if !self.allowance().accepts(shape.nodes, retained) {
            return Err(Rejection::InvalidChunk);
        }
        let actual_digest = match (&context, self.request.descriptor.table_request) {
            (Some(context), Some(_)) => table_digest(&root, context)?,
            (None, None) => closed_digest(&root)?,
            _ => return Err(Rejection::InvalidChunk),
        };
        let retained = retained
            .checked_add(match &context {
                Some(context) => context
                    .retained_heap_bytes()
                    .ok_or(Rejection::InvalidChunk)?,
                None => 0,
            })
            .ok_or(Rejection::InvalidChunk)?;
        if !self.allowance().accepts(shape.nodes, retained) {
            return Err(Rejection::InvalidChunk);
        }
        if actual_digest != self.digest {
            // Same-length changes also reject. Do not refresh the original
            // revision or descriptor on receipt. Require owner resolution.
            return Err(Rejection::Stale);
        }
        self.validate()?;
        let ClosedRefetchCredit {
            request,
            acquisition,
            build,
            digest,
        } = self;
        let mut segment = if let Some(piece) = request.descriptor.list_request {
            let window = okur_core::linearize::build_list_window(root, piece)
                .map_err(|_| Rejection::Unsupported)?;
            match (window.boundary.close, request.descriptor.list_closed) {
                (Some(local), Some(closed))
                    if closed.list_id == window.boundary.list_id
                        && request.descriptor.start.utf8.checked_add(local as u64)
                            == Some(closed.end_line)
                        && closed.end == request.descriptor.end.utf8 => {}
                (None, None) => {}
                _ => return Err(Rejection::Stale),
            }
            build.finish(window.buffer)?
        } else if let Some(piece) = request.descriptor.region_request {
            let window = okur_core::linearize::build_region_window(root, piece)
                .map_err(|_| Rejection::Unsupported)?;
            match (window.close, request.descriptor.region_closed) {
                (Some(local), Some(closed))
                    if closed.region_id == piece.region_id
                        && request.descriptor.start.utf8.checked_add(local as u64)
                            == Some(closed.end_line)
                        && closed.end == request.descriptor.end.utf8 => {}
                (None, None) => {}
                _ => return Err(Rejection::Stale),
            }
            build.finish(window.buffer)?
        } else if let Some(piece) = request.descriptor.table_request {
            let context = context.ok_or(Rejection::InvalidChunk)?;
            let window = okur_core::linearize::build_table_row_window(root, piece, &context)
                .map_err(|_| Rejection::Unsupported)?;
            match (window.close, request.descriptor.table_closed) {
                (Some(local), Some(closed))
                    if closed.table_id == window.table_id
                        && request.descriptor.start.utf8.checked_add(local as u64)
                            == Some(closed.end_line)
                        && closed.end == request.descriptor.end.utf8 => {}
                (None, None) => {}
                _ => return Err(Rejection::Stale),
            }
            let row = PublishedTableRow {
                table_id: window.table_id,
                aria_grid: window.aria_grid,
                caption: window.caption,
                cells: window.cells,
            };
            let pending = build.credit.finish_with_row(
                build.request.anchor.range,
                window.buffer,
                Some(row),
            )?;
            RequestedDocumentSegment {
                request: build.request,
                pending,
            }
        } else {
            build.build_closed_block(root, request.descriptor.anchor.range.logical_start == 0)?
        };
        acquisition.validate()?;
        let sealed = Arc::get_mut(&mut segment.pending.segment).ok_or(Rejection::InvalidChunk)?;
        let start = request.descriptor.start;
        let buffer = sealed.buffer();
        let end = okur_core::linearize::ClosedBlockPosition {
            utf8: start
                .utf8
                .checked_add(buffer.text.len() as u64)
                .ok_or(Rejection::InvalidChunk)?,
            lines: start
                .lines
                .checked_add(buffer.lines.len() as u64)
                .ok_or(Rejection::InvalidChunk)?,
            words: start
                .words
                .checked_add(buffer.words.len() as u64)
                .ok_or(Rejection::InvalidChunk)?,
            paragraphs: start
                .paragraphs
                .checked_add(buffer.paragraphs.len() as u64)
                .ok_or(Rejection::InvalidChunk)?,
            sentences: start
                .sentences
                .checked_add(buffer.sentence_count() as u64)
                .ok_or(Rejection::InvalidChunk)?,
        };
        if end != request.descriptor.end {
            return Err(Rejection::Stale);
        }
        sealed.closed_position = Some(start);
        sealed.closed_end = Some(end);
        sealed.closed_extent = Some(request.descriptor.extent);
        sealed.closed_sequence = Some(request.descriptor.extent.last.sequence);
        sealed.closed_digest = Some(digest);
        sealed.list_request = request.descriptor.list_request;
        sealed.list_closed = request.descriptor.list_closed;
        sealed.table_request = request.descriptor.table_request;
        sealed.table_closed = request.descriptor.table_closed;
        sealed.region_request = request.descriptor.region_request;
        sealed.region_closed = request.descriptor.region_closed;
        sealed.compact_closed_charge();
        drop(acquisition);
        Ok(PendingClosedRefetch { request, segment })
    }
}
