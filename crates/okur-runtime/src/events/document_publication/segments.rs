//! Immutable existing-VirtualBuffer segment ownership. No alternate semantic
//! engine. A bounded linearizer still has to produce valid context-complete
//! windows; do not call the current whole-tree builder in production here.
mod directory;
pub use directory::*;

use super::*;
use okur_core::semantic_contract::ObjectRef;
use okur_core::VirtualBuffer;

const MAX_BUILDS: usize = 4;
const ARC_OVERHEAD: usize = 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DocumentSegmentRange {
    pub first: ObjectRef,
    pub logical_start: u64,
    pub logical_end: u64,
}

struct BuildWorker {
    owner: Arc<QueueBudget>,
}
impl Drop for BuildWorker {
    fn drop(&mut self) {
        self.owner
            .document_cache
            .builds
            .fetch_sub(1, Ordering::AcqRel);
        self.owner.document_wake.notify_one();
    }
}

/// Cache credit for all build-retained and temporary allocations. It remains
/// charged while the builder is active or a completed result is uninstalled.
/// Do not treat this reservation as proof that an unbounded builder is safe.
pub struct DocumentBuildCredit {
    state: Arc<TransferState>,
    sink: EventSink,
    retained: CacheLease,
    _scratch: CacheLease,
    _worker: BuildWorker,
}

impl DocumentTransaction {
    pub fn reserve_segment_build(
        &self,
        retained_bytes: usize,
        scratch_bytes: usize,
    ) -> Result<DocumentBuildCredit, Rejection> {
        self.state.validate(&self.sink)?;
        if retained_bytes == 0
            || retained_bytes
                .checked_add(scratch_bytes)
                .is_none_or(|total| total > DOCUMENT_CACHE_BYTES)
        {
            return Err(Rejection::InvalidChunk);
        }
        let owner = &self.state._lease.0;
        owner
            .document_cache
            .builds
            .try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                old.checked_add(1).filter(|next| *next <= MAX_BUILDS)
            })
            .map_err(|_| Rejection::WouldBlock)?;
        let worker = BuildWorker {
            owner: owner.clone(),
        };
        let retained = CacheBudget::reserve(owner, retained_bytes)?;
        let scratch = CacheBudget::reserve(owner, scratch_bytes)?;
        self.state.validate(&self.sink)?;
        Ok(DocumentBuildCredit {
            state: self.state.clone(),
            sink: self.sink.clone(),
            retained,
            _scratch: scratch,
            _worker: worker,
        })
    }
}

impl DocumentBuildCredit {
    pub fn validate(&self) -> Result<(), Rejection> {
        self.state.validate(&self.sink)
    }

    /// Fixture-only closed rich block path. The existing AOM input must have
    /// been acquired under the original credit. This checks strict finite
    /// shape before entering the existing builder and uses conservative
    /// provisional retained/scratch reservations, not measured RSS proof.
    pub fn build_closed_block(
        self,
        range: DocumentSegmentRange,
        root: okur_core::AomNode,
        include_title: bool,
    ) -> Result<PendingDocumentSegment, Rejection> {
        use okur_core::linearize::{
            build_closed_document_block, inspect_closed_document_block,
            CLOSED_BLOCK_RETAINED_RESERVATION, CLOSED_BLOCK_SCRATCH_RESERVATION,
        };
        self.validate()?;
        if self.retained.bytes < CLOSED_BLOCK_RETAINED_RESERVATION
            || self._scratch.bytes < CLOSED_BLOCK_SCRATCH_RESERVATION
        {
            return Err(Rejection::InvalidChunk);
        }
        inspect_closed_document_block(&root).map_err(|_| Rejection::Unsupported)?;
        if crate::event_budget::retained_aom_bytes(&root, self._scratch.bytes).is_none() {
            return Err(Rejection::InvalidChunk);
        }
        let buffer =
            build_closed_document_block(root, include_title).map_err(|_| Rejection::Unsupported)?;
        self.finish(range, buffer)
    }

    /// Seal an already bounded, exclusively-owned window from the existing
    /// VirtualBuffer linearizer. The producer must reserve construction
    /// copies/scratch before doing the work and prove semantic boundaries.
    /// This post-build check alone is not a pre-allocation bound.
    pub fn finish(
        self,
        range: DocumentSegmentRange,
        buffer: VirtualBuffer,
    ) -> Result<PendingDocumentSegment, Rejection> {
        self.finish_with_row(range, buffer, None)
    }

    fn finish_with_row(
        self,
        range: DocumentSegmentRange,
        buffer: VirtualBuffer,
        row: Option<PublishedTableRow>,
    ) -> Result<PendingDocumentSegment, Rejection> {
        self.validate()?;
        let retained = self.measure_retained(range, &buffer, row.as_ref())?;
        self.validate()?;
        Ok(self.seal_measured(range, buffer, row, retained))
    }

    // Pure bounded capacity check. The caller holds the actual original
    // build reservations and must perform the original final live fence.
    fn measure_retained(
        &self,
        range: DocumentSegmentRange,
        buffer: &VirtualBuffer,
        row: Option<&PublishedTableRow>,
    ) -> Result<usize, Rejection> {
        if range.logical_start >= range.logical_end
            || !range.first.belongs_to(self.state.key.scope)
            || !buffer.segment_indices_ready()
        {
            return Err(Rejection::InvalidChunk);
        }
        let Some(page) = buffer.page() else {
            return Err(Rejection::InvalidChunk);
        };
        // A cloned shared page would require ownership accounting outside
        // this candidate. Require a unique AOM owner instead of double charge.
        if Arc::strong_count(page) != 1 {
            return Err(Rejection::InvalidChunk);
        }
        let retained = buffer
            .retained_buffer_bytes()
            .and_then(|bytes| {
                bytes.checked_add(crate::event_budget::retained_aom_bytes(
                    page,
                    self.retained.bytes,
                )?)
            })
            .and_then(|bytes| {
                bytes.checked_add(
                    std::mem::size_of::<PublishedDocumentSegment>()
                        .checked_sub(std::mem::size_of::<VirtualBuffer>())?,
                )
            })
            .and_then(|bytes| {
                bytes.checked_add(match row {
                    Some(row) => row.retained_heap_bytes()?,
                    None => 0,
                })
            })
            .and_then(|bytes| bytes.checked_add(ARC_OVERHEAD))
            .and_then(|bytes| bytes.checked_add(std::mem::size_of::<TransferState>()))
            .and_then(|bytes| bytes.checked_add(ARC_OVERHEAD))
            .ok_or(Rejection::InvalidChunk)?;
        if retained > self.retained.bytes {
            return Err(Rejection::InvalidChunk);
        }
        Ok(retained)
    }

    // Only called with the measured, unique, already-reserved buffer after
    // the final live validation. Installation has its own independent fence.
    fn seal_measured(
        self,
        range: DocumentSegmentRange,
        buffer: VirtualBuffer,
        row: Option<PublishedTableRow>,
        retained: usize,
    ) -> PendingDocumentSegment {
        let DocumentBuildCredit {
            state,
            retained: lease,
            _worker: worker,
            ..
        } = self;
        PendingDocumentSegment {
            state: state.clone(),
            _worker: worker,
            segment: Arc::new(PublishedDocumentSegment {
                state: Arc::downgrade(&state),
                range,
                buffer,
                retained,
                closed_position: None,
                closed_sequence: None,
                closed_extent: None,
                closed_end: None,
                closed_digest: None,
                original_nodes: None,
                list_request: None,
                list_closed: None,
                table_request: None,
                table_closed: None,
                region_request: None,
                region_closed: None,
                region_path_request: None,
                region_path_closed: None,
                table_row: row,
                _lease: lease,
            }),
        }
    }
}

/// Identity from an actual original admitted Enter record. Semantic node
/// IDs are not native object tokens. These coordinates remain read-only
/// even after a digest-matching refetch, and cannot authorize an action.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OriginalDocumentNode {
    pub node_id: usize,
    pub object: ObjectRef,
    pub occurrence: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct OriginalNodeMap {
    entries: [Option<OriginalDocumentNode>; okur_core::linearize::CLOSED_BLOCK_MAX_NODES],
}
impl OriginalNodeMap {
    fn new() -> Self {
        Self {
            entries: [None; okur_core::linearize::CLOSED_BLOCK_MAX_NODES],
        }
    }
    fn insert(&mut self, anchor: OriginalDocumentNode) -> Result<(), Rejection> {
        if self.entries.iter().flatten().any(|entry| *entry == anchor) {
            return Ok(());
        }
        let slot = self
            .entries
            .iter_mut()
            .find(|entry| entry.is_none())
            .ok_or(Rejection::Unsupported)?;
        *slot = Some(anchor);
        Ok(())
    }
    fn by_node(&self, id: usize) -> Result<OriginalDocumentNode, Rejection> {
        let mut matches = self
            .entries
            .iter()
            .flatten()
            .filter(|entry| entry.node_id == id);
        let original = *matches.next().ok_or(Rejection::Unsupported)?;
        if matches.next().is_some() {
            return Err(Rejection::Unsupported);
        }
        Ok(original)
    }
    fn by_occurrence(&self, occurrence: u64) -> Option<OriginalDocumentNode> {
        self.entries
            .iter()
            .flatten()
            .find(|entry| entry.occurrence == occurrence)
            .copied()
    }
}

/// Read-only, independently leased window. A pin is not a native action or
/// speech authorization. W2's origin fence is still mandatory.
pub struct PublishedDocumentSegment {
    // Weak identity prevents address reuse without extending the original
    // transfer lease. Its retained allocation is conservatively charged
    // in this pin's measured reservation even after strong owners drain.
    state: Weak<TransferState>,
    range: DocumentSegmentRange,
    buffer: VirtualBuffer,
    retained: usize,
    closed_position: Option<okur_core::linearize::ClosedBlockPosition>,
    closed_sequence: Option<Sequence>,
    closed_extent: Option<ClosedWindowExtent>,
    closed_end: Option<okur_core::linearize::ClosedBlockPosition>,
    closed_digest: Option<[u8; 32]>,
    original_nodes: Option<OriginalNodeMap>,
    list_request: Option<okur_core::linearize::ListWindowRequest>,
    list_closed: Option<okur_core::linearize::ClosedListExtent>,
    table_request: Option<okur_core::linearize::TableWindowRequest>,
    table_closed: Option<okur_core::linearize::ClosedTableExtent>,
    region_request: Option<okur_core::linearize::RegionWindowRequest>,
    region_closed: Option<okur_core::linearize::ClosedRegionExtent>,
    region_path_request: Option<okur_core::linearize::RegionPathRequest>,
    region_path_closed: Option<
        [Option<okur_core::linearize::ClosedRegionExtent>; okur_core::linearize::REGION_PATH_MAX],
    >,
    table_row: Option<PublishedTableRow>,
    _lease: CacheLease,
}
/// Absolute ordered span projection of a streamed region window. Borrow
/// the existing role; never duplicate a large role string or semantic tree.
pub struct GlobalRegionSpan<'a> {
    pub node_id: usize,
    pub role: &'a okur_core::Role,
    pub start: u64,
    pub end: u64,
}

impl PublishedDocumentSegment {
    pub fn range(&self) -> DocumentSegmentRange {
        self.range
    }
    /// Remaining conservative cache reservation, not allocator telemetry.
    pub fn charged_bytes(&self) -> usize {
        self._lease.bytes
    }

    /// Experimental closed-window accounting only. Construction retained
    /// and scratch reservations are unchanged; only a unique sealed window
    /// with eager indexes and its exact metadata can release unused charge.
    /// The twice-capacity estimate and 64 KiB floor are conservative
    /// provisional requested-layout margins, NOT an allocator/RSS proof.
    fn compact_closed_charge(&mut self) {
        if self.closed_extent.is_some()
            && self.closed_end.is_some()
            && self.closed_digest.is_some()
            && self.buffer.segment_indices_ready()
        {
            let charge = self.retained.saturating_mul(2).max(64 * 1024);
            self._lease.reduce_to(charge);
        }
    }

    pub fn retained_estimate(&self) -> usize {
        self.retained
    }
    /// Only the admitted closed-block path establishes these logical bases.
    /// Neither these nor a resident pin grant native action/speech authority.
    pub fn closed_position(&self) -> Option<okur_core::linearize::ClosedBlockPosition> {
        self.closed_position
    }
    pub fn closed_sequence(&self) -> Option<Sequence> {
        self.closed_sequence
    }
    pub fn closed_extent(&self) -> Option<ClosedWindowExtent> {
        self.closed_extent
    }
    pub fn closed_list(&self) -> Option<okur_core::linearize::ClosedListExtent> {
        self.list_closed
    }
    pub fn table_row(&self) -> Option<&PublishedTableRow> {
        self.table_row.as_ref()
    }
    /// Visit the original span order, inserting each actual enclosing
    /// closure immediately after its closing-line span, even when several
    /// ancestors close in one window. The local VirtualBuffer intentionally
    /// does not pretend a span beginning in an older window is local.
    pub fn visit_region_window_spans(
        &self,
        mut emit: impl FnMut(GlobalRegionSpan<'_>),
    ) -> Result<(), Rejection> {
        if self.region_request.is_none() && self.region_path_request.is_none() {
            return Err(Rejection::Unsupported);
        }
        let base = self.closed_position.ok_or(Rejection::InvalidChunk)?.utf8;
        let mut extents = [None; okur_core::linearize::REGION_PATH_MAX];
        if let Some(path) = self.region_path_closed {
            extents = path;
        } else {
            *extents.first_mut().ok_or(Rejection::InvalidChunk)? = self.region_closed;
        }
        // Validate all closing spans before invoking the caller. Fixed-size
        // metadata; no allocation and no partial callback on invalid proof.
        for closed in extents.iter().flatten() {
            let matches = self
                .buffer
                .spans
                .iter()
                .filter(|span| {
                    span.node_id == closed.region_id
                        && base.checked_add(span.start_offset as u64) == Some(closed.end_line)
                        && base.checked_add(span.end_offset as u64) == Some(closed.end)
                })
                .count();
            if matches != 1 || closed.start > closed.end_line {
                return Err(Rejection::InvalidChunk);
            }
        }
        for span in &self.buffer.spans {
            let start = base
                .checked_add(span.start_offset as u64)
                .ok_or(Rejection::InvalidChunk)?;
            let end = base
                .checked_add(span.end_offset as u64)
                .ok_or(Rejection::InvalidChunk)?;
            emit(GlobalRegionSpan {
                node_id: span.node_id,
                role: &span.role,
                start,
                end,
            });
            for closed in extents.iter().flatten().filter(|closed| {
                closed.region_id == span.node_id && closed.end_line == start && closed.end == end
            }) {
                emit(GlobalRegionSpan {
                    node_id: span.node_id,
                    role: &span.role,
                    start: closed.start,
                    end: closed.end,
                });
            }
        }
        Ok(())
    }

    /// All actual nested region closures, outer-to-inner slots.
    pub fn closed_region_path(
        &self,
    ) -> Option<
        &[Option<okur_core::linearize::ClosedRegionExtent>; okur_core::linearize::REGION_PATH_MAX],
    > {
        self.region_path_closed.as_ref()
    }
    pub fn closed_region(&self) -> Option<okur_core::linearize::ClosedRegionExtent> {
        self.region_closed
    }
    pub fn closed_table(&self) -> Option<okur_core::linearize::ClosedTableExtent> {
        self.table_closed
    }
    pub fn buffer(&self) -> &VirtualBuffer {
        &self.buffer
    }
}

/// Original global table row, existing TableCellInfo with window-local
/// offsets. Do not treat it as a complete legacy TableGrid.
pub struct PublishedTableRow {
    pub table_id: usize,
    pub aria_grid: bool,
    pub caption: Option<String>,
    pub cells: Vec<okur_core::buffer::TableCellInfo>,
}
impl PublishedTableRow {
    fn retained_heap_bytes(&self) -> Option<usize> {
        let mut bytes = self
            .cells
            .capacity()
            .checked_mul(std::mem::size_of::<okur_core::buffer::TableCellInfo>())?
            .checked_add(32)?;
        for value in self
            .caption
            .iter()
            .chain(self.cells.iter().flat_map(|cell| {
                [
                    Some(&cell.text),
                    Some(&cell.speech),
                    cell.row_header.as_ref(),
                    cell.col_header.as_ref(),
                ]
                .into_iter()
                .flatten()
            }))
        {
            bytes = bytes.checked_add(value.capacity())?.checked_add(32)?;
        }
        Some(bytes)
    }
}

pub struct PendingDocumentSegment {
    state: Arc<TransferState>,
    _worker: BuildWorker,
    segment: Arc<PublishedDocumentSegment>,
}

pub enum SegmentInstallation {
    /// Release the retired Arc on the non-engine side. Old pins remain
    /// charged and valid only as read-only historical data, never authority.
    Installed {
        retired: Option<Arc<PublishedDocumentSegment>>,
    },
    Retry(PendingDocumentSegment),
    Rejected(Rejection),
}

/// One immutable visible window (not an independent document engine).
/// All old pins continue owning their reservations until actually dropped.
/// This is not a full document directory, refetch cache or cursor integration.
#[derive(Default)]
pub struct DocumentPublicationSlot {
    key: Option<DocumentTransferKey>,
    current: Option<Arc<PublishedDocumentSegment>>,
}

impl DocumentTransaction {
    /// Short C1-fenced pointer swap, no provider call, linearization, speech,
    /// or arbitrary callback under the lifecycle lock. The host must serialize
    /// mutation of this slot. A window does not establish Complete.
    pub fn install_segment(
        &self,
        slot: &mut DocumentPublicationSlot,
        pending: PendingDocumentSegment,
    ) -> SegmentInstallation {
        if !Arc::ptr_eq(&pending.state, &self.state) || self.terminal().is_some() {
            return SegmentInstallation::Rejected(Rejection::Stale);
        }
        let Ok(state) = self.sink.live.try_read() else {
            return SegmentInstallation::Retry(pending);
        };
        if let Err(reason) = validate_locked(
            &self.sink,
            &state,
            self.state.key,
            self.state.generation,
            self.state.epoch,
        ) {
            return SegmentInstallation::Rejected(reason);
        }
        let Ok(commit) = self.state.commit.try_lock() else {
            return SegmentInstallation::Retry(pending);
        };
        if self.terminal().is_some() {
            return SegmentInstallation::Rejected(Rejection::Stale);
        }
        slot.key = Some(self.state.key);
        let old = slot.current.replace(pending.segment);
        // Destruction of the previous window may free substantial storage;
        // do not run it while holding the C1 lifecycle read lock.
        drop(commit);
        drop(state);
        SegmentInstallation::Installed { retired: old }
    }

    pub fn pin_segment(
        &self,
        slot: &DocumentPublicationSlot,
    ) -> Result<Option<Arc<PublishedDocumentSegment>>, Rejection> {
        self.state.validate(&self.sink)?;
        if slot.key != Some(self.state.key) {
            return Ok(None);
        }
        Ok(slot.current.clone())
    }
}

impl DocumentPublicationSlot {
    pub fn clear(&mut self) -> Option<Arc<PublishedDocumentSegment>> {
        self.key = None;
        self.current.take()
    }
}
