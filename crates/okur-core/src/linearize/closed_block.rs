//! Closed rich units of the existing document linearizer. The provider must
//! supply a complete, independently attested top-level block with the original
//! root settings. This narrow fixture path cannot linearize an arbitrary
//! transport page, an open container, or a cross-window flow relation.
//!
//! Strict shape limits bound the input and algorithmic work before invoking
//! the existing Builder. The provisional build reservation is deliberately
//! conservative; allocator/Fluent high-water qualification is still needed
//! before treating it as a production allocation guarantee.
use super::*;
use crate::semantic_contract::ErrorCode;

pub const CLOSED_BLOCK_MAX_NODES: usize = 32;
const MAX_DEPTH: usize = 8;
pub const CLOSED_BLOCK_MAX_FIELD: usize = 1024;
pub const CLOSED_BLOCK_MAX_STRINGS: usize = 4096;
const MAX_ATTRIBUTES: usize = 16;

pub const CLOSED_BLOCK_RETAINED_RESERVATION: usize = 4 * 1024 * 1024;
pub const CLOSED_BLOCK_SCRATCH_RESERVATION: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClosedBlockShape {
    pub nodes: usize,
    pub string_capacity: usize,
}

fn count_string(total: &mut usize, value: &String) -> Result<(), ErrorCode> {
    if value.capacity() > CLOSED_BLOCK_MAX_FIELD {
        return Err(ErrorCode::InvalidBudget);
    }
    *total = total
        .checked_add(value.capacity())
        .ok_or(ErrorCode::InvalidBudget)?;
    if *total > CLOSED_BLOCK_MAX_STRINGS {
        return Err(ErrorCode::InvalidBudget);
    }
    Ok(())
}

fn allowed_attribute(root: bool, name: &str) -> bool {
    if root {
        matches!(
            name,
            "url"
                | PLAIN_SAME_PAGE_LINKS
                | NO_GRAPHICS
                | HEADING_INDICATION
                | WEB_VERBOSITY
                | NO_TITLE_ATTRIBUTES
        )
    } else {
        // This is a reviewed subset, not silent omission of other attributes.
        matches!(
            name,
            "id" | crate::aom::UNIQUE_ID_ATTR
                | "tag"
                | "scope"
                | "visited"
                | "labelled"
                | "description"
                | "keyshortcuts"
                | "named_outside"
                | "clickable"
                | "click_ancestor"
                | "aria_role"
                | "aria_current"
        )
    }
}

pub(super) fn ordinary_control(role: &Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::CheckBox
            | Role::RadioButton
            | Role::Edit
            | Role::ComboBox
            | Role::Slider
    )
}

fn allowed_child(parent: &Role, child: &Role) -> bool {
    match parent {
        Role::Document => matches!(
            child,
            Role::Paragraph
                | Role::Heading { .. }
                | Role::List
                | Role::Table
                | Role::BlockQuote
                | Role::Landmark { .. }
                | Role::Group
        ),
        Role::List => *child == Role::ListItem,
        Role::Table => *child == Role::TableRow,
        Role::TableRow => *child == Role::TableCell,
        Role::Heading { .. } | Role::Link { .. } => matches!(child, Role::Text | Role::Generic),
        Role::Paragraph if ordinary_control(child) => true,
        Role::BlockQuote
        | Role::Landmark { .. }
        | Role::ListItem
        | Role::TableCell
        | Role::Group
            if ordinary_control(child) || *child == Role::Group =>
        {
            true
        }

        Role::Paragraph | Role::Text | Role::Generic => {
            matches!(child, Role::Text | Role::Generic | Role::Link { .. })
        }
        Role::BlockQuote | Role::Landmark { .. } if *child == Role::Table => true,
        Role::ListItem
        | Role::TableCell
        | Role::BlockQuote
        | Role::Landmark { .. }
        | Role::Group => matches!(
            child,
            Role::Paragraph
                | Role::Heading { .. }
                | Role::Text
                | Role::Generic
                | Role::Link { .. }
                | Role::List
                | Role::BlockQuote
                | Role::Landmark { .. }
        ),
        _ => false,
    }
}

/// Bound a single native AOM metadata header before retaining or copying it.
/// Name/text/value and children belong to the separate admitted records.
pub fn inspect_closed_node_header(node: &AomNode, root: bool) -> Result<usize, ErrorCode> {
    if !node.children.is_empty()
        || node.children.capacity() != 0
        || node.name.is_some()
        || node.text.is_some()
        || node.value.is_some()
        || node.formatting.is_some()
        || node.attributes.capacity() > MAX_ATTRIBUTES
        || root != (node.role == Role::Document)
    {
        return Err(ErrorCode::Unsupported);
    }
    let mut strings = 0;
    match &node.role {
        Role::Link { href: Some(href) } => count_string(&mut strings, href)?,
        Role::Landmark { landmark_type } => count_string(&mut strings, landmark_type)?,
        _ => {}
    }
    for (name, value) in &node.attributes {
        if !allowed_attribute(root, name) {
            return Err(ErrorCode::Unsupported);
        }
        count_string(&mut strings, name)?;
        count_string(&mut strings, value)?;
    }
    Ok(strings)
}

/// Allocation-free preflight. The caller must already own input credit;
/// it is not permission to acquire an unbounded native tree first.
pub fn inspect_closed_document_block(root: &AomNode) -> Result<ClosedBlockShape, ErrorCode> {
    if root.role != Role::Document || root.children.len() > 1 {
        return Err(ErrorCode::Unsupported);
    }
    let mut stack: [Option<(&AomNode, usize)>; CLOSED_BLOCK_MAX_NODES] =
        [None; CLOSED_BLOCK_MAX_NODES];
    stack
        .first_mut()
        .ok_or(ErrorCode::Fault)?
        .replace((root, 1));
    let mut used = 1usize;
    let mut nodes = 0usize;
    let mut strings = 0usize;
    while used != 0 {
        used -= 1;
        let (node, depth) = stack
            .get_mut(used)
            .and_then(Option::take)
            .ok_or(ErrorCode::Fault)?;
        nodes = nodes.checked_add(1).ok_or(ErrorCode::InvalidBudget)?;
        if nodes > CLOSED_BLOCK_MAX_NODES
            || depth > MAX_DEPTH
            || node.children.capacity() > CLOSED_BLOCK_MAX_NODES
            || node.attributes.capacity() > MAX_ATTRIBUTES
        {
            return Err(ErrorCode::InvalidBudget);
        }
        if node.formatting.is_some() {
            return Err(ErrorCode::Unsupported);
        }
        for value in [&node.name, &node.text, &node.value].into_iter().flatten() {
            count_string(&mut strings, value)?;
            if value.chars().any(super::is_flow_mark) {
                return Err(ErrorCode::Unsupported);
            }
        }
        match &node.role {
            Role::Link { href: Some(href) } => count_string(&mut strings, href)?,
            Role::Landmark { landmark_type } => count_string(&mut strings, landmark_type)?,
            _ => {}
        }
        for (name, value) in &node.attributes {
            if !allowed_attribute(depth == 1, name) {
                return Err(ErrorCode::Unsupported);
            }
            if name == "aria_role"
                && !matches!(
                    value.as_str(),
                    "grid" | "table" | "list" | "listitem" | "link" | "group"
                )
            {
                return Err(ErrorCode::Unsupported);
            }
            count_string(&mut strings, name)?;
            count_string(&mut strings, value)?;
        }
        if nodes
            .checked_add(used)
            .and_then(|n| n.checked_add(node.children.len()))
            .is_none_or(|n| n > CLOSED_BLOCK_MAX_NODES)
        {
            return Err(ErrorCode::InvalidBudget);
        }
        for child in node.children.iter().rev() {
            if !allowed_child(&node.role, &child.role) {
                return Err(ErrorCode::Unsupported);
            }
            stack
                .get_mut(used)
                .ok_or(ErrorCode::InvalidBudget)?
                .replace((child, depth + 1));
            used += 1;
        }
    }
    Ok(ClosedBlockShape {
        nodes,
        string_capacity: strings,
    })
}

/// Build a bounded closed window with the same Builder, title policy,
/// formatting, role speech, tables, list nesting and indexes as legacy.
/// Root is the real document header plus at most one complete child.
/// Its partial nature must be carried by the caller's directory.
pub fn build_closed_document_block(
    root: AomNode,
    include_title: bool,
) -> Result<VirtualBuffer, ErrorCode> {
    inspect_closed_document_block(&root)?;
    if root.children.is_empty() && !include_title {
        return Err(ErrorCode::Unsupported);
    }
    let buffer = super::build_owned_with_title(root, include_title);
    // A leading empty logical line can depend on the previous window's
    // flat-text separator state. Do not publish a falsely shifted window.
    if buffer
        .lines
        .first()
        .is_some_and(|line| line.text.is_empty())
    {
        return Err(ErrorCode::Unsupported);
    }
    // A leading control can depend on the preceding window's last
    // text label. Only accept controls after an actual local boundary
    // or local preceding label. Do not silently omit contextual speech.
    if !include_title
        && buffer
            .lines
            .first()
            .is_some_and(|line| ordinary_control(&line.role))
    {
        return Err(ErrorCode::Unsupported);
    }
    buffer.prepare_segment_indices();
    Ok(buffer)
}

/// Constant-space placement of complete closed units in document order.
/// Local BufferLine/BufferWord/BufferParagraph offsets stay unchanged;
/// the existing consumer uses these bases, not invented native offsets.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ClosedBlockPosition {
    pub utf8: u64,
    pub lines: u64,
    pub words: u64,
    pub paragraphs: u64,
    pub sentences: u64,
}
impl ClosedBlockPosition {
    pub fn append(&mut self, buffer: &VirtualBuffer) -> Result<Self, ErrorCode> {
        if buffer
            .lines
            .first()
            .is_some_and(|line| line.text.is_empty())
        {
            return Err(ErrorCode::Unsupported);
        }
        let mut start = *self;
        if self.utf8 != 0 && !buffer.text.is_empty() {
            start.utf8 = start
                .utf8
                .checked_add(1)
                .ok_or(ErrorCode::InvalidBoundary)?;
        }
        *self = Self {
            utf8: start
                .utf8
                .checked_add(buffer.text.len() as u64)
                .ok_or(ErrorCode::InvalidBoundary)?,
            lines: start
                .lines
                .checked_add(buffer.lines.len() as u64)
                .ok_or(ErrorCode::InvalidBoundary)?,
            words: start
                .words
                .checked_add(buffer.words.len() as u64)
                .ok_or(ErrorCode::InvalidBoundary)?,
            paragraphs: start
                .paragraphs
                .checked_add(buffer.paragraphs.len() as u64)
                .ok_or(ErrorCode::InvalidBoundary)?,
            sentences: start
                .sentences
                .checked_add(buffer.sentence_count() as u64)
                .ok_or(ErrorCode::InvalidBoundary)?,
        };
        Ok(start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    trait FixtureAttribute {
        fn with_attribute(self, key: &str, value: &str) -> Self;
    }
    impl FixtureAttribute for AomNode {
        fn with_attribute(mut self, key: &str, value: &str) -> Self {
            self.attributes.insert(key.to_owned(), value.to_owned());
            self
        }
    }

    fn document() -> AomNode {
        AomNode::new(0, Role::Document)
            .with_name("Fixture")
            .with_attribute("url", "https://example.invalid/doc")
    }

    #[test]
    fn closed_rich_units_match_existing_full_document() -> Result<(), ErrorCode> {
        let blocks = vec![
            AomNode::new(1, Role::Heading { level: 2 }).with_text("Section"),
            AomNode::new(2, Role::Paragraph).with_children(vec![
                AomNode::new(3, Role::Text).with_text("Read "),
                AomNode::new(
                    4,
                    Role::Link {
                        href: Some("#target".into()),
                    },
                )
                .with_text("the link"),
                AomNode::new(5, Role::Text).with_text(", then continue."),
            ]),
            AomNode::new(6, Role::List).with_children(vec![
                AomNode::new(7, Role::ListItem).with_children(vec![
                    AomNode::new(8, Role::Text).with_text("First"),
                    AomNode::new(9, Role::List).with_children(vec![AomNode::new(
                        10,
                        Role::ListItem,
                    )
                    .with_text("Nested")]),
                ]),
                AomNode::new(11, Role::ListItem).with_text("Second"),
            ]),
            AomNode::new(12, Role::Table)
                .with_name("Data")
                .with_children(vec![
                    AomNode::new(13, Role::TableRow).with_children(vec![
                        AomNode::new(14, Role::TableCell)
                            .with_text("Name")
                            .with_attribute("scope", "col")
                            .with_attribute("tag", "th"),
                        AomNode::new(15, Role::TableCell)
                            .with_text("Value")
                            .with_attribute("scope", "col")
                            .with_attribute("tag", "th"),
                    ]),
                    AomNode::new(16, Role::TableRow).with_children(vec![
                        AomNode::new(17, Role::TableCell)
                            .with_text("A")
                            .with_attribute("scope", "row")
                            .with_attribute("tag", "th"),
                        AomNode::new(18, Role::TableCell).with_text("123"),
                    ]),
                ]),
            AomNode::new(
                19,
                Role::Landmark {
                    landmark_type: "main".into(),
                },
            )
            .with_children(vec![AomNode::new(20, Role::BlockQuote).with_children(
                vec![AomNode::new(21, Role::Paragraph).with_text("Quoted text.")],
            )]),
        ];
        let reference = VirtualBuffer::from_aom_owned(document().with_children(blocks.clone()));
        let mut position = ClosedBlockPosition::default();
        let mut lines = Vec::new();
        let mut words = Vec::new();
        let mut paragraphs = Vec::new();
        let mut spans = Vec::new();
        let mut headings = Vec::new();
        let mut links = Vec::new();
        let mut lists = Vec::new();
        let mut tables = Vec::new();
        let mut text = String::new();
        for (ordinal, block) in blocks.into_iter().enumerate() {
            let buffer =
                build_closed_document_block(document().with_children(vec![block]), ordinal == 0)?;
            let base = position.append(&buffer)?;
            let offset = usize::try_from(base.utf8).map_err(|_| ErrorCode::Fault)?;
            if !text.is_empty() && !buffer.text.is_empty() {
                text.push('\n');
            }
            text.push_str(&buffer.text);
            for mut line in buffer.lines.clone() {
                line.line_index += base.lines as usize;
                line.start_offset += offset;
                line.end_offset += offset;
                lines.push(line);
            }
            for mut word in buffer.words.clone() {
                word.word_index += base.words as usize;
                word.start_offset += offset;
                word.end_offset += offset;
                words.push(word);
            }
            for mut paragraph in buffer.paragraphs.clone() {
                paragraph.paragraph_index += base.paragraphs as usize;
                paragraph.start_offset += offset;
                paragraph.end_offset += offset;
                paragraphs.push(paragraph);
            }
            for mut span in buffer.spans.clone() {
                span.start_offset += offset;
                span.end_offset += offset;
                spans.push(span);
            }
            headings.extend(
                buffer
                    .headings
                    .iter()
                    .map(|&(off, level)| (off + offset, level)),
            );
            links.extend(buffer.links.iter().map(|&off| off + offset));
            lists.extend(buffer.lists.iter().map(|&off| off + offset));
            for mut table in buffer.tables.clone() {
                table.start_offset += offset;
                table.end_offset += offset;
                table.end_line += offset;
                for cell in table.cells.iter_mut().flatten() {
                    cell.offset += offset;
                }
                tables.push(table);
            }
        }
        assert_eq!(text, reference.text);
        assert_eq!(lines, reference.lines);
        assert_eq!(words, reference.words);
        assert_eq!(paragraphs, reference.paragraphs);
        assert_eq!(spans, reference.spans);
        assert_eq!(headings, reference.headings);
        assert_eq!(links, reference.links);
        assert_eq!(lists, reference.lists);
        assert_eq!(tables, reference.tables);
        Ok(())
    }

    #[test]
    fn closed_block_preflight_rejects_open_or_oversized_shapes() {
        let wide = document().with_children(vec![AomNode::new(1, Role::List).with_children(
            (2..1002)
                .map(|id| AomNode::new(id, Role::ListItem).with_text("item"))
                .collect(),
        )]);
        assert_eq!(
            inspect_closed_document_block(&wide),
            Err(ErrorCode::InvalidBudget)
        );
        let huge = document().with_children(vec![
            AomNode::new(1, Role::Paragraph).with_text("x".repeat(1_000_001))
        ]);
        assert_eq!(
            inspect_closed_document_block(&huge),
            Err(ErrorCode::InvalidBudget)
        );
        let inline = document().with_children(vec![
            AomNode::new(1, Role::Text).with_text("not a closed block")
        ]);
        assert_eq!(
            inspect_closed_document_block(&inline),
            Err(ErrorCode::Unsupported)
        );
        let flow = document().with_children(vec![
            AomNode::new(1, Role::Paragraph).with_attribute("flows-to", "other")
        ]);
        assert_eq!(
            inspect_closed_document_block(&flow),
            Err(ErrorCode::Unsupported)
        );
    }
}
