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

/// Maximum enclosing announced region frames inside the existing
/// eight-level closed-block limit (document + frames + actual leaf).
pub const REGION_PATH_MAX: usize = 6;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RegionPathStep {
    pub region_id: usize,
    pub open: bool,
    pub close: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RegionPathRequest {
    pub steps: [Option<RegionPathStep>; REGION_PATH_MAX],
    pub include_title: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RegionLocalBoundary {
    pub open: Option<usize>,
    /// Original closing line start and end, before any enclosing close.
    pub close: Option<(usize, usize)>,
}

pub struct RegionPathWindow {
    pub buffer: VirtualBuffer,
    pub boundaries: [RegionLocalBoundary; REGION_PATH_MAX],
}

/// One original leaf block and its actual enclosing path. Only explicit
/// original Enter/Leave boundaries request announcements. No intermediate
/// region is synthesized and no inline run is closed at a page edge.
pub fn build_region_path_window(
    root: AomNode,
    request: RegionPathRequest,
) -> Result<RegionPathWindow, ErrorCode> {
    inspect_closed_document_block(&root)?;
    let mut nodes = [None; REGION_PATH_MAX];
    let mut parent = &root;
    let mut depth = 0;
    let mut gap = false;
    for (slot, step) in nodes.iter_mut().zip(request.steps.iter()) {
        let Some(step) = step else {
            gap = true;
            continue;
        };
        if gap || parent.children.len() != 1 {
            return Err(ErrorCode::InvalidBoundary);
        }
        let node = parent.children.first().ok_or(ErrorCode::InvalidBoundary)?;
        if node.id != step.region_id
            || !matches!(node.role, Role::Landmark { .. } | Role::BlockQuote)
            || is_hidden(node)
            || node.states.focusable == Some(true)
            || node
                .attributes
                .keys()
                .any(|key| key != crate::aom::UNIQUE_ID_ATTR)
        {
            return Err(ErrorCode::Unsupported);
        }
        *slot = Some(node);
        depth += 1;
        parent = node;
    }
    if depth == 0 || parent.children.len() != 1 {
        return Err(ErrorCode::InvalidBoundary);
    }
    // Opening an ancestor implies all deeper path nodes open in this
    // window. Closing an ancestor implies every deeper node also closes.
    let mut opening = false;
    let mut closing = false;
    for step in request.steps.iter().flatten() {
        if (opening && !step.open) || (closing && !step.close) {
            return Err(ErrorCode::InvalidBoundary);
        }
        opening |= step.open;
        closing |= step.close;
    }
    let child = parent.children.first().ok_or(ErrorCode::InvalidBoundary)?;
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
    if request.include_title {
        if !request
            .steps
            .first()
            .and_then(|s| *s)
            .is_some_and(|step| step.open)
        {
            return Err(ErrorCode::InvalidBoundary);
        }
        let title = root.name.as_deref().map(squash).unwrap_or_default();
        if !title.is_empty() {
            builder.emit_boundary(root.id, Role::Document, &title);
        }
    }
    let mut boundaries = [RegionLocalBoundary::default(); REGION_PATH_MAX];
    let mut ends: [Option<String>; REGION_PATH_MAX] = std::array::from_fn(|_| None);
    let mut parent = &root;
    for (((node, step), boundary), end_slot) in nodes
        .iter()
        .zip(request.steps.iter())
        .zip(boundaries.iter_mut())
        .zip(ends.iter_mut())
    {
        let (Some(node), Some(step)) = (node, step) else {
            break;
        };
        let Class::Container { start, end } = builder.classify(node, Some(parent)) else {
            return Err(ErrorCode::Unsupported);
        };
        builder.buffer.mark_readable(node.id);
        if step.open {
            boundary.open = Some(builder.emit_container_start(node, &start));
        }
        *end_slot = Some(end);
        parent = node;
    }
    let first_line = builder.buffer.lines.len();
    if !matches!(
        builder.classify(child, Some(parent)),
        Class::Block | Class::Heading(_) | Class::List | Class::Table | Class::Container { .. }
    ) {
        return Err(ErrorCode::Unsupported);
    }
    builder.visit(child, Some(parent));
    if builder.buffer.lines.len() == first_line
        || !builder.run.text.is_empty()
        || builder.absorb_punctuation_into.is_some()
        || !builder.pending_marks.is_empty()
        || builder.paragraph_ends.last() != Some(&true)
    {
        return Err(ErrorCode::Unsupported);
    }
    for (((node, step), boundary), end) in nodes
        .iter()
        .zip(request.steps.iter())
        .zip(boundaries.iter_mut())
        .zip(ends.iter())
        .rev()
    {
        let (Some(node), Some(step), Some(end)) = (node, step, end) else {
            continue;
        };
        if step.close {
            let line = builder.emit_boundary(node.id, node.role.clone(), end);
            boundary.close = Some((line, builder.offset()));
        }
    }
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
    Ok(RegionPathWindow { buffer, boundaries })
}

pub fn build_region_window(
    root: AomNode,
    request: RegionWindowRequest,
) -> Result<RegionWindow, ErrorCode> {
    if request.children == 0
        || request.ordinal >= request.children
        || (request.include_title && request.ordinal != 0)
    {
        return Err(ErrorCode::InvalidBoundary);
    }
    let mut steps = [None; REGION_PATH_MAX];
    *steps.first_mut().ok_or(ErrorCode::Fault)? = Some(RegionPathStep {
        region_id: request.region_id,
        open: request.ordinal == 0,
        close: request.ordinal + 1 == request.children,
    });
    let result = build_region_path_window(
        root,
        RegionPathRequest {
            steps,
            include_title: request.include_title,
        },
    )?;
    let boundary = result.boundaries.first().ok_or(ErrorCode::Fault)?;
    Ok(RegionWindow {
        buffer: result.buffer,
        open: boundary.open,
        close: boundary.close.map(|(line, _)| line),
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
