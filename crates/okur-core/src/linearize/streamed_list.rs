//! Bounded top-level list windows using the existing Builder, not an
//! alternative list interpreter. Original list count must be independently
//! observed and each item supplied in verified structural order. The input
//! and output owners must reserve their existing resource allowances first.
//! Only the announced, context-complete list subset is supported.
use super::*;
use crate::semantic_contract::ErrorCode;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ListWindowRequest {
    pub total_items: usize,
    pub ordinal: usize,
    pub include_title: bool,
}

/// The enclosing list's span is a separate constant-size global record;
/// it is never fabricated as a closed local span in an intermediate window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ListWindowBoundary {
    pub list_id: usize,
    pub open: Option<usize>,
    pub close: Option<usize>,
}

pub struct ListWindow {
    pub buffer: VirtualBuffer,
    pub boundary: ListWindowBoundary,
    request: ListWindowRequest,
}

/// Independently bounded original document/list header plus ONE complete
/// child. A zero-item list is represented by its actual empty list.
/// No new list/container identity is minted, and no repeated title or
/// list count/end announcement on interior windows.
/// The legacy list-item flush closes the link punctuation boundary. Pending
/// flow marks that could cross that boundary are explicitly unsupported.
pub fn build_list_window(
    root: AomNode,
    request: ListWindowRequest,
) -> Result<ListWindow, ErrorCode> {
    inspect_closed_document_block(&root)?;
    if request.include_title && request.ordinal != 0 {
        return Err(ErrorCode::InvalidBoundary);
    }
    let list = root.children.first().ok_or(ErrorCode::InvalidBoundary)?;
    if list.role != Role::List
        || list.id == root.id
        || list.states.hidden
        || list.states.focusable == Some(true)
        || list
            .attributes
            .keys()
            .any(|key| key != crate::aom::UNIQUE_ID_ATTR)
    {
        return Err(ErrorCode::Unsupported);
    }
    let first = request.ordinal == 0;
    let last = if request.total_items == 0 {
        if !first || !list.children.is_empty() {
            return Err(ErrorCode::InvalidBoundary);
        }
        true
    } else {
        if request.ordinal >= request.total_items || list.children.len() != 1 {
            return Err(ErrorCode::InvalidBoundary);
        }
        request.ordinal + 1 == request.total_items
    };
    let mut builder = page_builder(&root);
    if !builder.announces(WebStructure::List) {
        return Err(ErrorCode::Unsupported);
    }
    if request.include_title {
        let title = root.name.as_deref().map(squash).unwrap_or_default();
        if !title.is_empty() {
            builder.emit_boundary(root.id, Role::Document, &title);
        }
    }
    builder.buffer.mark_readable(list.id);
    let open = first.then(|| builder.emit_list_start(list, request.total_items));
    builder.list_depth = 1;
    if let Some(item) = list.children.first() {
        builder.visit(item, Some(list));
    }
    builder.flush();
    builder.list_depth = 0;
    // The existing list-item flush resets punctuation absorption. Reject
    // any remaining cross-window flow state instead of inventing a cut.
    if !last && (builder.absorb_punctuation_into.is_some() || !builder.pending_marks.is_empty()) {
        return Err(ErrorCode::Unsupported);
    }
    let close = last.then(|| builder.emit_list_end(list, 0));
    let list_id = list.id;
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
    Ok(ListWindow {
        buffer,
        request,
        boundary: ListWindowBoundary {
            list_id,
            open,
            close,
        },
    })
}

/// Constant-space sequence and global list extent. The caller advances it
/// only for installed windows, not for acquired or merely staged pieces.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ListWindowProgress {
    total_items: usize,
    next: usize,
    list_id: usize,
    open: Option<u64>,
    position: ClosedBlockPosition,
    complete: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ListWindowPlacement {
    pub start: ClosedBlockPosition,
    pub end: ClosedBlockPosition,
    /// Global original list span and last-line offset, once verified closed.
    pub closed: Option<ClosedListExtent>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClosedListExtent {
    pub list_id: usize,
    pub start: u64,
    pub end: u64,
    pub end_line: u64,
}

impl ListWindowProgress {
    pub fn new(list_id: usize, total_items: usize, position: ClosedBlockPosition) -> Self {
        Self {
            total_items,
            next: 0,
            list_id,
            open: None,
            position,
            complete: false,
        }
    }

    pub fn request(&self, include_title: bool) -> Option<ListWindowRequest> {
        (!self.complete).then_some(ListWindowRequest {
            total_items: self.total_items,
            ordinal: self.next,
            include_title,
        })
    }

    pub fn installed(
        &mut self,
        request: ListWindowRequest,
        window: &ListWindow,
    ) -> Result<ListWindowPlacement, ErrorCode> {
        if self.request(request.include_title) != Some(request)
            || window.request != request
            || window.boundary.list_id != self.list_id
        {
            return Err(ErrorCode::InvalidBoundary);
        }
        let last = self.total_items == 0 || self.next + 1 == self.total_items;
        if window.boundary.open.is_some() != (self.next == 0)
            || window.boundary.close.is_some() != last
        {
            return Err(ErrorCode::InvalidBoundary);
        }
        let mut position = self.position;
        let start = position.append(&window.buffer)?;
        let open = match window.boundary.open {
            Some(offset) => Some(
                start
                    .utf8
                    .checked_add(offset as u64)
                    .ok_or(ErrorCode::InvalidBoundary)?,
            ),
            None => self.open,
        };
        let closed = match window.boundary.close {
            Some(offset) => Some(ClosedListExtent {
                list_id: self.list_id,
                start: open.ok_or(ErrorCode::InvalidBoundary)?,
                end: position.utf8,
                end_line: start
                    .utf8
                    .checked_add(offset as u64)
                    .ok_or(ErrorCode::InvalidBoundary)?,
            }),
            None => None,
        };
        self.position = position;
        self.open = open;
        self.complete = last;
        if !last {
            self.next += 1;
        }
        Ok(ListWindowPlacement {
            start,
            end: position,
            closed,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(item: Option<AomNode>) -> AomNode {
        let list = AomNode::new(1, Role::List).with_children(item.into_iter().collect());
        AomNode::new(0, Role::Document)
            .with_name("Fixture")
            .with_children(vec![list])
    }

    fn item(ordinal: usize) -> AomNode {
        let id = 2 + ordinal * 5;
        AomNode::new(id, Role::ListItem).with_children(vec![
            AomNode::new(id + 1, Role::Text).with_text(format!("Item {ordinal} e\u{301}😀 ")),
            AomNode::new(id + 2, Role::List).with_children(vec![AomNode::new(
                id + 3,
                Role::ListItem,
            )
            .with_text("Nested")]),
            AomNode::new(id + 4, Role::Text).with_text("Tail"),
        ])
    }

    #[test]
    fn large_list_windows_match_existing_linearizer() -> Result<(), ErrorCode> {
        const ITEMS: usize = 2500;
        let mut full = root(None);
        full.children.first_mut().ok_or(ErrorCode::Fault)?.children =
            (0..ITEMS).map(item).collect();
        let reference = VirtualBuffer::from_aom_owned(full);
        let mut progress = ListWindowProgress::new(1, ITEMS, ClosedBlockPosition::default());
        let mut text = String::new();
        let mut lines = Vec::new();
        let mut words = Vec::new();
        let mut paragraphs = Vec::new();
        let mut spans = Vec::new();
        let mut lists = Vec::new();
        let mut items = Vec::new();
        let mut bounded = Vec::new();
        for i in 0..ITEMS {
            let request = progress.request(i == 0).ok_or(ErrorCode::Fault)?;
            let window = build_list_window(root(Some(item(i))), request)?;
            assert_eq!(window.boundary.open.is_some(), i == 0);
            assert_eq!(window.boundary.close.is_some(), i + 1 == ITEMS);
            let placement = progress.installed(request, &window)?;
            let base = placement.start;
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
            lists.extend(buffer.lists.into_iter().map(|off| off + offset));
            items.extend(buffer.list_items.into_iter().map(|off| off + offset));
            bounded.extend(
                buffer
                    .bounded
                    .into_iter()
                    .map(|(start, end)| (start + offset, end + offset)),
            );
            if let Some(closed) = placement.closed {
                assert_eq!(i + 1, ITEMS);
                bounded.push((closed.start as usize, closed.end_line as usize));
                spans.push(BufferSpan {
                    start_offset: closed.start as usize,
                    end_offset: closed.end as usize,
                    node_id: closed.list_id,
                    role: Role::List,
                });
            }
        }
        assert!(progress.request(false).is_none());
        assert_eq!(text, reference.text);
        assert_eq!(lines, reference.lines);
        assert_eq!(words, reference.words);
        assert_eq!(paragraphs, reference.paragraphs);
        assert_eq!(spans, reference.spans);
        assert_eq!(lists, reference.lists);
        assert_eq!(items, reference.list_items);
        assert_eq!(bounded, reference.bounded);
        Ok(())
    }

    #[test]
    fn empty_list_and_link_punctuation_boundary() -> Result<(), ErrorCode> {
        let request = ListWindowRequest {
            total_items: 0,
            ordinal: 0,
            include_title: true,
        };
        let window = build_list_window(root(None), request)?;
        let reference = VirtualBuffer::from_aom_owned(root(None));
        assert_eq!(window.buffer.text, reference.text);
        assert_eq!(window.buffer.lines, reference.lines);
        let mut progress = ListWindowProgress::new(1, 0, ClosedBlockPosition::default());
        assert!(progress.installed(request, &window)?.closed.is_some());
        assert_eq!(
            progress.installed(request, &window),
            Err(ErrorCode::InvalidBoundary)
        );
        // A following item's punctuation must not attach to the previous
        // link; both the ordinary and incremental Builder flush here.
        let link = AomNode::new(2, Role::ListItem).with_children(vec![AomNode::new(
            3,
            Role::Link { href: None },
        )
        .with_text("link")]);
        let punct = AomNode::new(4, Role::ListItem).with_text(", next");
        let request = ListWindowRequest {
            total_items: 2,
            ordinal: 0,
            include_title: true,
        };
        let first = build_list_window(root(Some(link.clone())), request)?;
        let next = ListWindowRequest {
            ordinal: 1,
            include_title: false,
            ..request
        };
        let second = build_list_window(root(Some(punct.clone())), next)?;
        let mut full = root(None);
        full.children.first_mut().ok_or(ErrorCode::Fault)?.children = vec![link, punct];
        let reference = VirtualBuffer::from_aom_owned(full);
        assert_eq!(
            format!("{}\n{}", first.buffer.text, second.buffer.text),
            reference.text
        );
        let mut progress = ListWindowProgress::new(1, 2, ClosedBlockPosition::default());
        assert_eq!(
            progress.installed(next, &second),
            Err(ErrorCode::InvalidBoundary)
        );
        assert!(progress.installed(request, &first)?.closed.is_none());
        assert_eq!(
            progress.installed(next, &first),
            Err(ErrorCode::InvalidBoundary)
        );
        assert!(progress.installed(next, &second)?.closed.is_some());
        Ok(())
    }
}
