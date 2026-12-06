//! Bounded announced landmark and quotation windows. Reuse the legacy
//! classifier, renderer and paragraph boundaries. Only independently
//! closed direct block children can be separated; inline runs cannot.
use super::*;
use crate::semantic_contract::ErrorCode;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RegionWindowRequest {
    pub region_id: usize,
    pub children: usize,
    pub ordinal: usize,
    pub include_title: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClosedRegionExtent {
    pub region_id: usize,
    pub start: u64,
    pub end: u64,
    pub end_line: u64,
}

pub struct RegionWindow {
    pub buffer: VirtualBuffer,
    pub open: Option<usize>,
    pub close: Option<usize>,
    request: RegionWindowRequest,
}

pub fn build_region_window(
    root: AomNode,
    request: RegionWindowRequest,
) -> Result<RegionWindow, ErrorCode> {
    inspect_closed_document_block(&root)?;
    let region = root.children.first().ok_or(ErrorCode::InvalidBoundary)?;
    if region.id != request.region_id
        || request.children == 0
        || request.ordinal >= request.children
        || region.children.len() != 1
        || (request.include_title && request.ordinal != 0)
    {
        return Err(ErrorCode::InvalidBoundary);
    }
    if !matches!(region.role, Role::Landmark { .. } | Role::BlockQuote)
        || is_hidden(region)
        || region.states.focusable == Some(true)
        || region
            .attributes
            .keys()
            .any(|key| key != crate::aom::UNIQUE_ID_ATTR)
    {
        return Err(ErrorCode::Unsupported);
    }
    let child = region.children.first().ok_or(ErrorCode::InvalidBoundary)?;
    if is_hidden(child)
        || !matches!(
            child.role,
            Role::Paragraph
                | Role::Heading { .. }
                | Role::List
                | Role::Table
                | Role::BlockQuote
                | Role::Landmark { .. }
        )
    {
        return Err(ErrorCode::Unsupported);
    }
    let mut builder = page_builder(&root);
    let Class::Container { start, end } = builder.classify(region, Some(&root)) else {
        return Err(ErrorCode::Unsupported);
    };
    if request.include_title {
        let title = root.name.as_deref().map(squash).unwrap_or_default();
        if !title.is_empty() {
            builder.emit_boundary(root.id, Role::Document, &title);
        }
    }
    builder.buffer.mark_readable(region.id);
    let open = (request.ordinal == 0).then(|| builder.emit_container_start(region, &start));
    let first_line = builder.buffer.lines.len();
    // Restrict children to true block/container boundaries under actual
    // root settings, not a role name that happens to look block-like.
    if !matches!(
        builder.classify(child, Some(region)),
        Class::Block | Class::Heading(_) | Class::List | Class::Table | Class::Container { .. }
    ) {
        return Err(ErrorCode::Unsupported);
    }
    builder.visit(child, Some(region));
    // No new flush may close an originally open run or paragraph.
    if builder.buffer.lines.len() == first_line
        || !builder.run.text.is_empty()
        || builder.absorb_punctuation_into.is_some()
        || !builder.pending_marks.is_empty()
        || builder.paragraph_ends.last() != Some(&true)
    {
        return Err(ErrorCode::Unsupported);
    }
    let close = (request.ordinal + 1 == request.children)
        .then(|| builder.emit_boundary(region.id, region.role.clone(), &end));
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
    Ok(RegionWindow {
        buffer,
        open,
        close,
        request,
    })
}

#[derive(Clone, Copy)]
pub struct RegionWindowProgress {
    id: usize,
    children: usize,
    next: usize,
    open: Option<u64>,
    position: ClosedBlockPosition,
}

impl RegionWindowProgress {
    pub fn new(id: usize, children: usize, position: ClosedBlockPosition) -> Self {
        Self {
            id,
            children,
            next: 0,
            open: None,
            position,
        }
    }
    pub fn request(&self, include_title: bool) -> Option<RegionWindowRequest> {
        (self.next < self.children).then_some(RegionWindowRequest {
            region_id: self.id,
            children: self.children,
            ordinal: self.next,
            include_title,
        })
    }
    pub fn installed(
        &mut self,
        request: RegionWindowRequest,
        window: &RegionWindow,
    ) -> Result<
        (
            ClosedBlockPosition,
            ClosedBlockPosition,
            Option<ClosedRegionExtent>,
        ),
        ErrorCode,
    > {
        if self.request(request.include_title) != Some(request)
            || window.request != request
            || window.open.is_some() != (self.next == 0)
            || window.close.is_some() != (self.next + 1 == self.children)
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
            Some(offset) => Some(ClosedRegionExtent {
                region_id: self.id,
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
        self.next += 1;
        Ok((start, position, closed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn large_regions_match_legacy_boundaries() -> Result<(), ErrorCode> {
        const N: usize = 2000;
        for role in [
            Role::BlockQuote,
            Role::Landmark {
                landmark_type: "main".into(),
            },
        ] {
            let child = |i| {
                AomNode::new(i + 2, Role::Paragraph).with_text(format!("Paragraph {i} e\u{301}😀"))
            };
            let root = |children| {
                AomNode::new(0, Role::Document)
                    .with_name("Fixture")
                    .with_children(vec![AomNode::new(1, role.clone()).with_children(children)])
            };
            let full = VirtualBuffer::from_aom_owned(root((0..N).map(child).collect()));
            let mut progress = RegionWindowProgress::new(1, N, ClosedBlockPosition::default());
            let mut text = String::new();
            let mut lines = Vec::new();
            let mut words = Vec::new();
            let mut paragraphs = Vec::new();
            let mut spans = Vec::new();
            let mut landmarks = Vec::new();
            let mut bounded = Vec::new();
            for i in 0..N {
                let request = progress.request(i == 0).ok_or(ErrorCode::Fault)?;
                let window = build_region_window(root(vec![child(i)]), request)?;
                let (base, _, closed) = progress.installed(request, &window)?;
                let off = base.utf8 as usize;
                let buffer = window.buffer;
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&buffer.text);
                for mut line in buffer.lines {
                    line.line_index += base.lines as usize;
                    line.start_offset += off;
                    line.end_offset += off;
                    lines.push(line);
                }
                for mut word in buffer.words {
                    word.word_index += base.words as usize;
                    word.start_offset += off;
                    word.end_offset += off;
                    words.push(word);
                }
                for mut p in buffer.paragraphs {
                    p.paragraph_index += base.paragraphs as usize;
                    p.start_offset += off;
                    p.end_offset += off;
                    paragraphs.push(p);
                }
                for mut span in buffer.spans {
                    span.start_offset += off;
                    span.end_offset += off;
                    spans.push(span);
                }
                landmarks.extend(buffer.landmarks.into_iter().map(|n| n + off));
                bounded.extend(buffer.bounded.into_iter().map(|(a, b)| (a + off, b + off)));
                if let Some(c) = closed {
                    bounded.push((c.start as usize, c.end_line as usize));
                    spans.push(BufferSpan {
                        node_id: c.region_id,
                        role: role.clone(),
                        start_offset: c.start as usize,
                        end_offset: c.end as usize,
                    });
                }
            }
            assert_eq!(text, full.text);
            assert_eq!(lines, full.lines);
            assert_eq!(words, full.words);
            assert_eq!(paragraphs, full.paragraphs);
            assert_eq!(spans, full.spans);
            assert_eq!(landmarks, full.landmarks);
            assert_eq!(bounded, full.bounded);
            assert!(progress.request(false).is_none());
        }
        Ok(())
    }

    #[test]
    fn open_inline_or_empty_child_is_not_a_closed_region_window() {
        let request = RegionWindowRequest {
            region_id: 1,
            children: 2,
            ordinal: 0,
            include_title: true,
        };
        for child in [
            AomNode::new(2, Role::Text).with_text("inline"),
            AomNode::new(2, Role::Paragraph),
        ] {
            let root = AomNode::new(0, Role::Document).with_children(vec![AomNode::new(
                1,
                Role::BlockQuote,
            )
            .with_children(vec![child])]);
            assert!(matches!(
                build_region_window(root, request),
                Err(ErrorCode::Unsupported)
            ));
        }
    }
}
