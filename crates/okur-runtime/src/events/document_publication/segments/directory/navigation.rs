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
        self.validate(transaction)?;
        if !self.closed_mode {
            return Err(Rejection::Unsupported);
        }
        for entry in &self.entries {
            let Some(descriptor) = entry.descriptor() else {
                return Err(Rejection::InvalidChunk);
            };
            if descriptor.start.lines <= line && line < descriptor.end.lines {
                return Ok(match &entry.resident {
                    Some(segment) => {
                        let local_line = usize::try_from(line - descriptor.start.lines)
                            .map_err(|_| Rejection::InvalidChunk)?;
                        if segment.buffer().lines.get(local_line).is_none() {
                            return Err(Rejection::InvalidChunk);
                        }
                        self.validate(transaction)?;
                        ClosedLineLookup::Resident {
                            segment: segment.clone(),
                            local_line,
                        }
                    }
                    None => ClosedLineLookup::Demand(descriptor),
                });
            }
        }
        Ok(ClosedLineLookup::Unknown { line })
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

fn next_offset(
    buffer: &VirtualBuffer,
    after: Option<usize>,
    kind: ClosedStructure,
) -> Option<usize> {
    let eligible = |offset: usize| after.is_none_or(|after| offset > after);
    match kind {
        ClosedStructure::Heading(level) => buffer
            .headings
            .iter()
            .find(|(offset, actual)| {
                eligible(*offset) && level.is_none_or(|level| level == *actual)
            })
            .map(|(offset, _)| *offset),
        ClosedStructure::Link => buffer
            .links
            .iter()
            .copied()
            .find(|offset| eligible(*offset)),
        ClosedStructure::List => buffer
            .lists
            .iter()
            .copied()
            .find(|offset| eligible(*offset)),
        ClosedStructure::Table => buffer
            .table_offsets
            .iter()
            .copied()
            .find(|offset| eligible(*offset)),
        ClosedStructure::Landmark => buffer
            .landmarks
            .iter()
            .copied()
            .find(|offset| eligible(*offset)),
    }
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
