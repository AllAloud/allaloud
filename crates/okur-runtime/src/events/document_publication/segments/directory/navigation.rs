//! Read-only navigation over committed windows of the existing VirtualBuffer.
//! No independent cursor, text engine, scheduler or action/output authority.
//! An evicted or unknown interval is never skipped as if it were empty.
use super::*;
use okur_core::linearize::ClosedBlockPosition;

/// Original admitted location and logical coordinates survive resident
/// eviction. They describe demand, not a reusable native range token.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClosedWindowDescriptor {
    pub anchor: DocumentWindowAnchor,
    pub extent: ClosedWindowExtent,
    pub start: ClosedBlockPosition,
    pub end: ClosedBlockPosition,
    pub list_request: Option<okur_core::linearize::ListWindowRequest>,
    pub list_closed: Option<okur_core::linearize::ClosedListExtent>,
    pub table_request: Option<okur_core::linearize::TableWindowRequest>,
    pub table_closed: Option<okur_core::linearize::ClosedTableExtent>,
    pub region_request: Option<okur_core::linearize::RegionWindowRequest>,
    pub region_closed: Option<okur_core::linearize::ClosedRegionExtent>,
    pub region_path_request: Option<okur_core::linearize::RegionPathRequest>,
    pub region_path_closed: Option<
        [Option<okur_core::linearize::ClosedRegionExtent>; okur_core::linearize::REGION_PATH_MAX],
    >,
}

impl Entry {
    pub(super) fn descriptor(&self) -> Option<ClosedWindowDescriptor> {
        Some(ClosedWindowDescriptor {
            anchor: self.anchor,
            extent: self.closed_extent?,
            start: self.closed_position?,
            end: self.closed_end?,
            list_request: self.list_request,
            list_closed: self.list_closed,
            table_request: self.table_request,
            table_closed: self.table_closed,
            region_request: self.region_request,
            region_closed: self.region_closed,
            region_path_request: self.region_path_request,
            region_path_closed: self.region_path_closed,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClosedStructure {
    Heading(Option<u32>),
    Link,
    List,
    Table,
    Landmark,
}

/// Demand identifies an evicted window. Unknown identifies a gap that
/// requires owner resolution/resnapshot; it is not end-of-document.
#[allow(clippy::large_enum_variant)]
pub enum ClosedStructureLookup {
    Found {
        segment: Arc<PublishedDocumentSegment>,
        local_offset: usize,
        global_offset: u64,
    },
    Demand(ClosedWindowDescriptor),
    Unknown {
        occurrence: u64,
    },
}

#[allow(clippy::large_enum_variant)]
pub enum ClosedLineLookup {
    Resident {
        segment: Arc<PublishedDocumentSegment>,
        local_line: usize,
    },
    Demand(ClosedWindowDescriptor),
    Unknown {
        line: u64,
    },
}

impl DocumentDirectory {
    pub fn closed_descriptor(
        &self,
        transaction: &DocumentTransaction,
        occurrence: u64,
    ) -> Result<Option<ClosedWindowDescriptor>, Rejection> {
        self.validate(transaction)?;
        if !self.closed_mode {
            return Err(Rejection::Unsupported);
        }
        Ok(self
            .entries
            .iter()
            .find(|entry| {
                let range = entry.anchor.range;
                range.logical_start <= occurrence && occurrence < range.logical_end
            })
            .and_then(Entry::descriptor))
    }

    /// Select a committed logical line, not a transport fragment. This
    /// supplies the bounded W3->W2 document window primitive; the caller
    /// still needs its independent original reading-session authority.
    pub fn closed_line(
        &self,
        transaction: &DocumentTransaction,
        line: u64,
    ) -> Result<ClosedLineLookup, Rejection> {
        Ok(
            match self.closed_text_unit(transaction, ClosedTextUnit::Line, line)? {
                ClosedTextLookup::Resident {
                    segment,
                    local_index,
                } => ClosedLineLookup::Resident {
                    segment,
                    local_line: local_index,
                },
                ClosedTextLookup::Demand(descriptor) => ClosedLineLookup::Demand(descriptor),
                ClosedTextLookup::Unknown { .. } => ClosedLineLookup::Unknown { line },
            },
        )
    }

    /// Search strictly forward from a known committed window and local
    /// normalized byte offset. Traverse only adjacent verified occurrence
    /// intervals; no skipping an evicted/forgotten interval even if a later
    /// resident window has a match. Reuse the original structural indexes.
    pub fn next_closed_structure(
        &self,
        transaction: &DocumentTransaction,
        origin: DocumentSegmentRange,
        local_offset: usize,
        kind: ClosedStructure,
    ) -> Result<ClosedStructureLookup, Rejection> {
        self.validate(transaction)?;
        if !self.closed_mode {
            return Err(Rejection::Unsupported);
        }
        if !origin.first.belongs_to(self.state.key.scope)
            || origin.logical_start >= origin.logical_end
        {
            return Err(Rejection::InvalidChunk);
        }
        let mut occurrence = origin.logical_start;
        let mut after = Some(local_offset);
        // The directory has a bounded number of entries; no recursive
        // traversal or repeated scans of the logical document.
        for _ in 0..self.entries.len() {
            let Some(entry) = self
                .entries
                .iter()
                .find(|entry| entry.anchor.range.logical_start == occurrence)
            else {
                return Ok(ClosedStructureLookup::Unknown { occurrence });
            };
            if after.is_some() && entry.anchor.range != origin {
                return Err(Rejection::Stale);
            }
            let descriptor = entry.descriptor().ok_or(Rejection::InvalidChunk)?;
            let Some(segment) = &entry.resident else {
                return Ok(ClosedStructureLookup::Demand(descriptor));
            };
            let buffer = segment.buffer();
            if after.is_some_and(|offset| {
                offset > buffer.text.len() || !buffer.text.is_char_boundary(offset)
            }) {
                return Err(Rejection::InvalidChunk);
            }
            if let Some(local_offset) = next_offset(buffer, after, kind) {
                let global_offset = descriptor
                    .start
                    .utf8
                    .checked_add(local_offset as u64)
                    .ok_or(Rejection::InvalidChunk)?;
                self.validate(transaction)?;
                return Ok(ClosedStructureLookup::Found {
                    segment: segment.clone(),
                    local_offset,
                    global_offset,
                });
            }
            occurrence = entry.anchor.range.logical_end;
            after = None;
        }
        Ok(ClosedStructureLookup::Unknown { occurrence })
    }
}

/// Strict structural-index search, not the higher-level keyboard command
/// policy (which may skip the current containing object).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClosedTextUnit {
    Line,
    Word,
    Paragraph,
    Sentence,
}

impl ClosedTextUnit {
    pub(super) fn ordinal(self, position: ClosedBlockPosition) -> u64 {
        match self {
            Self::Line => position.lines,
            Self::Word => position.words,
            Self::Paragraph => position.paragraphs,
            Self::Sentence => position.sentences,
        }
    }
}

#[allow(clippy::large_enum_variant)]
pub enum ClosedTextLookup {
    Resident {
        segment: Arc<PublishedDocumentSegment>,
        local_index: usize,
    },
    Demand(ClosedWindowDescriptor),
    Unknown {
        index: u64,
    },
}

impl DocumentDirectory {
    /// Global logical unit ordinal, with the same original VirtualBuffer
    /// local indices. No allocation or native work, no false end on a gap.
    pub fn closed_text_unit(
        &self,
        transaction: &DocumentTransaction,
        unit: ClosedTextUnit,
        index: u64,
    ) -> Result<ClosedTextLookup, Rejection> {
        self.validate(transaction)?;
        if !self.closed_mode {
            return Err(Rejection::Unsupported);
        }
        for entry in &self.entries {
            let descriptor = entry.descriptor().ok_or(Rejection::InvalidChunk)?;
            let start = unit.ordinal(descriptor.start);
            if start <= index && index < unit.ordinal(descriptor.end) {
                let Some(segment) = &entry.resident else {
                    return Ok(ClosedTextLookup::Demand(descriptor));
                };
                let local_index =
                    usize::try_from(index - start).map_err(|_| Rejection::InvalidChunk)?;
                let buffer = segment.buffer();
                let exists = match unit {
                    ClosedTextUnit::Line => buffer
                        .lines
                        .get(local_index)
                        .is_some_and(|line| line.line_index == local_index),
                    ClosedTextUnit::Word => buffer
                        .words
                        .get(local_index)
                        .is_some_and(|word| word.word_index == local_index),
                    ClosedTextUnit::Paragraph => buffer
                        .paragraphs
                        .get(local_index)
                        .is_some_and(|paragraph| paragraph.paragraph_index == local_index),
                    ClosedTextUnit::Sentence => buffer.sentence_unit(local_index).is_some(),
                };
                if !exists {
                    return Err(Rejection::InvalidChunk);
                }
                self.validate(transaction)?;
                return Ok(ClosedTextLookup::Resident {
                    segment: segment.clone(),
                    local_index,
                });
            }
        }
        Ok(ClosedTextLookup::Unknown { index })
    }

    /// Strict backward structural-index search. None means the actual
    /// committed document start was reached; an evicted or unknown earlier
    /// interval returns Demand/Unknown instead. Never skip a coverage gap.
    pub fn previous_closed_structure(
        &self,
        transaction: &DocumentTransaction,
        origin: DocumentSegmentRange,
        local_offset: usize,
        kind: ClosedStructure,
    ) -> Result<Option<ClosedStructureLookup>, Rejection> {
        self.validate(transaction)?;
        if !self.closed_mode {
            return Err(Rejection::Unsupported);
        }
        if !origin.first.belongs_to(self.state.key.scope)
            || origin.logical_start >= origin.logical_end
        {
            return Err(Rejection::InvalidChunk);
        }
        let mut occurrence = origin.logical_start;
        let mut before = Some(local_offset);
        for _ in 0..self.entries.len() {
            let entry = if before.is_some() {
                self.entries
                    .iter()
                    .find(|entry| entry.anchor.range.logical_start == occurrence)
            } else {
                self.entries
                    .iter()
                    .find(|entry| entry.anchor.range.logical_end == occurrence)
            };
            let Some(entry) = entry else {
                return Ok(Some(ClosedStructureLookup::Unknown {
                    occurrence: if before.is_some() {
                        occurrence
                    } else {
                        occurrence.saturating_sub(1)
                    },
                }));
            };
            if before.is_some() && entry.anchor.range != origin {
                return Err(Rejection::Stale);
            }
            let descriptor = entry.descriptor().ok_or(Rejection::InvalidChunk)?;
            let Some(segment) = &entry.resident else {
                return Ok(Some(ClosedStructureLookup::Demand(descriptor)));
            };
            let buffer = segment.buffer();
            if before.is_some_and(|offset| {
                offset > buffer.text.len() || !buffer.text.is_char_boundary(offset)
            }) {
                return Err(Rejection::InvalidChunk);
            }
            if let Some(local_offset) = structure_offsets(buffer, kind)
                .filter(|offset| before.is_none_or(|before| *offset < before))
                .max()
            {
                let global_offset = descriptor
                    .start
                    .utf8
                    .checked_add(local_offset as u64)
                    .ok_or(Rejection::InvalidChunk)?;
                self.validate(transaction)?;
                return Ok(Some(ClosedStructureLookup::Found {
                    segment: segment.clone(),
                    local_offset,
                    global_offset,
                }));
            }
            occurrence = entry.anchor.range.logical_start;
            if occurrence == 0 {
                self.validate(transaction)?;
                return Ok(None);
            }
            before = None;
        }
        Ok(Some(ClosedStructureLookup::Unknown {
            occurrence: occurrence.saturating_sub(1),
        }))
    }
}

// One bounded iterator over the original indexes. The active branch borrows
// only its corresponding index; no boxing or new materialized collection.
fn structure_offsets(
    buffer: &VirtualBuffer,
    kind: ClosedStructure,
) -> impl Iterator<Item = usize> + '_ {
    let headings = if matches!(kind, ClosedStructure::Heading(_)) {
        buffer.headings.as_slice()
    } else {
        &[]
    };
    let offsets = match kind {
        ClosedStructure::Heading(_) => &[],
        ClosedStructure::Link => buffer.links.as_slice(),
        ClosedStructure::List => buffer.lists.as_slice(),
        ClosedStructure::Table => buffer.table_offsets.as_slice(),
        ClosedStructure::Landmark => buffer.landmarks.as_slice(),
    };
    headings
        .iter()
        .filter_map(move |(offset, actual)| {
            if let ClosedStructure::Heading(level) = kind {
                level
                    .is_none_or(|level| level == *actual)
                    .then_some(*offset)
            } else {
                None
            }
        })
        .chain(offsets.iter().copied())
}

fn next_offset(
    buffer: &VirtualBuffer,
    after: Option<usize>,
    kind: ClosedStructure,
) -> Option<usize> {
    structure_offsets(buffer, kind).find(|offset| after.is_none_or(|after| *offset > after))
}

/// Row/column coordinates are original one-based table coordinates, never
/// row indices in a partial TableGrid. A pin is not action/output authority.
#[allow(clippy::large_enum_variant)]
pub enum ClosedTableCellLookup {
    Resident {
        segment: Arc<PublishedDocumentSegment>,
        cell_index: usize,
    },
    Demand(ClosedWindowDescriptor),
    MissingCell,
    Unknown {
        row: usize,
        col: usize,
    },
}

impl DocumentDirectory {
    /// Look up a streamed table cell without skipping absent row coverage.
    /// A resident ragged row can prove MissingCell; an evicted/forgotten
    /// row cannot. This is not the legacy whole-table cursor.
    pub fn closed_table_cell(
        &self,
        transaction: &DocumentTransaction,
        table_id: usize,
        row: usize,
        col: usize,
    ) -> Result<ClosedTableCellLookup, Rejection> {
        self.validate(transaction)?;
        if !self.closed_mode {
            return Err(Rejection::Unsupported);
        }
        if row == 0 || col == 0 {
            return Err(Rejection::InvalidChunk);
        }
        let Some(entry) = self.entries.iter().find(|entry| {
            entry
                .table_request
                .is_some_and(|request| request.table_id == table_id && request.ordinal == row - 1)
        }) else {
            return Ok(ClosedTableCellLookup::Unknown { row, col });
        };
        let descriptor = entry.descriptor().ok_or(Rejection::InvalidChunk)?;
        let Some(segment) = &entry.resident else {
            return Ok(ClosedTableCellLookup::Demand(descriptor));
        };
        let data = segment.table_row().ok_or(Rejection::InvalidChunk)?;
        let index = col - 1;
        match data.cells.get(index) {
            Some(cell) if cell.row == row && cell.col == col && data.table_id == table_id => {
                self.validate(transaction)?;
                Ok(ClosedTableCellLookup::Resident {
                    segment: segment.clone(),
                    cell_index: index,
                })
            }
            Some(_) => Err(Rejection::InvalidChunk),
            None => Ok(ClosedTableCellLookup::MissingCell),
        }
    }
}
