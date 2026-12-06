use super::*;
use okur_core::buffer::{BufferLine, BufferParagraph, BufferSpan, BufferWord, TableGrid};
use okur_core::linearize::ClosedBlockPosition;
use std::collections::VecDeque;

fn node(id: &mut usize, role: Role) -> AomNode {
    let node = AomNode::new(*id, role);
    *id += 1;
    node
}

fn attribute(mut node: AomNode, name: &str, value: &str) -> AomNode {
    node.attributes.insert(name.to_owned(), value.to_owned());
    node
}

fn block(id: &mut usize, ordinal: u64) -> AomNode {
    if ordinal.is_multiple_of(2) {
        let mut landmark = node(
            id,
            Role::Landmark {
                landmark_type: "region".into(),
            },
        )
        .with_name("Section");
        let heading = node(id, Role::Heading { level: 2 }).with_text(format!("Heading {ordinal}"));
        let mut paragraph = node(id, Role::Paragraph);
        paragraph.children = vec![
            node(id, Role::Text).with_text("Read e\u{301}😀 "),
            node(
                id,
                Role::Link {
                    href: Some("#target".into()),
                },
            )
            .with_text("the link"),
            node(id, Role::Text).with_text(", then continue."),
        ];
        let mut list = node(id, Role::List);
        list.children = vec![
            node(id, Role::ListItem).with_text("First item"),
            node(id, Role::ListItem).with_text("Second item"),
        ];
        let mut quote = node(id, Role::BlockQuote);
        quote.children = vec![node(id, Role::Paragraph).with_text("Quoted text.")];
        landmark.children = vec![heading, paragraph, list, quote];
        landmark
    } else {
        let mut table = node(id, Role::Table).with_name(format!("Data {ordinal}"));
        for row in 0..3 {
            let mut row_node = node(id, Role::TableRow);
            for col in 0..3 {
                let mut cell = node(id, Role::TableCell).with_text(format!("R{row} C{col}"));
                if row == 0 {
                    cell = attribute(attribute(cell, "tag", "th"), "scope", "col");
                } else if col == 0 {
                    cell = attribute(attribute(cell, "tag", "th"), "scope", "row");
                }
                row_node.children.push(cell);
            }
            table.children.push(row_node);
        }
        table
    }
}

fn root_header() -> AomNode {
    attribute(
        AomNode::new(0, Role::Document).with_name("Fixture"),
        "url",
        "https://example.invalid/doc",
    )
}

fn fields(node: &AomNode, payload: &mut Vec<u8>) {
    for field in [&node.name, &node.text, &node.value].into_iter().flatten() {
        payload.extend_from_slice(field.as_bytes());
    }
}

fn payload_tree(node: &AomNode, payload: &mut Vec<u8>) {
    fields(node, payload);
    for child in &node.children {
        payload_tree(child, payload);
    }
}

fn declaration(field: &Option<String>) -> DocumentFieldPresence {
    if field.is_some() {
        DocumentFieldPresence::Present
    } else {
        DocumentFieldPresence::Absent
    }
}

struct FixtureProducer {
    root: ObjectRef,
    next_occurrence: u64,
    token: ObjectToken,
    byte_offset: usize,
}

impl FixtureProducer {
    fn enter(
        &mut self,
        page: &mut StructuredDocumentPage,
        mut node: AomNode,
        position: DocumentNodePosition,
        occurrence: u64,
        parent_occurrence: Option<u64>,
        known_children: u64,
    ) -> Result<Vec<AomNode>, ErrorCode> {
        page.push(DocumentPageRecord::Enter(DocumentNodeEnter {
            position,
            occurrence,
            parent_occurrence,
            known_children: Some(known_children),
            fields: DocumentFieldDeclarations {
                name: declaration(&node.name),
                text: declaration(&node.text),
                value: declaration(&node.value),
            },
        }))
        .map_err(|_| ErrorCode::Fault)?;
        let children = std::mem::take(&mut node.children);
        for (field, value) in [
            (DocumentTextField::Name, node.name.take()),
            (DocumentTextField::Text, node.text.take()),
            (DocumentTextField::Value, node.value.take()),
        ] {
            if let Some(value) = value {
                let page_start = self.byte_offset;
                self.byte_offset += value.len();
                page.push(DocumentPageRecord::Fragment {
                    object: position.object,
                    occurrence,
                    field,
                    utf8_start: 0,
                    coordinate: FragmentCoordinate::Numeric {
                        unit: OffsetUnit::Utf16,
                        start: 0,
                        end: document_fragment_units(&value, OffsetUnit::Utf16)?,
                    },
                    page_start,
                    page_end: self.byte_offset,
                    last: true,
                    native_continuity_attested: false,
                })
                .map_err(|_| ErrorCode::Fault)?;
            }
        }
        page.push_aom_header(DocumentAomHeader {
            occurrence,
            object: position.object,
            node,
        })
        .map_err(|_| ErrorCode::Fault)?;
        Ok(children)
    }

    fn subtree(
        &mut self,
        page: &mut StructuredDocumentPage,
        node: AomNode,
        parent: ObjectRef,
        parent_occurrence: u64,
        ordinal: u64,
    ) -> Result<(), ErrorCode> {
        // Fixture-only independent native token sequence, not a mapping of
        // a real replay id or native pointer to live authority.
        self.token = self.token.checked_next().ok_or(ErrorCode::Fault)?;
        let object = ObjectRef {
            token: self.token,
            ..self.root
        };
        let occurrence = self.next_occurrence;
        self.next_occurrence += 1;
        let child_count = node.children.len() as u64;
        let children = self.enter(
            page,
            node,
            DocumentNodePosition {
                object,
                parent: Some(parent),
                ordinal,
            },
            occurrence,
            Some(parent_occurrence),
            child_count,
        )?;
        for (ordinal, child) in children.into_iter().enumerate() {
            self.subtree(page, child, object, occurrence, ordinal as u64)?;
        }
        page.push(DocumentPageRecord::Leave { object, occurrence })
            .map_err(|_| ErrorCode::Fault)?;
        Ok(())
    }
}

#[derive(Default)]
struct Oracle {
    text: String,
    lines: Vec<BufferLine>,
    words: Vec<BufferWord>,
    paragraphs: Vec<BufferParagraph>,
    spans: Vec<BufferSpan>,
    headings: Vec<(usize, u32)>,
    links: Vec<usize>,
    lists: Vec<usize>,
    tables: Vec<TableGrid>,
    position: ClosedBlockPosition,
}
impl Oracle {
    fn push(&mut self, buffer: &VirtualBuffer, base: ClosedBlockPosition) -> Result<(), ErrorCode> {
        assert_eq!(self.position.append(buffer)?, base);
        let offset = usize::try_from(base.utf8).map_err(|_| ErrorCode::Fault)?;
        if !self.text.is_empty() && !buffer.text.is_empty() {
            self.text.push('\n');
        }
        self.text.push_str(&buffer.text);
        for mut line in buffer.lines.clone() {
            line.line_index += base.lines as usize;
            line.start_offset += offset;
            line.end_offset += offset;
            self.lines.push(line);
        }
        for mut word in buffer.words.clone() {
            word.word_index += base.words as usize;
            word.start_offset += offset;
            word.end_offset += offset;
            self.words.push(word);
        }
        for mut paragraph in buffer.paragraphs.clone() {
            paragraph.paragraph_index += base.paragraphs as usize;
            paragraph.start_offset += offset;
            paragraph.end_offset += offset;
            self.paragraphs.push(paragraph);
        }
        for mut span in buffer.spans.clone() {
            span.start_offset += offset;
            span.end_offset += offset;
            self.spans.push(span);
        }
        self.headings.extend(
            buffer
                .headings
                .iter()
                .map(|&(off, level)| (off + offset, level)),
        );
        self.links
            .extend(buffer.links.iter().map(|&off| off + offset));
        self.lists
            .extend(buffer.lists.iter().map(|&off| off + offset));
        for mut table in buffer.tables.clone() {
            table.start_offset += offset;
            table.end_offset += offset;
            table.end_line += offset;
            for cell in table.cells.iter_mut().flatten() {
                cell.offset += offset;
            }
            self.tables.push(table);
        }
        Ok(())
    }

    fn compare(&self, reference: &VirtualBuffer) {
        assert_eq!(self.text, reference.text);
        assert_eq!(self.lines, reference.lines);
        assert_eq!(self.words, reference.words);
        assert_eq!(self.paragraphs, reference.paragraphs);
        assert_eq!(self.spans, reference.spans);
        assert_eq!(self.headings, reference.headings);
        assert_eq!(self.links, reference.links);
        assert_eq!(self.lists, reference.lists);
        assert_eq!(self.tables, reference.tables);
    }
}

#[test]
fn admitted_rich_document_12001_nodes_exact_publication_and_eviction() -> Result<(), ErrorCode> {
    const BLOCKS: u64 = 1000;
    let started = std::time::Instant::now();
    let (sink, _rx, context, generation) = fixture()?;
    let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let mut directory = t.reserve_directory(2).map_err(|_| ErrorCode::Fault)?;
    let mut assembly = directory
        .reserve_closed_assembly(&t)
        .map_err(|_| ErrorCode::Fault)?;
    let mut storage = t
        .reserve_coverage_storage(16)
        .map_err(|_| ErrorCode::Fault)?;
    let mut consumer = storage.start_linked(&mut t).map_err(|_| ErrorCode::Fault)?;
    let root = key.root.object;
    let mut producer = FixtureProducer {
        root,
        next_occurrence: 1,
        token: root.token,
        byte_offset: 0,
    };
    let mut id = 1usize;
    let mut continuation = ContinuationId::FIRST;
    let mut oracle = Oracle::default();
    // Independent full-document oracle only in this test. The production
    // candidate never acquires or clones a full document before admission.
    let mut reference = root_header();
    let mut resident = VecDeque::new();
    let mut old_pin = None;
    let mut final_receipt = None;
    let mut max_retained = 0usize;
    for ordinal in 0..BLOCKS {
        assert_eq!(
            sink.publish_live_contexts(generation, &[context])?,
            generation
        );
        let first = ordinal == 0;
        let last = ordinal + 1 == BLOCKS;
        let start = if first { 0 } else { producer.next_occurrence };
        let credit = consumer
            .reserve_page(page_allowance()?, 256 * 1024)
            .map_err(|_| ErrorCode::Fault)?;
        let request = credit.request();
        let block = block(&mut id, ordinal);
        reference.children.push(block.clone());
        let mut payload = Vec::new();
        if first {
            fields(&root_header(), &mut payload);
        }
        payload_tree(&block, &mut payload);
        let mut acquired = credit
            .allocate_bytes(payload.len())
            .map_err(|_| ErrorCode::Fault)?;
        acquired.bytes_mut().copy_from_slice(&payload);
        let mut page = acquired
            .allocate_records(96)
            .map_err(|_| ErrorCode::Fault)?;
        page.reserve_aom_headers(32).map_err(|_| ErrorCode::Fault)?;
        producer.byte_offset = 0;
        if first {
            let children = producer.enter(
                &mut page,
                root_header(),
                DocumentNodePosition {
                    object: root,
                    parent: None,
                    ordinal: 0,
                },
                0,
                None,
                BLOCKS,
            )?;
            assert!(children.is_empty());
        }
        producer.subtree(&mut page, block, root, 0, ordinal)?;
        assert_eq!(producer.byte_offset, payload.len());
        if last {
            page.push(DocumentPageRecord::Leave {
                object: root,
                occurrence: 0,
            })
            .map_err(|_| ErrorCode::Fault)?;
        }
        let header = DocumentPageHeader {
            key,
            sequence: request.sequence,
            requested: request.continuation,
            next: (!last).then_some(DocumentContinuation {
                key,
                id: continuation,
                native_range: None,
            }),
        };
        assert!(matches!(
            consumer.stage(header, page),
            StructuredStage::Ready
        ));
        let page = match consumer.accept_pending() {
            StructuredAdmission::Accepted(page) => page,
            _ => return Err(ErrorCode::Fault),
        };
        assembly
            .prepare(consumer.transaction(), &mut directory, &page)
            .map_err(|_| ErrorCode::Fault)?;
        if last {
            let receipt = consumer.accepted_coverage().map_err(|_| ErrorCode::Fault)?;
            assert!(assembly.coverage(consumer.transaction(), receipt).is_err());
            final_receipt = Some(receipt);
        }
        drop(page);
        let installation = assembly.install(consumer.transaction(), &mut directory);
        match installation {
            ClosedBlockInstallation::Installed { retired } => drop(retired),
            ClosedBlockInstallation::Retry => {
                let old = resident.pop_front().ok_or(ErrorCode::Fault)?;
                drop(directory.evict(old));
                assert!(directory.forget(old));
                match assembly.install(consumer.transaction(), &mut directory) {
                    ClosedBlockInstallation::Installed { retired } => drop(retired),
                    _ => return Err(ErrorCode::Fault),
                }
            }
            ClosedBlockInstallation::Rejected(_) => return Err(ErrorCode::Fault),
        }
        let pin = match directory
            .lookup(consumer.transaction(), start)
            .map_err(|_| ErrorCode::Fault)?
        {
            DocumentWindowLookup::Resident(pin) => pin,
            _ => return Err(ErrorCode::Fault),
        };
        assert_eq!(pin.range().logical_start, start);
        assert_eq!(pin.range().logical_end, producer.next_occurrence);
        assert_eq!(pin.closed_sequence(), Some(header.sequence));
        max_retained = max_retained.max(pin.retained_estimate());
        oracle.push(pin.buffer(), pin.closed_position().ok_or(ErrorCode::Fault)?)?;
        resident.push_back(pin.range());
        if first {
            old_pin = Some(pin);
        }
        continuation = continuation.checked_next().ok_or(ErrorCode::Fault)?;
    }
    let structural = final_receipt.ok_or(ErrorCode::Fault)?;
    let receipt = assembly
        .coverage(consumer.transaction(), structural)
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(receipt.nodes(), 12_001);
    assert_eq!(receipt.nodes(), producer.next_occurrence);
    assert_eq!(receipt.position(), oracle.position);
    assert_eq!(receipt.final_sequence(), structural.final_sequence());
    let full = VirtualBuffer::from_aom_owned(reference);
    oracle.compare(&full);
    assert!(matches!(
        directory.lookup(consumer.transaction(), 0),
        Ok(DocumentWindowLookup::Unknown)
    ));
    let (_, high) = sink.document_cache_usage().ok_or(ErrorCode::Fault)?;
    assert!(high <= DOCUMENT_CACHE_BYTES);
    drop(consumer);
    assert!(!t.terminate(DocumentTerminal::Complete));
    assert!(t.cancellation().cancel());
    drop(directory);
    drop(assembly);
    drop(storage);
    drop(t);
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        okur_core::linearize::CLOSED_BLOCK_RETAINED_RESERVATION
    );
    drop(old_pin);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    eprintln!("rich closed units: {} nodes, {} pages, {} source bytes, {} normalized bytes, {} cache high-water, {} max retained estimate, {:?} elapsed including oracle",
        receipt.nodes(), BLOCKS, receipt.source_utf8_bytes(), receipt.position().utf8, high, max_retained, started.elapsed());
    Ok(())
}
