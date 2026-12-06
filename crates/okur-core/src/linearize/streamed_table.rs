//! Bounded row windows over the original table renderer. The native owner
//! must establish the original dimensions and first column-header values
//! under the same revision, including absence of a header. This isolated
//! primitive does not grant native acquisition, navigation or speech
//! authority. A row window is deliberately not a complete TableGrid.
use super::*;
use crate::semantic_contract::ErrorCode;

pub const TABLE_WINDOW_MAX_COLUMNS: usize = CLOSED_BLOCK_MAX_NODES - 3;

/// Dimensions and original row ordinal, not a local single-row table.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TableWindowRequest {
    pub table_id: usize,
    pub rows: usize,
    pub cols: usize,
    pub ordinal: usize,
    pub include_title: bool,
}

/// The owner independently establishes the earliest column header in each
/// column (including exact absence). Retain only this bounded context,
/// never the full table. A caller must charge its allocation separately.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TableColumnContext {
    headers: Vec<Option<String>>,
}
impl TableColumnContext {
    pub fn new(headers: Vec<Option<String>>) -> Result<Self, ErrorCode> {
        if headers.len() > TABLE_WINDOW_MAX_COLUMNS
            || headers.capacity() > TABLE_WINDOW_MAX_COLUMNS
            || headers
                .iter()
                .flatten()
                .any(|s| s.capacity() > CLOSED_BLOCK_MAX_FIELD)
            || headers
                .iter()
                .flatten()
                .try_fold(0usize, |n, s| n.checked_add(s.capacity()))
                .is_none_or(|n| n > CLOSED_BLOCK_MAX_STRINGS)
        {
            return Err(ErrorCode::InvalidBudget);
        }
        Ok(Self { headers })
    }
    /// Conservative capacity-based allocation estimate, separate from
    /// the owning struct's inline storage. Not measured allocator RSS.
    pub fn retained_heap_bytes(&self) -> Option<usize> {
        self.headers.iter().flatten().try_fold(
            self.headers
                .capacity()
                .checked_mul(std::mem::size_of::<Option<String>>())?
                .checked_add(32)?,
            |n, s| n.checked_add(s.capacity())?.checked_add(32),
        )
    }
    pub fn headers(&self) -> &[Option<String>] {
        &self.headers
    }
}

pub struct TableRowWindow {
    pub buffer: VirtualBuffer,
    /// Actual global row numbers, local byte offsets. Not a partial
    /// TableGrid passed to legacy full-table navigation.
    pub cells: Vec<TableCellInfo>,
    pub caption: Option<String>,
    pub table_id: usize,
    pub aria_grid: bool,
    pub open: Option<usize>,
    pub close: Option<usize>,
    request: TableWindowRequest,
    close_end: Option<usize>,
}

/// Shared row rendering result before the surrounding path is sealed.
/// Offsets are relative to the same builder as the enclosing regions.
pub struct RenderedTableRow {
    pub cells: Vec<TableCellInfo>,
    pub caption: Option<String>,
    pub table_id: usize,
    pub aria_grid: bool,
    pub open: Option<usize>,
    pub close: Option<(usize, usize)>,
    request: TableWindowRequest,
}

impl RenderedTableRow {
    pub fn into_window(self, buffer: VirtualBuffer) -> TableRowWindow {
        TableRowWindow {
            buffer,
            cells: self.cells,
            caption: self.caption,
            table_id: self.table_id,
            aria_grid: self.aria_grid,
            open: self.open,
            close: self.close.map(|(line, _)| line),
            close_end: self.close.map(|(_, end)| end),
            request: self.request,
        }
    }
}

pub(super) fn render_table_row_into(
    builder: &mut Builder<'_>,
    table: &AomNode,
    request: TableWindowRequest,
    context: &TableColumnContext,
) -> Result<RenderedTableRow, ErrorCode> {
    if request.rows == 0
        || request.ordinal >= request.rows
        || request.cols == 0
        || request.cols > TABLE_WINDOW_MAX_COLUMNS
        || context.headers.len() != request.cols
        || (request.include_title && request.ordinal != 0)
    {
        return Err(ErrorCode::InvalidBoundary);
    }
    if table.id != request.table_id
        || table.role != Role::Table
        || table.states.hidden
        || table.states.focusable == Some(true)
        || table.children.len() != 1
    {
        return Err(ErrorCode::Unsupported);
    }
    let row = table.children.first().ok_or(ErrorCode::InvalidBoundary)?;
    if row.role != Role::TableRow
        || row.children.is_empty()
        || row.children.len() > request.cols
        || row.children.iter().any(|cell| cell.role != Role::TableCell)
    {
        return Err(ErrorCode::Unsupported);
    }
    if !builder.announces(WebStructure::TableOrGrid) {
        return Err(ErrorCode::Unsupported);
    }
    let first = request.ordinal == 0;
    let last = request.ordinal + 1 == request.rows;
    let aria_grid = attr(table, "aria_role") == Some("grid");
    builder.buffer.mark_readable(table.id);
    let open =
        first.then(|| builder.emit_table_start(table, request.cols, request.rows, aria_grid));
    let caption = table.name.as_deref().map(squash).filter(|n| !n.is_empty());
    if first {
        if let Some(name) = &caption {
            if attr(table, "named_outside") != Some("true") {
                builder.emit_boundary(table.id, Role::Text, name);
            }
        }
    }
    let mut cells = builder.visit_table_row(table, row, request.ordinal + 1);
    Builder::resolve_table_row_headers(&mut cells, context.headers());
    builder.flush();
    let close = last.then(|| {
        let line = builder.emit_table_end(table, aria_grid);
        (line, builder.offset())
    });
    if let Some(open) = open {
        builder.buffer.table_offsets.push(open);
    }
    Ok(RenderedTableRow {
        cells,
        caption,
        table_id: table.id,
        aria_grid,
        open,
        close,
        request,
    })
}

pub fn build_table_row_window(
    root: AomNode,
    request: TableWindowRequest,
    context: &TableColumnContext,
) -> Result<TableRowWindow, ErrorCode> {
    inspect_closed_document_block(&root)?;
    let table = root.children.first().ok_or(ErrorCode::InvalidBoundary)?;
    let mut builder = page_builder(&root);
    if request.include_title {
        let title = root.name.as_deref().map(squash).unwrap_or_default();
        if !title.is_empty() {
            builder.emit_boundary(root.id, Role::Document, &title);
        }
    }
    let row = render_table_row_into(&mut builder, table, request, context)?;
    let (buffer, annotations) = finish_builder(builder);
    if buffer
        .lines
        .first()
        .is_some_and(|line| line.text.is_empty())
    {
        return Err(ErrorCode::Unsupported);
    }
    let buffer = seal_page(root, buffer, annotations);
    buffer.prepare_segment_indices();
    Ok(row.into_window(buffer))
}

/// Constant-sized sequence and global extent for installed rows. This
/// validates owner-supplied column context against the first actual header
/// in each column. The producer must still establish that context BEFORE
/// publishing a row; a contradiction requires cancellation/resnapshot.
#[derive(Clone)]
pub struct TableWindowProgress {
    rows: usize,
    cols: usize,
    next: usize,
    table_id: usize,
    position: ClosedBlockPosition,
    open: Option<u64>,
    seen_headers: [bool; TABLE_WINDOW_MAX_COLUMNS],
    max_cols: usize,
    context: TableColumnContext,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClosedTableExtent {
    pub table_id: usize,
    pub rows: usize,
    pub cols: usize,
    pub start: u64,
    pub end: u64,
    pub end_line: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TableWindowPlacement {
    pub start: ClosedBlockPosition,
    pub end: ClosedBlockPosition,
    pub closed: Option<ClosedTableExtent>,
}
impl TableWindowProgress {
    pub fn new(
        table_id: usize,
        rows: usize,
        cols: usize,
        position: ClosedBlockPosition,
        context: TableColumnContext,
    ) -> Result<Self, ErrorCode> {
        if rows == 0
            || cols == 0
            || cols > TABLE_WINDOW_MAX_COLUMNS
            || context.headers.len() != cols
        {
            return Err(ErrorCode::InvalidBoundary);
        }
        Ok(Self {
            rows,
            cols,
            next: 0,
            table_id,
            position,
            open: None,
            seen_headers: [false; TABLE_WINDOW_MAX_COLUMNS],
            max_cols: 0,
            context,
        })
    }
    pub fn context(&self) -> &TableColumnContext {
        &self.context
    }
    pub fn request(&self, include_title: bool) -> Option<TableWindowRequest> {
        (self.next < self.rows).then_some(TableWindowRequest {
            table_id: self.table_id,
            rows: self.rows,
            cols: self.cols,
            ordinal: self.next,
            include_title,
        })
    }
    pub fn installed(
        &mut self,
        request: TableWindowRequest,
        window: &TableRowWindow,
        context: &TableColumnContext,
    ) -> Result<TableWindowPlacement, ErrorCode> {
        if self.request(request.include_title) != Some(request)
            || window.request != request
            || window.table_id != self.table_id
            || context != &self.context
            || window.open.is_some() != (self.next == 0)
            || window.close.is_some() != (self.next + 1 == self.rows)
        {
            return Err(ErrorCode::InvalidBoundary);
        }
        let mut seen = self.seen_headers;
        for (column, cell) in window.cells.iter().enumerate() {
            let known = seen.get_mut(column).ok_or(ErrorCode::InvalidBoundary)?;
            if cell.is_col_header && !*known {
                if context.headers.get(column).and_then(Option::as_deref)
                    != Some(cell.text.as_str())
                {
                    return Err(ErrorCode::InvalidBoundary);
                }
                *known = true;
            }
            if !cell.is_col_header
                && cell.col_header.as_deref()
                    != context.headers.get(column).and_then(Option::as_deref)
            {
                return Err(ErrorCode::InvalidBoundary);
            }
        }
        let max_cols = self.max_cols.max(window.cells.len());
        let last = self.next + 1 == self.rows;
        if last
            && (max_cols != self.cols
                || context
                    .headers
                    .iter()
                    .enumerate()
                    .any(|(i, header)| header.is_some() != seen.get(i).copied().unwrap_or(false)))
        {
            return Err(ErrorCode::InvalidBoundary);
        }
        let mut position = self.position;
        let start = position.append(&window.buffer)?;
        let open = match window.open {
            Some(offset) => Some(
                start
                    .utf8
                    .checked_add(offset as u64)
                    .ok_or(ErrorCode::InvalidBoundary)?,
            ),
            None => self.open,
        };
        let closed = match window.close {
            Some(offset) => Some(ClosedTableExtent {
                table_id: self.table_id,
                rows: self.rows,
                cols: self.cols,
                start: open.ok_or(ErrorCode::InvalidBoundary)?,
                end: start
                    .utf8
                    .checked_add(window.close_end.ok_or(ErrorCode::InvalidBoundary)? as u64)
                    .ok_or(ErrorCode::InvalidBoundary)?,
                end_line: start
                    .utf8
                    .checked_add(offset as u64)
                    .ok_or(ErrorCode::InvalidBoundary)?,
            }),
            None => None,
        };
        self.position = position;
        self.seen_headers = seen;
        self.max_cols = max_cols;
        self.open = open;
        self.next += 1;
        Ok(TableWindowPlacement {
            start,
            end: position,
            closed,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn root(rows: Vec<AomNode>) -> AomNode {
        AomNode::new(0, Role::Document)
            .with_name("Fixture")
            .with_children(vec![AomNode::new(1, Role::Table)
                .with_name("Records")
                .with_children(rows)])
    }
    fn row(i: usize) -> AomNode {
        let id = 2 + i * 4;
        let mut a = AomNode::new(id + 1, Role::TableCell).with_text(format!("Row {i}"));
        a.attributes.insert("scope".into(), "row".into());
        a.attributes.insert("tag".into(), "th".into());
        let mut b = AomNode::new(id + 2, Role::TableCell).with_text(if i == 5 {
            "Column B".into()
        } else {
            format!("B {i} e\u{301}😀")
        });
        if i == 5 {
            b.attributes.insert("scope".into(), "col".into());
            b.attributes.insert("tag".into(), "th".into());
        }
        let c = AomNode::new(id + 3, Role::TableCell).with_text(format!("C {i}"));
        AomNode::new(id, Role::TableRow).with_children(vec![a, b, c])
    }
    #[test]
    fn tall_table_rows_match_original_with_late_column_header() -> Result<(), ErrorCode> {
        const ROWS: usize = 3000;
        let context = TableColumnContext::new(vec![None, Some("Column B".into()), None])?;
        let full = VirtualBuffer::from_aom_owned(root((0..ROWS).map(row).collect()));
        let table = full.tables.first().ok_or(ErrorCode::Fault)?;
        let mut progress =
            TableWindowProgress::new(1, ROWS, 3, ClosedBlockPosition::default(), context.clone())?;
        let mut text = String::new();
        let mut lines = Vec::new();
        let mut words = Vec::new();
        let mut paragraphs = Vec::new();
        let mut spans = Vec::new();
        let mut cells = Vec::new();
        let mut table_offsets = Vec::new();
        for i in 0..ROWS {
            let request = progress.request(i == 0).ok_or(ErrorCode::Fault)?;
            let window = build_table_row_window(root(vec![row(i)]), request, &context)?;
            let place = progress.installed(request, &window, &context)?;
            assert_eq!(window.caption, table.caption);
            let base = place.start;
            let offset = usize::try_from(base.utf8).map_err(|_| ErrorCode::Fault)?;
            let buffer = window.buffer;
            if !text.is_empty() && !buffer.text.is_empty() {
                text.push('\n');
            }
            text.push_str(&buffer.text);
            for mut line in buffer.lines {
                line.line_index += base.lines as usize;
                line.start_offset += offset;
                line.end_offset += offset;
                lines.push(line);
            }
            for mut word in buffer.words {
                word.word_index += base.words as usize;
                word.start_offset += offset;
                word.end_offset += offset;
                words.push(word);
            }
            for mut paragraph in buffer.paragraphs {
                paragraph.paragraph_index += base.paragraphs as usize;
                paragraph.start_offset += offset;
                paragraph.end_offset += offset;
                paragraphs.push(paragraph);
            }
            for mut span in buffer.spans {
                span.start_offset += offset;
                span.end_offset += offset;
                spans.push(span);
            }
            table_offsets.extend(buffer.table_offsets.into_iter().map(|n| n + offset));
            cells.push(
                window
                    .cells
                    .into_iter()
                    .map(|mut c| {
                        c.offset += offset;
                        c
                    })
                    .collect::<Vec<_>>(),
            );
            if let Some(closed) = place.closed {
                assert_eq!(i + 1, ROWS);
                assert_eq!(closed.start as usize, table.start_offset);
                assert_eq!(closed.end as usize, table.end_offset);
                assert_eq!(closed.end_line as usize, table.end_line);
                spans.push(BufferSpan {
                    start_offset: closed.start as usize,
                    end_offset: closed.end as usize,
                    node_id: closed.table_id,
                    role: Role::Table,
                });
            }
        }
        assert!(progress.request(false).is_none());
        assert_eq!(text, full.text);
        assert_eq!(lines, full.lines);
        assert_eq!(words, full.words);
        assert_eq!(paragraphs, full.paragraphs);
        assert_eq!(spans, full.spans);
        assert_eq!(cells, table.cells);
        assert_eq!(table_offsets, full.table_offsets);
        Ok(())
    }

    #[test]
    fn incorrect_header_evidence_does_not_advance_progress() -> Result<(), ErrorCode> {
        let wrong = TableColumnContext::new(vec![None, Some("wrong".into()), None])?;
        let mut progress =
            TableWindowProgress::new(1, 1, 3, ClosedBlockPosition::default(), wrong.clone())?;
        let request = progress.request(true).ok_or(ErrorCode::Fault)?;
        let window = build_table_row_window(root(vec![row(5)]), request, &wrong)?;
        assert_eq!(
            progress.installed(request, &window, &wrong),
            Err(ErrorCode::InvalidBoundary)
        );
        assert_eq!(progress.request(true), Some(request));
        let good = TableColumnContext::new(vec![None, Some("Column B".into()), None])?;
        let window = build_table_row_window(root(vec![row(5)]), request, &good)?;
        assert_eq!(
            progress.installed(request, &window, &good),
            Err(ErrorCode::InvalidBoundary)
        );
        let mut progress =
            TableWindowProgress::new(1, 1, 3, ClosedBlockPosition::default(), good.clone())?;
        assert!(progress
            .installed(request, &window, &good)?
            .closed
            .is_some());
        Ok(())
    }
}
