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
    original_nodes: Option<OriginalNodeMap>,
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

    /// Advisory validation of the already issued host request before
    /// handing it to the original native owner. No allocation, claim,
    /// replacement serial, or native authority is granted here.
    /// The existing reserve operation remains the sole acquisition claim.
    pub fn validate_unclaimed_closed_refetch(
        &self,
        transaction: &DocumentTransaction,
        request: ClosedRefetchRequest,
    ) -> Result<(), Rejection> {
        self.validate(transaction)?;
        if !self.closed_mode {
            return Err(Rejection::Unsupported);
        }
        if self.demand != Some(request.request)
            || !self.entries.iter().any(|entry| {
                entry.resident.is_none()
                    && entry.descriptor() == Some(request.descriptor)
                    && entry.closed_digest.is_some()
            })
        {
            return Err(Rejection::Stale);
        }
        if self.demand_claimed {
            return Err(Rejection::WouldBlock);
        }
        self.validate(transaction)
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
        self.validate_unclaimed_closed_refetch(transaction, request)?;
        let entry = self
            .entries
            .iter()
            .find(|entry| {
                entry.resident.is_none() && entry.descriptor() == Some(request.descriptor)
            })
            .ok_or(Rejection::Stale)?;
        let digest = entry.closed_digest.ok_or(Rejection::Stale)?;
        let original_nodes = entry.original_nodes;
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
            original_nodes,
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
        // A misrouted pending result must not withdraw a numerically
        // equal request belonging to another original transfer/runtime.
        if !Arc::ptr_eq(&self.state, &transaction.state)
            || !Arc::ptr_eq(&self.state, &pending.segment.pending.state)
        {
            return ClosedRefetchInstallation::Rejected(Rejection::Stale);
        }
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

    /// The original scratch pool, not an extra reservation. Native backing
    /// must retain its actual leases until release.
    pub fn scratch_pool(&mut self) -> Result<DocumentScratchPool, Rejection> {
        self.acquisition.scratch_pool()
    }

    pub async fn revoked(&self) -> DocumentTerminal {
        self.acquisition
            .worker
            .0
            .wait_revoked(&self.acquisition.sink)
            .await
    }

    /// Retain the actual owner-acquired root under the original reservations.
    /// The independent native permission observation is explicit in the new
    /// path. Staging itself does not validate or authorize publication.
    pub fn stage(
        self,
        observation: ClosedRefetchObservation,
        permission: Permission,
        root: okur_core::AomNode,
    ) -> ClosedRefetchWork {
        self.stage_inner(observation, permission, root, None)
    }

    pub fn stage_table(
        self,
        observation: ClosedRefetchObservation,
        permission: Permission,
        root: okur_core::AomNode,
        context: okur_core::linearize::TableColumnContext,
    ) -> ClosedRefetchWork {
        self.stage_inner(observation, permission, root, Some(context))
    }

    fn stage_inner(
        self,
        observation: ClosedRefetchObservation,
        permission: Permission,
        root: okur_core::AomNode,
        context: Option<okur_core::linearize::TableColumnContext>,
    ) -> ClosedRefetchWork {
        ClosedRefetchWork {
            raw: Some(RawRefetch {
                root,
                context,
                observation,
                permission,
            }),
            rendered: None,
            credit: Some(self),
        }
    }

    /// Compatibility fixture API. A Busy return still consumes this
    /// legacy call; native owners needing retry must use stage/try_finish.
    /// Original C1 permission remains validated by the common credit.
    pub fn finish(
        self,
        observation: ClosedRefetchObservation,
        root: okur_core::AomNode,
    ) -> Result<PendingClosedRefetch, Rejection> {
        self.stage(observation, Permission::Granted, root)
            .try_finish()
    }

    pub fn finish_table(
        self,
        observation: ClosedRefetchObservation,
        root: okur_core::AomNode,
        context: okur_core::linearize::TableColumnContext,
    ) -> Result<PendingClosedRefetch, Rejection> {
        self.stage_table(observation, Permission::Granted, root, context)
            .try_finish()
    }
}

struct RawRefetch {
    root: okur_core::AomNode,
    context: Option<okur_core::linearize::TableColumnContext>,
    observation: ClosedRefetchObservation,
    permission: Permission,
}

struct RenderedRefetch {
    buffer: VirtualBuffer,
    row: Option<PublishedTableRow>,
    retained: usize,
}

/// Original result and reservations stay together across early and late
/// Busy. Drop payloads before the corresponding credit; no cloning of
/// native data or semantic windows. Only exact pending installation can
/// publish the rendered result. This is not native authority.
pub struct ClosedRefetchWork {
    raw: Option<RawRefetch>,
    rendered: Option<RenderedRefetch>,
    credit: Option<ClosedRefetchCredit>,
}

impl ClosedRefetchWork {
    fn discard(&mut self) {
        self.raw = None;
        self.rendered = None;
        self.credit = None;
    }

    pub fn request(&self) -> Option<ClosedRefetchRequest> {
        self.credit.as_ref().map(ClosedRefetchCredit::request)
    }

    pub fn validate(&self) -> Result<(), Rejection> {
        self.credit.as_ref().ok_or(Rejection::Stale)?.validate()
    }

    /// Prepare the existing bounded semantic window once. Retained input
    /// is preserved on preflight Busy; rendered state survives final Busy.
    pub fn prepare(&mut self) -> Result<(), Rejection> {
        let result = self.prepare_inner();
        if matches!(result, Err(reason) if reason != Rejection::WouldBlock) {
            self.discard();
        }
        result
    }

    fn prepare_inner(&mut self) -> Result<(), Rejection> {
        let credit = self.credit.as_ref().ok_or(Rejection::Stale)?;
        credit.validate()?;
        if self.rendered.is_some() {
            return Ok(());
        }
        let raw = self.raw.as_ref().ok_or(Rejection::Stale)?;
        let observation = &raw.observation;
        let root = &raw.root;
        let context = &raw.context;
        if raw.permission != Permission::Granted {
            return Err(Rejection::Protected);
        }
        let key = credit.request.request.key;
        if observation.source != key.source
            || observation.range != credit.request.descriptor.anchor.range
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
        let shape = inspect_closed_document_block(root).map_err(|_| Rejection::Unsupported)?;
        let retained = crate::event_budget::retained_aom_bytes(root, credit.allowance().bytes())
            .and_then(|bytes| bytes.checked_add(CREDIT_OVERHEAD))
            .ok_or(Rejection::InvalidChunk)?;
        if !credit.allowance().accepts(shape.nodes, retained) {
            return Err(Rejection::InvalidChunk);
        }
        let retained = retained
            .checked_add(match context {
                Some(context) => context
                    .retained_heap_bytes()
                    .ok_or(Rejection::InvalidChunk)?,
                None => 0,
            })
            .ok_or(Rejection::InvalidChunk)?;
        if !credit.allowance().accepts(shape.nodes, retained) {
            return Err(Rejection::InvalidChunk);
        }
        let actual_digest = match (context, credit.request.descriptor.table_request) {
            (Some(context), Some(_)) => table_digest(root, context)?,
            (None, None) => closed_digest(root)?,
            _ => return Err(Rejection::InvalidChunk),
        };
        if actual_digest != credit.digest {
            // Same-length changes also reject. Do not refresh the original
            // revision or descriptor on receipt. Require owner resolution.
            return Err(Rejection::Stale);
        }
        credit.validate()?;
        let request = credit.request;
        let RawRefetch { root, context, .. } = self.raw.take().ok_or(Rejection::Stale)?;
        let (buffer, row) = if let Some(piece) = request.descriptor.list_request {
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
            (window.buffer, None)
        } else if let Some(piece) = request.descriptor.region_path_request {
            let window = okur_core::linearize::build_region_path_window_with_table(
                root,
                piece,
                context.as_ref(),
            )
            .map_err(|_| Rejection::Unsupported)?;
            let extents = request
                .descriptor
                .region_path_closed
                .ok_or(Rejection::InvalidChunk)?;
            for ((step, boundary), extent) in piece
                .steps
                .iter()
                .zip(window.boundaries.iter())
                .zip(extents.iter())
            {
                match (step, boundary.close, extent) {
                    (Some(step), Some((line, end)), Some(closed))
                        if step.region_id == closed.region_id
                            && request.descriptor.start.utf8.checked_add(line as u64)
                                == Some(closed.end_line)
                            && request.descriptor.start.utf8.checked_add(end as u64)
                                == Some(closed.end) => {}
                    (_, None, None) => {}
                    _ => return Err(Rejection::Stale),
                }
            }
            let row = if let Some(row) = window.table {
                let table = request
                    .descriptor
                    .table_request
                    .ok_or(Rejection::InvalidChunk)?;
                if piece.table != Some(table) || row.table_id != table.table_id {
                    return Err(Rejection::InvalidChunk);
                }
                match (row.close, request.descriptor.table_closed) {
                    (Some((line, end)), Some(closed))
                        if closed.table_id == table.table_id
                            && closed.rows == table.rows
                            && closed.cols == table.cols
                            && request.descriptor.start.utf8.checked_add(line as u64)
                                == Some(closed.end_line)
                            && request.descriptor.start.utf8.checked_add(end as u64)
                                == Some(closed.end) => {}
                    (None, None) => {}
                    _ => return Err(Rejection::Stale),
                }
                Some(PublishedTableRow {
                    table_id: row.table_id,
                    aria_grid: row.aria_grid,
                    caption: row.caption,
                    cells: row.cells,
                })
            } else {
                if request.descriptor.table_request.is_some() {
                    return Err(Rejection::InvalidChunk);
                }
                None
            };
            (window.buffer, row)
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
            (window.buffer, None)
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
            (window.buffer, Some(row))
        } else {
            (
                okur_core::linearize::build_closed_document_block(
                    root,
                    request.descriptor.anchor.range.logical_start == 0,
                )
                .map_err(|_| Rejection::Unsupported)?,
                None,
            )
        };
        let start = request.descriptor.start;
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
        let retained = credit.build.credit.measure_retained(
            request.descriptor.anchor.range,
            &buffer,
            row.as_ref(),
        )?;
        self.rendered = Some(RenderedRefetch {
            buffer,
            row,
            retained,
        });
        Ok(())
    }

    /// Busy leaves exactly the original acquired or rendered owner intact.
    /// Other failures retire this work; the directory demand is abandoned by
    /// its caller. No new native read or rerender is necessary after Busy.
    pub fn try_finish(&mut self) -> Result<PendingClosedRefetch, Rejection> {
        let result = self.finish_inner();
        if matches!(result, Err(reason) if reason != Rejection::WouldBlock) {
            self.discard();
        }
        result
    }

    fn finish_inner(&mut self) -> Result<PendingClosedRefetch, Rejection> {
        self.prepare_inner()?;
        self.validate()?;
        let RenderedRefetch {
            buffer,
            row,
            retained,
        } = self.rendered.take().ok_or(Rejection::Stale)?;
        let ClosedRefetchCredit {
            request,
            acquisition,
            build,
            digest,
            original_nodes,
        } = self.credit.take().ok_or(Rejection::Stale)?;
        let mut segment = RequestedDocumentSegment {
            request: build.request,
            pending: build.credit.seal_measured(
                request.descriptor.anchor.range,
                buffer,
                row,
                retained,
            ),
        };
        let sealed = Arc::get_mut(&mut segment.pending.segment).ok_or(Rejection::InvalidChunk)?;
        let start = request.descriptor.start;
        let end = request.descriptor.end;
        sealed.closed_position = Some(start);
        sealed.closed_end = Some(end);
        sealed.closed_extent = Some(request.descriptor.extent);
        sealed.closed_sequence = Some(request.descriptor.extent.last.sequence);
        sealed.closed_digest = Some(digest);
        sealed.original_nodes = original_nodes;
        sealed.list_request = request.descriptor.list_request;
        sealed.list_closed = request.descriptor.list_closed;
        sealed.table_request = request.descriptor.table_request;
        sealed.table_closed = request.descriptor.table_closed;
        sealed.region_request = request.descriptor.region_request;
        sealed.region_closed = request.descriptor.region_closed;
        sealed.region_path_request = request.descriptor.region_path_request;
        sealed.region_path_closed = request.descriptor.region_path_closed;
        sealed.compact_closed_charge();
        drop(acquisition);
        Ok(PendingClosedRefetch { request, segment })
    }
}
