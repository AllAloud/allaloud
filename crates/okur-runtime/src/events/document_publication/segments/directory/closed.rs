//! Isolated, end-to-end closed rich unit consumer. Actual admitted metadata,
//! structural order and text bytes build the existing AOM/VirtualBuffer.
//! The admitted page is borrowed under its original lease throughout build.
//! One bounded closed top-level block may span consecutive transport pages.
//! Multiple bounded units may share one original page. Attested wide top-level
//! lists stream bounded child items. General oversized containers, native
//! refetch and production allocation proof remain open.
use super::*;
use okur_core::linearize::{
    ClosedBlockPosition, ClosedRegionExtent, ListWindowProgress, RegionPathRequest, RegionPathStep,
    TableWindowProgress, CLOSED_BLOCK_MAX_FIELD, CLOSED_BLOCK_MAX_NODES, CLOSED_BLOCK_MAX_STRINGS,
    CLOSED_BLOCK_RETAINED_RESERVATION, CLOSED_BLOCK_SCRATCH_RESERVATION, REGION_PATH_MAX,
};
use okur_core::semantic_contract::DocumentTextField;
use okur_core::AomNode;

const ROOT_CONTEXT_BYTES: usize = 64 * 1024;
// Conservative finite staging reservation, separate from source page and
// final build copies, held for the entire lifetime of an open rich unit.
const OPEN_UNIT_BYTES: usize = 1024 * 1024;

/// All derived ranges in this isolated directory use preorder occurrences,
/// not normalized UTF-8 offsets or native text coordinates.
pub struct ClosedDocumentAssembly {
    state: Arc<TransferState>,
    root: Option<AomNode>,
    open_container: Option<OpenContainer>,
    position: ClosedBlockPosition,
    next_sequence: Option<Sequence>,
    next_continuation: Option<DocumentContinuation>,
    next_occurrence: u64,
    next_child: u64,
    source_bytes: u64,
    final_sequence: Option<Sequence>,
    pending: Option<Prepared>,
    staged: Option<StagedUnit>,
    page_cursor: Option<PageCursor>,
    _lease: CacheLease,
}
struct Prepared {
    segment: RequestedDocumentSegment,
    root: Option<AomNode>,
    position: ClosedBlockPosition,
    end_occurrence: u64,
    source_bytes: u64,
    header: DocumentPageHeader,
    root_left: bool,
    open_container: Option<OpenContainer>,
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
            open_container: None,
            position: ClosedBlockPosition::default(),
            next_sequence: Some(Sequence::FIRST),
            next_continuation: None,
            next_occurrence: 0,
            next_child: 0,
            source_bytes: 0,
            final_sequence: None,
            pending: None,
            staged: None,
            page_cursor: None,
            _lease: lease,
        })
    }
}

/// Transport page progress is not semantic publication.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClosedPageProgress {
    NeedPage,
    UnitReady,
    End,
}

/// Exact source extent of an installed closed window. Record offsets are
/// indices in the originally admitted page, not native coordinates. The
/// owner must separately prove refetch of this exact revision/range; a
/// consumed continuation does not become reusable merely by storing it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClosedWindowExtent {
    pub first: DocumentPageHeader,
    pub first_record: usize,
    pub last: DocumentPageHeader,
    pub last_record_exclusive: usize,
}

#[derive(Clone, Copy)]
struct PageCursor {
    header: DocumentPageHeader,
    next_record: usize,
}

/// Original outer list context, bounded independently of the item count.
/// The installed copy advances only when a window commits.
#[derive(Clone)]
struct OpenContainer {
    node: AomNode,
    object: ObjectRef,
    occurrence: u64,
    total: usize,
    ordinal: usize,
    progress: ContainerProgress,
    closed: bool,
}
#[derive(Clone)]
enum ContainerProgress {
    List(ListWindowProgress),
    Table(TableWindowProgress),
    Region(RegionFrames),
}
#[derive(Clone)]
struct RegionFrame {
    node: AomNode,
    object: ObjectRef,
    occurrence: u64,
    total: usize,
    ordinal: usize,
    closed: bool,
    start: Option<u64>,
    table: Option<TableWindowProgress>,
}

#[derive(Clone)]
struct RegionFrames {
    start: Option<u64>,
    nested: Vec<RegionFrame>,
}

impl OpenContainer {
    fn accepts_child(&self, role: &okur_core::Role) -> bool {
        use okur_core::Role;
        match &self.progress {
            ContainerProgress::List(_) => *role == Role::ListItem,
            ContainerProgress::Table(_) => *role == Role::TableRow,
            ContainerProgress::Region(path)
                if path
                    .nested
                    .last()
                    .is_some_and(|f| f.node.role == Role::Table) =>
            {
                *role == Role::TableRow
            }
            ContainerProgress::Region(path)
                if path
                    .nested
                    .last()
                    .is_some_and(|f| f.node.role == Role::List) =>
            {
                *role == Role::ListItem
            }
            ContainerProgress::Region(_) => matches!(
                role,
                Role::Paragraph
                    | Role::Heading { .. }
                    | Role::List
                    | Role::Table
                    | Role::BlockQuote
                    | Role::Landmark { .. }
                    | Role::Group
            ),
        }
    }
    fn context_bytes(&self) -> Option<usize> {
        match &self.progress {
            ContainerProgress::List(_) => Some(0),
            ContainerProgress::Region(path) => path.nested.iter().try_fold(
                path.nested
                    .capacity()
                    .checked_mul(std::mem::size_of::<RegionFrame>())?,
                |total, frame| {
                    total
                        .checked_add(crate::event_budget::retained_aom_bytes(
                            &frame.node,
                            ROOT_CONTEXT_BYTES,
                        )?)?
                        .checked_add(match &frame.table {
                            Some(table) => table.context().retained_heap_bytes()?,
                            None => 0,
                        })
                },
            ),
            ContainerProgress::Table(table) => table.context().retained_heap_bytes(),
        }
    }
    fn final_item(&self) -> bool {
        self.ordinal + 1 == self.total
    }
    fn depth(&self) -> usize {
        match &self.progress {
            ContainerProgress::Region(path) => 1 + path.nested.len(),
            _ => 1,
        }
    }
    fn active(&self) -> (ObjectRef, u64, usize, bool) {
        if let ContainerProgress::Region(path) = &self.progress {
            if let Some(frame) = path.nested.last() {
                return (frame.object, frame.occurrence, frame.ordinal, frame.closed);
            }
        }
        (self.object, self.occurrence, self.ordinal, self.closed)
    }
    fn nested_ready(&self) -> bool {
        if let ContainerProgress::Region(path) = &self.progress {
            for frame in path.nested.iter().rev() {
                if frame.ordinal + 1 != frame.total {
                    return true;
                }
                if !frame.closed {
                    return false;
                }
            }
        }
        !self.final_item() || self.closed
    }
    fn push_region(
        &mut self,
        node: AomNode,
        object: ObjectRef,
        occurrence: u64,
        total: usize,
        table: Option<TableWindowProgress>,
    ) -> Result<(), Rejection> {
        if self.depth() >= REGION_PATH_MAX || total == 0 {
            return Err(Rejection::Unsupported);
        }
        let ContainerProgress::Region(path) = &mut self.progress else {
            return Err(Rejection::Unsupported);
        };
        path.nested
            .try_reserve_exact(1)
            .map_err(|_| Rejection::WouldBlock)?;
        path.nested.push(RegionFrame {
            node,
            object,
            occurrence,
            total,
            ordinal: 0,
            closed: false,
            start: None,
            table,
        });
        Ok(())
    }
    fn node_for_fragment(&mut self, occurrence: u64) -> Option<&mut AomNode> {
        if self.occurrence == occurrence {
            return (self.ordinal == 0 && !self.closed).then_some(&mut self.node);
        }
        let ContainerProgress::Region(path) = &mut self.progress else {
            return None;
        };
        path.nested
            .iter_mut()
            .find(|frame| frame.occurrence == occurrence && frame.ordinal == 0 && !frame.closed)
            .map(|f| &mut f.node)
    }
    fn contains_occurrence(&self, occurrence: u64) -> bool {
        self.occurrence == occurrence
            || matches!(&self.progress,ContainerProgress::Region(path) if path.nested.iter().any(|frame|frame.occurrence==occurrence))
    }
    fn close_region_or_container(&mut self, occurrence: u64) -> Result<(), Rejection> {
        if let ContainerProgress::Region(path) = &mut self.progress {
            let mut deeper_closed = true;
            for frame in path.nested.iter_mut().rev() {
                if frame.occurrence == occurrence {
                    if !deeper_closed || frame.closed || frame.ordinal + 1 != frame.total {
                        return Err(Rejection::InvalidChunk);
                    }
                    frame.closed = true;
                    return Ok(());
                }
                deeper_closed &= frame.closed;
            }
            if !deeper_closed {
                return Err(Rejection::InvalidChunk);
            }
        }
        if self.occurrence != occurrence || !self.final_item() || self.closed {
            return Err(Rejection::InvalidChunk);
        }
        self.closed = true;
        Ok(())
    }
}

struct StagedUnit {
    first_header: DocumentPageHeader,
    first_record: usize,
    last_record: usize,
    last_header: Option<DocumentPageHeader>,
    start: u64,
    end: u64,
    source_bytes: u64,
    string_bytes: usize,
    root: Option<AomNode>,
    first_object: Option<ObjectRef>,
    original_nodes: OriginalNodeMap,
    block: Option<AomNode>,
    list: Option<OpenContainer>,
    stack: Vec<(u64, AomNode)>,
    root_left: bool,
    _lease: CacheLease,
}

// An explicit original owner observation permits narrow but oversized
// containers. Without it, preserve the existing small-subtree path.
fn streamed_container(
    page: &AdmittedDocumentPage,
    enter: &okur_core::semantic_contract::DocumentNodeEnter,
    role: &okur_core::Role,
) -> bool {
    let Some(count) = enter.known_children.filter(|n| *n > 0) else {
        return false;
    };
    if !matches!(
        role,
        okur_core::Role::List
            | okur_core::Role::Table
            | okur_core::Role::Landmark { .. }
            | okur_core::Role::BlockQuote
    ) {
        return false;
    }
    count >= CLOSED_BLOCK_MAX_NODES as u64
        || match role {
            okur_core::Role::List => {
                page.attested_wide_list_items(enter.occurrence, enter.position.object)
                    == Some(count)
            }
            okur_core::Role::Table => page
                .attested_wide_table(enter.occurrence, enter.position.object)
                .is_some_and(|(rows, _)| rows == count),
            _ => {
                page.attested_streamed_region(enter.occurrence, enter.position.object)
                    == Some(count)
            }
        }
}

impl StagedUnit {
    fn ready(&self) -> bool {
        (self.block.is_some() && self.list.as_ref().is_none_or(OpenContainer::nested_ready))
            || (self.root_left && self.start == 0 && self.end == 1)
    }

    fn new(
        transaction: &DocumentTransaction,
        first_header: DocumentPageHeader,
        first_record: usize,
        start: u64,
        list: Option<&OpenContainer>,
    ) -> Result<Self, Rejection> {
        let lease = CacheBudget::reserve(&transaction.state._lease.0, OPEN_UNIT_BYTES)?;
        let mut stack = Vec::new();
        stack
            .try_reserve_exact(CLOSED_BLOCK_MAX_NODES)
            .map_err(|_| Rejection::WouldBlock)?;
        // Preserve original identities of the actual enclosing path,
        // not fresh tokens derived from the cloned AOM node IDs.
        let mut original_nodes = OriginalNodeMap::new();
        if let Some(list) = list {
            original_nodes.insert(OriginalDocumentNode {
                node_id: list.node.id,
                object: list.object,
                occurrence: list.occurrence,
            })?;
            if let ContainerProgress::Region(path) = &list.progress {
                for frame in &path.nested {
                    original_nodes.insert(OriginalDocumentNode {
                        node_id: frame.node.id,
                        object: frame.object,
                        occurrence: frame.occurrence,
                    })?;
                }
            }
        }
        Ok(Self {
            first_header,
            first_record,
            last_record: first_record,
            last_header: None,
            start,
            end: start,
            source_bytes: 0,
            string_bytes: 0,
            root: None,
            first_object: None,
            original_nodes,
            block: None,
            list: list.cloned(),
            stack,
            root_left: false,
            _lease: lease,
        })
    }

    fn ingest_record(
        &mut self,
        page: &AdmittedDocumentPage,
        index: usize,
        next_child: u64,
        position: ClosedBlockPosition,
    ) -> Result<(), Rejection> {
        let record = page.records().get(index).ok_or(Rejection::InvalidChunk)?;
        match *record {
            DocumentPageRecord::Enter(enter) => {
                if self.block.is_some() || self.root_left || enter.occurrence != self.end {
                    return Err(Rejection::Unsupported);
                }
                let end = self.end.checked_add(1).ok_or(Rejection::InvalidChunk)?;
                // Reserve room for the existing document root in later units.
                let count = end.checked_sub(self.start).ok_or(Rejection::InvalidChunk)?
                    + u64::from(self.start != 0)
                    + self.list.as_ref().map_or(0, |list| {
                        let mut count = u64::from(list.occurrence < self.start);
                        if let ContainerProgress::Region(path) = &list.progress {
                            count += path
                                .nested
                                .iter()
                                .filter(|f| f.occurrence < self.start)
                                .count() as u64;
                        }
                        count
                    });
                if count > CLOSED_BLOCK_MAX_NODES as u64 {
                    return Err(Rejection::Unsupported);
                }
                let header = page
                    .aom_headers()
                    .iter()
                    .find(|header| {
                        header.occurrence == enter.occurrence
                            && header.object == enter.position.object
                    })
                    .ok_or(Rejection::Unsupported)?;
                let strings = okur_core::linearize::inspect_closed_node_header(
                    &header.node,
                    enter.occurrence == 0,
                )
                .map_err(|_| Rejection::Unsupported)?;
                self.string_bytes = self
                    .string_bytes
                    .checked_add(strings)
                    .filter(|bytes| *bytes <= CLOSED_BLOCK_MAX_STRINGS)
                    .ok_or(Rejection::Unsupported)?;
                self.original_nodes.insert(OriginalDocumentNode {
                    node_id: header.node.id,
                    object: enter.position.object,
                    occurrence: enter.occurrence,
                })?;
                let node = header.node.clone();
                if enter.occurrence == 0 {
                    if self.start != 0 || self.root.is_some() {
                        return Err(Rejection::InvalidChunk);
                    }
                    self.root = Some(node);
                } else {
                    if self.stack.is_empty() {
                        if let Some(list) = &self.list {
                            let (object, occurrence, ordinal, closed) = list.active();
                            if closed
                                || enter.parent_occurrence != Some(occurrence)
                                || enter.position.parent != Some(object)
                                || enter.position.ordinal != ordinal as u64
                                || !list.accepts_child(&node.role)
                            {
                                return Err(Rejection::Unsupported);
                            }
                            self.first_object.get_or_insert(enter.position.object);
                            // Original independently attested direct item
                            // count is required before a nested list start.
                            if matches!(&list.progress, ContainerProgress::Region(_))
                                && streamed_container(page, &enter, &node.role)
                            {
                                if node.role == okur_core::Role::List
                                    && page.attested_wide_list_items(
                                        enter.occurrence,
                                        enter.position.object,
                                    ) != enter.known_children
                                {
                                    return Err(Rejection::Unsupported);
                                }
                                let total = usize::try_from(
                                    enter.known_children.ok_or(Rejection::InvalidChunk)?,
                                )
                                .map_err(|_| Rejection::Unsupported)?;
                                let table = if node.role == okur_core::Role::Table {
                                    let (rows, context) = page
                                        .attested_wide_table(
                                            enter.occurrence,
                                            enter.position.object,
                                        )
                                        .ok_or(Rejection::Unsupported)?;
                                    if Some(rows) != enter.known_children {
                                        return Err(Rejection::InvalidChunk);
                                    }
                                    Some(
                                        TableWindowProgress::new(
                                            node.id,
                                            total,
                                            context.headers().len(),
                                            position,
                                            context.clone(),
                                        )
                                        .map_err(|_| Rejection::Unsupported)?,
                                    )
                                } else {
                                    None
                                };
                                self.list
                                    .as_mut()
                                    .ok_or(Rejection::InvalidChunk)?
                                    .push_region(
                                        node,
                                        enter.position.object,
                                        enter.occurrence,
                                        total,
                                        table,
                                    )?;
                                self.end = end;
                                self.last_header = Some(page.header());
                                self.last_record =
                                    index.checked_add(1).ok_or(Rejection::InvalidChunk)?;
                                return Ok(());
                            }
                        } else {
                            if self.first_object.is_some()
                                || enter.parent_occurrence != Some(0)
                                || enter.position.parent != Some(page.header().key.root.object)
                                || enter.position.ordinal != next_child
                            {
                                return Err(Rejection::Unsupported);
                            }
                            self.first_object = Some(enter.position.object);
                            // Only attested large top-level containers use
                            // the streamed path. Keep small closed units intact.
                            if streamed_container(page, &enter, &node.role) {
                                let total = usize::try_from(
                                    enter.known_children.ok_or(Rejection::InvalidChunk)?,
                                )
                                .map_err(|_| Rejection::Unsupported)?;
                                let progress = if node.role == okur_core::Role::List {
                                    if page.attested_wide_list_items(
                                        enter.occurrence,
                                        enter.position.object,
                                    ) != enter.known_children
                                    {
                                        return Err(Rejection::Unsupported);
                                    }
                                    ContainerProgress::List(ListWindowProgress::new(
                                        node.id, total, position,
                                    ))
                                } else if node.role == okur_core::Role::Table {
                                    let (rows, context) = page
                                        .attested_wide_table(
                                            enter.occurrence,
                                            enter.position.object,
                                        )
                                        .ok_or(Rejection::Unsupported)?;
                                    if Some(rows) != enter.known_children {
                                        return Err(Rejection::InvalidChunk);
                                    }
                                    ContainerProgress::Table(
                                        TableWindowProgress::new(
                                            node.id,
                                            total,
                                            context.headers().len(),
                                            position,
                                            context.clone(),
                                        )
                                        .map_err(|_| Rejection::Unsupported)?,
                                    )
                                } else {
                                    ContainerProgress::Region(RegionFrames {
                                        start: None,
                                        nested: Vec::new(),
                                    })
                                };
                                self.list = Some(OpenContainer {
                                    progress,
                                    node,
                                    object: enter.position.object,
                                    occurrence: enter.occurrence,
                                    total,
                                    ordinal: 0,
                                    closed: false,
                                });
                                self.end = end;
                                self.last_header = Some(page.header());
                                self.last_record =
                                    index.checked_add(1).ok_or(Rejection::InvalidChunk)?;
                                return Ok(());
                            }
                        }
                    }
                    // Count original root/list context in the same depth cap.
                    if self.stack.len()
                        >= 7usize.saturating_sub(self.list.as_ref().map_or(0, OpenContainer::depth))
                    {
                        return Err(Rejection::Unsupported);
                    }
                    self.stack.push((enter.occurrence, node));
                }
                self.end = end;
            }
            DocumentPageRecord::Fragment {
                occurrence, field, ..
            } => {
                if self.block.is_some() || self.root_left {
                    return Err(Rejection::Unsupported);
                }
                let (_, fragment) = page.fragment_at(index)?;
                self.string_bytes = self
                    .string_bytes
                    .checked_add(fragment.text.len())
                    .filter(|bytes| *bytes <= CLOSED_BLOCK_MAX_STRINGS)
                    .ok_or(Rejection::Unsupported)?;
                let node = if occurrence == 0 {
                    if self.first_object.is_some() {
                        return Err(Rejection::Unsupported);
                    }
                    self.root.as_mut().ok_or(Rejection::InvalidChunk)?
                } else if let Some(list) = self
                    .list
                    .as_mut()
                    .filter(|list| list.contains_occurrence(occurrence))
                {
                    if !self.stack.is_empty() {
                        return Err(Rejection::InvalidChunk);
                    }
                    list.node_for_fragment(occurrence)
                        .ok_or(Rejection::InvalidChunk)?
                } else {
                    let (active, node) = self.stack.last_mut().ok_or(Rejection::InvalidChunk)?;
                    if *active != occurrence {
                        return Err(Rejection::InvalidChunk);
                    }
                    node
                };
                append_field(node, field, fragment.text)?;
                self.source_bytes = self
                    .source_bytes
                    .checked_add(fragment.text.len() as u64)
                    .ok_or(Rejection::InvalidChunk)?;
            }
            DocumentPageRecord::Leave { occurrence: 0, .. } => {
                if self.root_left
                    || !self.stack.is_empty()
                    || self.list.as_ref().is_some_and(|list| !list.closed)
                {
                    return Err(Rejection::InvalidChunk);
                }
                self.root_left = true;
            }
            DocumentPageRecord::Leave { occurrence, .. }
                if self
                    .list
                    .as_ref()
                    .is_some_and(|list| list.contains_occurrence(occurrence)) =>
            {
                let list = self.list.as_mut().ok_or(Rejection::InvalidChunk)?;
                if !self.stack.is_empty() || self.block.is_none() {
                    return Err(Rejection::InvalidChunk);
                }
                list.close_region_or_container(occurrence)?;
            }
            DocumentPageRecord::Leave { occurrence, .. } => {
                let (active, node) = self.stack.pop().ok_or(Rejection::InvalidChunk)?;
                if active != occurrence {
                    return Err(Rejection::InvalidChunk);
                }
                if let Some((_, parent)) = self.stack.last_mut() {
                    parent
                        .children
                        .try_reserve_exact(1)
                        .map_err(|_| Rejection::WouldBlock)?;
                    parent.children.push(node);
                } else if self.block.replace(node).is_some() {
                    return Err(Rejection::Unsupported);
                }
            }
        }
        self.last_header = Some(page.header());
        self.last_record = index.checked_add(1).ok_or(Rejection::InvalidChunk)?;
        Ok(())
    }
}

impl ClosedDocumentAssembly {
    /// Copy only bounded admitted records into a charged open AOM unit.
    /// Release the page only when needs_same_page() is false.
    /// No transport boundary is treated as a semantic line/block boundary.
    pub fn ingest_page(
        &mut self,
        transaction: &DocumentTransaction,
        page: &AdmittedDocumentPage,
    ) -> Result<ClosedPageProgress, Rejection> {
        if !Arc::ptr_eq(&self.state, &transaction.state) || !Arc::ptr_eq(&self.state, page.state())
        {
            return Err(Rejection::Stale);
        }
        self.state.validate(&transaction.sink)?;
        if self.pending.is_some() || self.staged.as_ref().is_some_and(StagedUnit::ready) {
            return Err(Rejection::WouldBlock);
        }
        let header = page.header();
        if header.key != self.state.key {
            return Err(Rejection::Stale);
        }
        let start = match self.page_cursor {
            Some(cursor) if cursor.header == header => cursor.next_record,
            Some(_) => return Err(Rejection::Stale),
            None if (self.next_sequence, self.next_continuation)
                == (Some(header.sequence), header.requested) =>
            {
                0
            }
            None => return Err(Rejection::Stale),
        };
        if self.staged.is_none() {
            self.staged = Some(StagedUnit::new(
                transaction,
                header,
                start,
                self.next_occurrence,
                self.open_container.as_ref(),
            )?);
        }
        let stage = self.staged.as_mut().ok_or(Rejection::InvalidChunk)?;
        let result = (|| {
            let mut next = start;
            for index in start..page.records().len() {
                // A real closed block may end in the middle of the page.
                // Consume its immediately following root close, if any;
                // otherwise preserve the exact source cursor for next unit.
                if stage.ready()
                    && !matches!(
                        page.records().get(index),
                        Some(DocumentPageRecord::Leave { occurrence: 0, .. })
                    )
                {
                    break;
                }
                stage.ingest_record(page, index, self.next_child, self.position)?;
                next = index.checked_add(1).ok_or(Rejection::InvalidChunk)?;
            }
            if next == start {
                return Err(Rejection::InvalidChunk);
            }
            let drained = next == page.records().len();
            if stage.root_left && (!drained || header.next.is_some()) {
                return Err(Rejection::InvalidChunk);
            }
            if drained && header.next.is_none() && !stage.root_left {
                return Err(Rejection::InvalidChunk);
            }
            let progress = if stage.ready() {
                ClosedPageProgress::UnitReady
            } else if stage.root_left {
                if stage.start == 0 || stage.end != stage.start || stage.source_bytes != 0 {
                    return Err(Rejection::Unsupported);
                }
                ClosedPageProgress::End
            } else {
                ClosedPageProgress::NeedPage
            };
            Ok((next, drained, progress))
        })();
        match result {
            Ok((next, drained, progress)) => {
                if drained {
                    self.page_cursor = None;
                    self.next_continuation = header.next;
                    self.next_sequence = if header.next.is_some() {
                        header.sequence.checked_next()
                    } else {
                        None
                    };
                } else {
                    self.page_cursor = Some(PageCursor {
                        header,
                        next_record: next,
                    });
                }
                if progress == ClosedPageProgress::End {
                    self.final_sequence = Some(header.sequence);
                    self.staged = None;
                }
                Ok(progress)
            }
            Err(reason) => {
                // A failed partial mutation cannot be resumed or replayed.
                self.staged = None;
                self.page_cursor = None;
                self.state.terminate(DocumentTerminal::Failed(match reason {
                    Rejection::Unsupported => ErrorCode::Unsupported,
                    Rejection::WouldBlock => ErrorCode::InvalidBudget,
                    _ => ErrorCode::InvalidBoundary,
                }));
                Err(if reason == Rejection::WouldBlock {
                    Rejection::InvalidChunk
                } else {
                    reason
                })
            }
        }
    }

    /// If true, retain the same admitted source page through installation and
    /// call ingest_page with it again. Do not advance the provider or drop
    /// the page's credit until all its records have been consumed.
    pub fn needs_same_page(&self) -> bool {
        self.page_cursor.is_some()
    }

    /// Complete a staged unit under independent build credit. On pressure the
    /// same staged unit remains owned and may be retried without acquisition.
    pub fn prepare_staged(
        &mut self,
        transaction: &DocumentTransaction,
        directory: &mut DocumentDirectory,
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
        let stage = self.staged.as_ref().ok_or(Rejection::InvalidChunk)?;
        if !stage.ready() {
            return Err(Rejection::WouldBlock);
        }
        let block = stage.block.as_ref();
        let header = stage.last_header.ok_or(Rejection::InvalidChunk)?;
        let first = stage.start == 0;
        let anchor = DocumentWindowAnchor {
            range: DocumentSegmentRange {
                first: if first {
                    self.state.key.root.object
                } else {
                    stage.first_object.ok_or(Rejection::InvalidChunk)?
                },
                logical_start: stage.start,
                logical_end: stage.end,
            },
            continuation: stage.first_header.requested,
        };
        // Never supersede an already queued explicit refetch with a
        // forward assembly build. The existing caller services that demand
        // first; the exact staged unit and original lease remain owned.
        if directory.next_request().is_some() {
            return Err(Rejection::WouldBlock);
        }
        let request =
            directory.request_inner(transaction, anchor, DocumentWindowPriority::Demand, true)?;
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
            let context = stage
                .root
                .as_ref()
                .or(self.root.as_ref())
                .ok_or(Rejection::InvalidChunk)?;
            let contexts = [
                self.root.as_ref(),
                stage.root.as_ref(),
                self.open_container.as_ref().map(|list| &list.node),
                stage.list.as_ref().map(|list| &list.node),
            ];
            let persistent = contexts
                .into_iter()
                .flatten()
                .try_fold(0usize, |total, node| {
                    total.checked_add(crate::event_budget::retained_aom_bytes(
                        node,
                        ROOT_CONTEXT_BYTES,
                    )?)
                })
                .ok_or(Rejection::InvalidChunk)?;
            let persistent = [self.open_container.as_ref(), stage.list.as_ref()]
                .into_iter()
                .flatten()
                .try_fold(persistent, |total, container| {
                    total.checked_add(container.context_bytes()?)
                })
                .ok_or(Rejection::InvalidChunk)?;
            if persistent > ROOT_CONTEXT_BYTES {
                return Err(Rejection::InvalidChunk);
            }
            // The original staged AOM and construction copy are separately charged.
            let mut original_nodes = stage.original_nodes;
            original_nodes.insert(OriginalDocumentNode {
                node_id: context.id,
                object: self.state.key.root.object,
                occurrence: 0,
            })?;
            let mut root = context.clone();
            let mut next_list = None;
            let mut list_request = None;
            let mut list_closed = None;
            let mut table_request = None;
            let mut table_closed = None;
            let mut region_request = None;
            let mut region_closed = None;
            let mut region_path_request = None;
            let mut region_path_closed = None;
            let mut position = self.position;
            let (mut segment, start, digest) = if let Some(list) = &stage.list {
                let mut list = list.clone();
                let mut node = list.node.clone();
                let mut leaf = block.ok_or(Rejection::InvalidChunk)?.clone();
                if let ContainerProgress::Region(path) = &list.progress {
                    for frame in path.nested.iter().rev() {
                        let mut parent = frame.node.clone();
                        parent
                            .children
                            .try_reserve_exact(1)
                            .map_err(|_| Rejection::WouldBlock)?;
                        parent.children.push(leaf);
                        leaf = parent;
                    }
                }
                node.children
                    .try_reserve_exact(1)
                    .map_err(|_| Rejection::WouldBlock)?;
                node.children.push(leaf);
                root.children
                    .try_reserve_exact(1)
                    .map_err(|_| Rejection::WouldBlock)?;
                root.children.push(node);
                let (segment, start, digest, closed) = match &mut list.progress {
                    ContainerProgress::List(progress) => {
                        let digest = super::refetch::closed_digest(&root)?;
                        let piece = progress.request(first).ok_or(Rejection::InvalidChunk)?;
                        let window = okur_core::linearize::build_list_window(root, piece)
                            .map_err(|_| Rejection::Unsupported)?;
                        let placement = progress
                            .installed(piece, &window)
                            .map_err(|_| Rejection::InvalidChunk)?;
                        position = placement.end;
                        list_request = Some(piece);
                        list_closed = placement.closed;
                        (
                            build.finish(window.buffer)?,
                            placement.start,
                            digest,
                            placement.closed.is_some(),
                        )
                    }
                    ContainerProgress::Region(path) => {
                        let table = path.nested.last().and_then(|frame| frame.table.as_ref());
                        let context = table.map(|table| table.context().clone());
                        let digest = match &context {
                            Some(context) => super::refetch::table_digest(&root, context)?,
                            None => super::refetch::closed_digest(&root)?,
                        };
                        let table_piece = table.and_then(|table| table.request(false));
                        let mut steps = [None; REGION_PATH_MAX];
                        *steps.first_mut().ok_or(Rejection::InvalidChunk)? = Some(RegionPathStep {
                            region_id: list.node.id,
                            open: path.start.is_none(),
                            close: list.closed,
                            list_items: None,
                        });
                        for (slot, frame) in steps.iter_mut().skip(1).zip(path.nested.iter()) {
                            *slot = Some(RegionPathStep {
                                region_id: frame.node.id,
                                open: frame.start.is_none(),
                                close: frame.closed,
                                list_items: (frame.node.role == okur_core::Role::List)
                                    .then_some(frame.total),
                            });
                        }
                        let piece = RegionPathRequest {
                            steps,
                            include_title: first,
                            table: table_piece,
                        };
                        let mut window = okur_core::linearize::build_region_path_window_with_table(
                            root,
                            piece,
                            context.as_ref(),
                        )
                        .map_err(|_| Rejection::Unsupported)?;
                        let start = position
                            .append(&window.buffer)
                            .map_err(|_| Rejection::Unsupported)?;
                        let mut extents = [None; REGION_PATH_MAX];
                        for (((step, boundary), extent), original_start) in piece
                            .steps
                            .iter()
                            .zip(window.boundaries.iter())
                            .zip(extents.iter_mut())
                            .zip(
                                std::iter::once(&mut path.start)
                                    .chain(path.nested.iter_mut().map(|f| &mut f.start)),
                            )
                        {
                            let step = step.ok_or(Rejection::InvalidChunk)?;
                            if let Some(local) = boundary.open {
                                if original_start.is_some() {
                                    return Err(Rejection::InvalidChunk);
                                }
                                *original_start = Some(
                                    start
                                        .utf8
                                        .checked_add(local as u64)
                                        .ok_or(Rejection::InvalidChunk)?,
                                );
                            }
                            if let Some((line, end)) = boundary.close {
                                *extent = Some(ClosedRegionExtent {
                                    region_id: step.region_id,
                                    start: original_start.ok_or(Rejection::InvalidChunk)?,
                                    end: start
                                        .utf8
                                        .checked_add(end as u64)
                                        .ok_or(Rejection::InvalidChunk)?,
                                    end_line: start
                                        .utf8
                                        .checked_add(line as u64)
                                        .ok_or(Rejection::InvalidChunk)?,
                                });
                            }
                        }
                        let segment = if let Some(request) = table_piece {
                            let table = path
                                .nested
                                .last_mut()
                                .and_then(|frame| frame.table.as_mut())
                                .ok_or(Rejection::InvalidChunk)?;
                            let row = window
                                .table
                                .take()
                                .ok_or(Rejection::InvalidChunk)?
                                .into_window(window.buffer);
                            let placement = table
                                .installed(
                                    request,
                                    &row,
                                    context.as_ref().ok_or(Rejection::InvalidChunk)?,
                                )
                                .map_err(|_| Rejection::InvalidChunk)?;
                            if placement.start != start || placement.end != position {
                                return Err(Rejection::InvalidChunk);
                            }
                            table_request = Some(request);
                            table_closed = placement.closed;
                            let row_data = PublishedTableRow {
                                table_id: row.table_id,
                                aria_grid: row.aria_grid,
                                caption: row.caption,
                                cells: row.cells,
                            };
                            let pending = build.credit.finish_with_row(
                                build.request.anchor.range,
                                row.buffer,
                                Some(row_data),
                            )?;
                            RequestedDocumentSegment {
                                request: build.request,
                                pending,
                            }
                        } else {
                            build.finish(window.buffer)?
                        };
                        region_closed = extents.first().copied().flatten();
                        if path.nested.is_empty() {
                            // Preserve the original single-region descriptor for
                            // isolated native consumers and existing fixtures.
                            region_request = Some(okur_core::linearize::RegionWindowRequest {
                                region_id: list.node.id,
                                children: list.total,
                                ordinal: list.ordinal,
                                include_title: first,
                            });
                        } else {
                            region_path_request = Some(piece);
                            region_path_closed = Some(extents);
                        }
                        // Advance the deepest still-open actual ancestor once,
                        // after all observed nested closing records.
                        while path.nested.last().is_some_and(|f| f.closed) {
                            path.nested.pop();
                        }
                        if let Some(frame) = path.nested.last_mut() {
                            frame.ordinal = frame
                                .ordinal
                                .checked_add(1)
                                .ok_or(Rejection::InvalidChunk)?;
                        } else if !list.closed {
                            // Outer ordinal advances in the common branch below.
                        }
                        (segment, start, digest, list.closed)
                    }
                    ContainerProgress::Table(progress) => {
                        let piece = progress.request(first).ok_or(Rejection::InvalidChunk)?;
                        let context = progress.context().clone();
                        let digest = super::refetch::table_digest(&root, &context)?;
                        let window =
                            okur_core::linearize::build_table_row_window(root, piece, &context)
                                .map_err(|_| Rejection::Unsupported)?;
                        let placement = progress
                            .installed(piece, &window, &context)
                            .map_err(|_| Rejection::InvalidChunk)?;
                        position = placement.end;
                        table_request = Some(piece);
                        table_closed = placement.closed;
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
                        (
                            RequestedDocumentSegment {
                                request: build.request,
                                pending,
                            },
                            placement.start,
                            digest,
                            placement.closed.is_some(),
                        )
                    }
                };
                if list.closed != closed {
                    return Err(Rejection::InvalidChunk);
                }
                if !list.closed {
                    if !matches!(&list.progress,ContainerProgress::Region(path) if !path.nested.is_empty())
                    {
                        list.ordinal += 1;
                    }
                    next_list = Some(list);
                }
                (segment, start, digest)
            } else {
                if let Some(block) = block {
                    root.children
                        .try_reserve_exact(1)
                        .map_err(|_| Rejection::WouldBlock)?;
                    root.children.push(block.clone());
                }
                let digest = super::refetch::closed_digest(&root)?;
                let segment = build.build_closed_block(root, first)?;
                let start = position
                    .append(segment.pending.segment.buffer())
                    .map_err(|_| Rejection::Unsupported)?;
                (segment, start, digest)
            };
            let sealed =
                Arc::get_mut(&mut segment.pending.segment).ok_or(Rejection::InvalidChunk)?;
            sealed.closed_position = Some(start);
            sealed.closed_end = Some(position);
            sealed.closed_digest = Some(digest);
            sealed.original_nodes = Some(original_nodes);
            sealed.list_request = list_request;
            sealed.list_closed = list_closed;
            sealed.table_request = table_request;
            sealed.table_closed = table_closed;
            sealed.region_request = region_request;
            sealed.region_closed = region_closed;
            sealed.region_path_request = region_path_request;
            sealed.region_path_closed = region_path_closed;
            sealed.closed_sequence = Some(header.sequence);
            sealed.closed_extent = Some(ClosedWindowExtent {
                first: stage.first_header,
                first_record: stage.first_record,
                last: header,
                last_record_exclusive: stage.last_record,
            });
            sealed.compact_closed_charge();
            let source_bytes = self
                .source_bytes
                .checked_add(stage.source_bytes)
                .ok_or(Rejection::InvalidChunk)?;
            Ok((segment, position, source_bytes, stage.end, next_list))
        })();
        match result {
            Ok((segment, position, source_bytes, end_occurrence, open_container)) => {
                let stage = self.staged.take().ok_or(Rejection::InvalidChunk)?;
                self.pending = Some(Prepared {
                    segment,
                    root: stage.root,
                    position,
                    source_bytes,
                    end_occurrence,
                    header,
                    root_left: stage.root_left,
                    open_container,
                });
                Ok(())
            }
            Err(reason) => {
                directory.abandon(request);
                if matches!(reason, Rejection::InvalidChunk | Rejection::Unsupported) {
                    self.staged = None;
                    self.state
                        .terminate(DocumentTerminal::Failed(ErrorCode::Unsupported));
                }
                Err(reason)
            }
        }
    }

    /// Compatibility convenience for a complete unit in one page. For
    /// fragmented units use ingest_page followed by prepare_staged.
    pub fn prepare(
        &mut self,
        transaction: &DocumentTransaction,
        directory: &mut DocumentDirectory,
        page: &AdmittedDocumentPage,
    ) -> Result<(), Rejection> {
        if !Arc::ptr_eq(&self.state, page.state()) {
            return Err(Rejection::Stale);
        }
        if !self
            .staged
            .as_ref()
            .is_some_and(|stage| stage.block.is_some() && stage.last_header == Some(page.header()))
        {
            // Do not partially consume a page through the compatibility API.
            // Split units must use the explicit progress result instead.
            if self.staged.is_some() {
                return Err(Rejection::WouldBlock);
            }
            let complete = page.records().iter().find_map(|record| match record {
                DocumentPageRecord::Enter(enter) if enter.parent_occurrence == Some(0) =>
                    Some(enter.occurrence),
                _ => None,
            }).is_some_and(|block| page.records().iter().any(|record|
                matches!(record, DocumentPageRecord::Leave { occurrence, .. } if *occurrence == block)));
            let units = page
                .records()
                .iter()
                .filter(|record| {
                    matches!(record,
                DocumentPageRecord::Enter(enter) if enter.parent_occurrence == Some(0))
                })
                .count();
            let streamed = page.records().iter().any(|record| match record {
                DocumentPageRecord::Enter(enter) if enter.parent_occurrence == Some(0) => {
                    page.aom_headers().iter().any(|header| {
                        header.occurrence == enter.occurrence
                            && streamed_container(page, enter, &header.node.role)
                    })
                }
                _ => false,
            });
            if !complete || units != 1 || streamed {
                return Err(Rejection::Unsupported);
            }
            if self.ingest_page(transaction, page)? != ClosedPageProgress::UnitReady {
                return Err(Rejection::InvalidChunk);
            }
        }
        self.prepare_staged(transaction, directory)
    }

    /// Drop unpublished work after retirement, without dropping visible
    /// windows/pins or waiting for unrelated native backing allocations.
    /// Called on the consumer side, never from a native or keyboard callback.
    pub fn drain_retired(
        &mut self,
        transaction: &DocumentTransaction,
        directory: &mut DocumentDirectory,
    ) -> Result<(), Rejection> {
        if !Arc::ptr_eq(&self.state, &transaction.state)
            || !Arc::ptr_eq(&self.state, &directory.state)
        {
            return Err(Rejection::Stale);
        }
        match self.state.validate(&transaction.sink) {
            Err(Rejection::Stale) => {
                self.state.terminate(DocumentTerminal::Superseded);
            }
            Err(Rejection::Protected) => {
                self.state
                    .terminate(DocumentTerminal::Failed(ErrorCode::Protected));
            }
            Err(reason) => return Err(reason),
            Ok(()) => return Err(Rejection::InvalidChunk),
        }
        if let Some(prepared) = self.pending.take() {
            directory.abandon(prepared.segment.request);
            drop(prepared);
        }
        self.staged = None;
        self.page_cursor = None;
        self.root = None;
        self.open_container = None;
        Ok(())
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
            root_left,
            open_container,
        } = prepared;
        let request = segment.request;
        match directory.install_inner(transaction, segment, true) {
            DirectoryInstallation::Installed { retired } => {
                if root.is_some() {
                    self.root = root;
                }
                self.position = position;
                self.next_occurrence = end_occurrence;
                if open_container.is_none() {
                    self.next_child += 1; // <= next_occurrence, already checked
                }
                self.open_container = open_container;
                self.source_bytes = source_bytes;
                if root_left {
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
                    root_left,
                    open_container,
                });
                ClosedBlockInstallation::Retry
            }
            DirectoryInstallation::Rejected(reason) => {
                directory.abandon(request);
                ClosedBlockInstallation::Rejected(reason)
            }
        }
    }

    pub(super) fn same_transfer(&self, transaction: &DocumentTransaction) -> bool {
        Arc::ptr_eq(&self.state, &transaction.state)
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
            || self.staged.is_some()
            || self.page_cursor.is_some()
            || self.open_container.is_some()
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
