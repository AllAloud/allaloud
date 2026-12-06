//! Bounded resident-window directory for the existing document scheduler.
//! No task, queue, independent credit ledger, or implicit provider refetch.
mod closed;
mod end;
pub use end::*;
mod navigation;
mod refetch;
pub use closed::*;
pub use navigation::*;
pub use refetch::*;

use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DocumentWindowPriority {
    Demand,
    Prefetch,
}

/// Original revision-pinned request; consumers must not mint a new provider
/// continuation after eviction. Native owners still prove refetch capability.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DocumentWindowAnchor {
    pub range: DocumentSegmentRange,
    pub continuation: Option<DocumentContinuation>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DocumentWindowRequest {
    key: DocumentTransferKey,
    serial: u64,
    anchor: DocumentWindowAnchor,
    priority: DocumentWindowPriority,
}
impl DocumentWindowRequest {
    pub fn anchor(self) -> DocumentWindowAnchor {
        self.anchor
    }
    pub fn priority(self) -> DocumentWindowPriority {
        self.priority
    }
}

struct Entry {
    anchor: DocumentWindowAnchor,
    closed_extent: Option<ClosedWindowExtent>,
    closed_position: Option<okur_core::linearize::ClosedBlockPosition>,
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
    resident: Option<Arc<PublishedDocumentSegment>>,
}

/// Bounded sparse directory. Forgotten ranges are explicitly unknown;
/// eviction never establishes logical end, or implies missing content.
/// One directory per transfer, owned by the existing consumer.
pub struct DocumentDirectory {
    state: Arc<TransferState>,
    entries: Vec<Entry>,
    serial: u64,
    demand: Option<DocumentWindowRequest>,
    prefetch: Option<DocumentWindowRequest>,
    demand_claimed: bool,
    prefetch_claimed: bool,
    closed_mode: bool,
    _lease: CacheLease,
}

impl DocumentTransaction {
    pub fn reserve_directory(&self, capacity: usize) -> Result<DocumentDirectory, Rejection> {
        self.state.validate(&self.sink)?;
        // Metadata must be bounded independently of logical document length.
        if capacity == 0 || capacity > 256 {
            return Err(Rejection::InvalidChunk);
        }
        let bytes = capacity
            .checked_mul(std::mem::size_of::<Entry>())
            .and_then(|bytes| bytes.checked_add(std::mem::size_of::<DocumentDirectory>()))
            .and_then(|bytes| bytes.checked_add(32))
            .ok_or(Rejection::InvalidChunk)?;
        let lease = CacheBudget::reserve(&self.state._lease.0, bytes)?;
        let mut entries = Vec::new();
        entries
            .try_reserve_exact(capacity)
            .map_err(|_| Rejection::WouldBlock)?;
        if entries.capacity() != capacity {
            return Err(Rejection::InvalidChunk);
        }
        self.state.validate(&self.sink)?;
        self.state
            .publication_created
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| Rejection::InvalidChunk)?;
        Ok(DocumentDirectory {
            state: self.state.clone(),
            entries,
            serial: 0,
            demand: None,
            prefetch: None,
            demand_claimed: false,
            prefetch_claimed: false,
            closed_mode: false,
            _lease: lease,
        })
    }
}

impl DocumentDirectory {
    fn validate(&self, transaction: &DocumentTransaction) -> Result<(), Rejection> {
        if !Arc::ptr_eq(&self.state, &transaction.state) {
            return Err(Rejection::Stale);
        }
        self.state.validate(&transaction.sink)
    }

    pub fn request(
        &mut self,
        transaction: &DocumentTransaction,
        anchor: DocumentWindowAnchor,
        priority: DocumentWindowPriority,
    ) -> Result<DocumentWindowRequest, Rejection> {
        self.request_inner(transaction, anchor, priority, false)
    }

    fn request_inner(
        &mut self,
        transaction: &DocumentTransaction,
        anchor: DocumentWindowAnchor,
        priority: DocumentWindowPriority,
        closed: bool,
    ) -> Result<DocumentWindowRequest, Rejection> {
        self.validate(transaction)?;
        if self.closed_mode != closed {
            return Err(Rejection::Unsupported);
        }
        if anchor.range.logical_start >= anchor.range.logical_end
            || !anchor.range.first.belongs_to(self.state.key.scope)
            || anchor
                .continuation
                .is_some_and(|token| token.key != self.state.key)
            || (!closed && anchor.range.logical_start != 0 && anchor.continuation.is_none())
        {
            return Err(Rejection::InvalidChunk);
        }
        let serial = self.serial.checked_add(1).ok_or(Rejection::Stale)?;
        self.serial = serial;
        let request = DocumentWindowRequest {
            key: self.state.key,
            serial,
            anchor,
            priority,
        };
        match priority {
            DocumentWindowPriority::Demand => {
                self.demand = Some(request);
                self.demand_claimed = false;
                // An older overlapping prefetch cannot replace newer demand
                // even after that demand has been installed.
                if self
                    .prefetch
                    .is_some_and(|old| overlaps(old.anchor.range, anchor.range))
                {
                    self.prefetch = None;
                    self.prefetch_claimed = false;
                }
            }
            DocumentWindowPriority::Prefetch => {
                self.prefetch = Some(request);
                self.prefetch_claimed = false;
            }
        }
        Ok(request)
    }

    /// Existing scheduler pulls demand first. This is a selection hint,
    /// not a new scheduler or proof of fairness under sustained activity.
    pub fn next_request(&self) -> Option<DocumentWindowRequest> {
        self.demand.or(self.prefetch)
    }

    pub fn reserve_build(
        &mut self,
        transaction: &DocumentTransaction,
        request: DocumentWindowRequest,
        retained_bytes: usize,
        scratch_bytes: usize,
    ) -> Result<RequestedDocumentBuild, Rejection> {
        self.reserve_build_inner(transaction, request, retained_bytes, scratch_bytes, false)
    }

    fn reserve_build_inner(
        &mut self,
        transaction: &DocumentTransaction,
        request: DocumentWindowRequest,
        retained_bytes: usize,
        scratch_bytes: usize,
        closed: bool,
    ) -> Result<RequestedDocumentBuild, Rejection> {
        self.validate(transaction)?;
        if self.closed_mode != closed {
            return Err(Rejection::Unsupported);
        }
        if self.next_request() != Some(request) {
            return Err(Rejection::Stale);
        }
        let claimed = match request.priority {
            DocumentWindowPriority::Demand => &mut self.demand_claimed,
            DocumentWindowPriority::Prefetch => &mut self.prefetch_claimed,
        };
        if *claimed {
            return Err(Rejection::WouldBlock);
        }
        let credit = transaction.reserve_segment_build(retained_bytes, scratch_bytes)?;
        *claimed = true;
        Ok(RequestedDocumentBuild { request, credit })
    }

    /// Existing scheduler may explicitly abandon a failed or obsolete
    /// request; a fresh request receives a fresh serial. Never refresh the
    /// native anchor or let an old completed build install.
    pub fn abandon(&mut self, request: DocumentWindowRequest) -> bool {
        let (slot, claimed) = match request.priority {
            DocumentWindowPriority::Demand => (&mut self.demand, &mut self.demand_claimed),
            DocumentWindowPriority::Prefetch => (&mut self.prefetch, &mut self.prefetch_claimed),
        };
        if *slot != Some(request) {
            return false;
        }
        *slot = None;
        *claimed = false;
        true
    }

    pub fn lookup(
        &self,
        transaction: &DocumentTransaction,
        offset: u64,
    ) -> Result<DocumentWindowLookup, Rejection> {
        self.validate(transaction)?;
        let Some(entry) = self.entries.iter().find(|entry| {
            let range = entry.anchor.range;
            range.logical_start <= offset && offset < range.logical_end
        }) else {
            return Ok(DocumentWindowLookup::Unknown);
        };
        Ok(match &entry.resident {
            Some(segment) => DocumentWindowLookup::Resident(segment.clone()),
            None => DocumentWindowLookup::Refetch(entry.anchor),
        })
    }

    /// Retrieve the original admitted source extent even after eviction.
    /// This is not a reusable provider token or permission to reacquire.
    pub fn closed_extent(
        &self,
        transaction: &DocumentTransaction,
        offset: u64,
    ) -> Result<Option<ClosedWindowExtent>, Rejection> {
        self.validate(transaction)?;
        Ok(self
            .entries
            .iter()
            .find(|entry| {
                entry.anchor.range.logical_start <= offset
                    && offset < entry.anchor.range.logical_end
            })
            .and_then(|entry| entry.closed_extent))
    }

    /// Return old ownership for off-engine release. Retain exact refetch
    /// descriptor; caller must verify the original native revision on use.
    pub fn evict(&mut self, range: DocumentSegmentRange) -> Option<Arc<PublishedDocumentSegment>> {
        self.entries
            .iter_mut()
            .find(|entry| entry.anchor.range == range)
            .and_then(|entry| entry.resident.take())
    }

    /// Forget only nonresident metadata to keep a bounded sparse directory.
    pub fn forget(&mut self, range: DocumentSegmentRange) -> bool {
        let Some(index) = self
            .entries
            .iter()
            .position(|entry| entry.anchor.range == range && entry.resident.is_none())
        else {
            return false;
        };
        self.entries.swap_remove(index);
        true
    }

    pub fn install(
        &mut self,
        transaction: &DocumentTransaction,
        pending: RequestedDocumentSegment,
    ) -> DirectoryInstallation {
        self.install_inner(transaction, pending, false)
    }

    fn install_inner(
        &mut self,
        transaction: &DocumentTransaction,
        pending: RequestedDocumentSegment,
        closed: bool,
    ) -> DirectoryInstallation {
        if self.closed_mode != closed {
            return DirectoryInstallation::Rejected(Rejection::Unsupported);
        }
        let request = pending.request;
        if !Arc::ptr_eq(&transaction.state, &self.state)
            || !Arc::ptr_eq(&pending.pending.state, &self.state)
            || transaction.terminal().is_some()
            || request.key != self.state.key
        {
            return DirectoryInstallation::Rejected(Rejection::Stale);
        }
        let current = match request.priority {
            DocumentWindowPriority::Demand => self.demand,
            DocumentWindowPriority::Prefetch => self.prefetch,
        };
        if current != Some(request) {
            return DirectoryInstallation::Rejected(Rejection::Stale);
        }
        if request.priority == DocumentWindowPriority::Prefetch && self.demand.is_some() {
            return DirectoryInstallation::Retry(pending);
        }
        let anchor = request.anchor;
        let range = anchor.range;
        let index = self
            .entries
            .iter()
            .position(|entry| entry.anchor.range == range);
        if index
            .and_then(|i| self.entries.get(i))
            .is_some_and(|entry| {
                entry.anchor != anchor
                    || entry.closed_extent != pending.pending.segment.closed_extent
                    || entry.closed_position != pending.pending.segment.closed_position
                    || entry.closed_end != pending.pending.segment.closed_end
                    || entry.closed_digest != pending.pending.segment.closed_digest
                    || entry.original_nodes != pending.pending.segment.original_nodes
                    || entry.list_request != pending.pending.segment.list_request
                    || entry.list_closed != pending.pending.segment.list_closed
                    || entry.table_request != pending.pending.segment.table_request
                    || entry.table_closed != pending.pending.segment.table_closed
                    || entry.region_request != pending.pending.segment.region_request
                    || entry.region_closed != pending.pending.segment.region_closed
                    || entry.region_path_request != pending.pending.segment.region_path_request
                    || entry.region_path_closed != pending.pending.segment.region_path_closed
            })
        {
            return DirectoryInstallation::Rejected(Rejection::Stale);
        }
        if self.entries.iter().any(|entry| {
            let other = entry.anchor.range;
            other != range
                && other.logical_start < range.logical_end
                && range.logical_start < other.logical_end
        }) {
            return DirectoryInstallation::Rejected(Rejection::InvalidChunk);
        }
        if index.is_none() && self.entries.len() == self.entries.capacity() {
            return DirectoryInstallation::Retry(pending);
        }
        let Ok(state) = transaction.sink.live.try_read() else {
            return DirectoryInstallation::Retry(pending);
        };
        if let Err(reason) = validate_locked(
            &transaction.sink,
            &state,
            self.state.key,
            self.state.generation,
            self.state.epoch,
        ) {
            return DirectoryInstallation::Rejected(reason);
        }
        let Ok(commit) = self.state.commit.try_lock() else {
            return DirectoryInstallation::Retry(pending);
        };
        if transaction.terminal().is_some() {
            return DirectoryInstallation::Rejected(Rejection::Stale);
        }
        let segment = pending.pending.segment;
        let retired = match index {
            Some(index) => {
                let Some(entry) = self.entries.get_mut(index) else {
                    return DirectoryInstallation::Rejected(Rejection::InvalidChunk);
                };
                entry.resident.replace(segment)
            }
            None => {
                self.entries.push(Entry {
                    anchor,
                    closed_extent: segment.closed_extent,
                    closed_position: segment.closed_position,
                    closed_end: segment.closed_end,
                    closed_digest: segment.closed_digest,
                    original_nodes: segment.original_nodes,
                    list_request: segment.list_request,
                    list_closed: segment.list_closed,
                    table_request: segment.table_request,
                    table_closed: segment.table_closed,
                    region_request: segment.region_request,
                    region_closed: segment.region_closed,
                    region_path_request: segment.region_path_request,
                    region_path_closed: segment.region_path_closed,
                    resident: Some(segment),
                });
                None
            }
        };
        drop(commit);
        drop(state);
        self.abandon(request);
        DirectoryInstallation::Installed { retired }
    }
}

pub struct RequestedDocumentBuild {
    request: DocumentWindowRequest,
    credit: DocumentBuildCredit,
}
impl RequestedDocumentBuild {
    pub fn validate(&self) -> Result<(), Rejection> {
        self.credit.validate()
    }
    /// Same requested-window serial and revision fence, using the shared
    /// restricted rich-block builder rather than an arbitrary full tree.
    pub fn build_closed_block(
        self,
        root: okur_core::AomNode,
        include_title: bool,
    ) -> Result<RequestedDocumentSegment, Rejection> {
        let pending =
            self.credit
                .build_closed_block(self.request.anchor.range, root, include_title)?;
        Ok(RequestedDocumentSegment {
            request: self.request,
            pending,
        })
    }

    pub fn finish(self, buffer: VirtualBuffer) -> Result<RequestedDocumentSegment, Rejection> {
        let pending = self.credit.finish(self.request.anchor.range, buffer)?;
        Ok(RequestedDocumentSegment {
            request: self.request,
            pending,
        })
    }
}

pub struct RequestedDocumentSegment {
    request: DocumentWindowRequest,
    pending: PendingDocumentSegment,
}

// Keep the original revision/continuation descriptor inline rather than
// introduce an uncharged allocation on every nonresident lookup.
#[allow(clippy::large_enum_variant)]
pub enum DocumentWindowLookup {
    Resident(Arc<PublishedDocumentSegment>),
    Refetch(DocumentWindowAnchor),
    Unknown,
}

// Retry returns original build ownership without a new allocation.
#[allow(clippy::large_enum_variant)]
pub enum DirectoryInstallation {
    Installed {
        retired: Option<Arc<PublishedDocumentSegment>>,
    },
    Retry(RequestedDocumentSegment),
    Rejected(Rejection),
}

fn overlaps(a: DocumentSegmentRange, b: DocumentSegmentRange) -> bool {
    a.logical_start < b.logical_end && b.logical_start < a.logical_end
}
