use super::*;
use okur_core::buffer::{BufferLine, BufferParagraph, BufferSpan, BufferWord, TableGrid};
use okur_core::linearize::ClosedBlockPosition;
use std::collections::VecDeque;

mod practical_navigation;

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
    sentences: Vec<(usize, String)>,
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
        okur_core::cursor::visit_sentence_units(buffer, 0..buffer.lines.len(), |unit| {
            self.sentences.push((offset + unit.offset, unit.speech()))
        });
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
        let mut sentences = Vec::new();
        okur_core::cursor::visit_sentence_units(reference, 0..reference.lines.len(), |unit| {
            sentences.push((unit.offset, unit.speech()))
        });
        assert_eq!(self.sentences, sentences);
        assert_eq!(self.position.sentences, sentences.len() as u64);
        assert_eq!(self.spans, reference.spans);
        assert_eq!(self.headings, reference.headings);
        assert_eq!(self.links, reference.links);
        assert_eq!(self.lists, reference.lists);
        assert_eq!(self.tables, reference.tables);
    }
}

#[test]
fn admitted_rich_document_12001_nodes_exact_publication_and_eviction() -> Result<(), ErrorCode> {
    qualify_rich_document(1000)
}

#[test]
fn admitted_rich_document_25009_nodes_exact_publication_and_eviction() -> Result<(), ErrorCode> {
    qualify_rich_document(2084)
}

#[test]
fn admitted_rich_document_100009_nodes_exact_publication_and_eviction() -> Result<(), ErrorCode> {
    qualify_rich_document(8334)
}

fn qualify_rich_document(blocks: u64) -> Result<(), ErrorCode> {
    let started = std::time::Instant::now();
    let (sink, _rx, context, generation) = fixture()?;
    let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let mut directory = t.reserve_directory(128).map_err(|_| ErrorCode::Fault)?;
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
    let mut max_charge = 0usize;
    let mut max_resident = 0usize;
    for ordinal in 0..blocks {
        assert_eq!(
            sink.publish_live_contexts(generation, &[context])?,
            generation
        );
        let first = ordinal == 0;
        let last = ordinal + 1 == blocks;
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
                blocks,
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
        max_charge = max_charge.max(pin.charged_bytes());
        assert!(pin.charged_bytes() >= pin.retained_estimate());
        oracle.push(pin.buffer(), pin.closed_position().ok_or(ErrorCode::Fault)?)?;
        resident.push_back(pin.range());
        max_resident = max_resident.max(resident.len());
        if first {
            old_pin = Some(pin);
        }
        continuation = continuation.checked_next().ok_or(ErrorCode::Fault)?;
    }
    let structural = final_receipt.ok_or(ErrorCode::Fault)?;
    let receipt = assembly
        .coverage(consumer.transaction(), structural)
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(receipt.nodes(), 12 * blocks + 1);
    assert_eq!(receipt.nodes(), producer.next_occurrence);
    assert_eq!(receipt.position(), oracle.position);
    assert_eq!(receipt.final_sequence(), structural.final_sequence());
    assert!(matches!(
        directory.lookup(consumer.transaction(), 0),
        Ok(DocumentWindowLookup::Unknown)
    ));
    let (_, high) = sink.document_cache_usage().ok_or(ErrorCode::Fault)?;
    assert!(high <= DOCUMENT_CACHE_BYTES);
    assert_eq!(max_resident, 128);
    assert!(max_charge <= 128 * 1024);
    eprintln!("sealed reservation: {max_resident} resident windows, max charge {max_charge} B, peak {high} B");
    drop(consumer);
    assert!(!t.terminate(DocumentTerminal::Complete));
    assert!(t.cancellation().cancel());
    drop(directory);
    drop(assembly);
    drop(storage);
    drop(t);
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        old_pin.as_ref().ok_or(ErrorCode::Fault)?.charged_bytes()
    );
    drop(old_pin);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    // Offline reference construction is intentionally after all original
    // live authority checks and lease drain. It cannot extend the provider's
    // 250 ms health lease merely because the test oracle is expensive.
    let full = VirtualBuffer::from_aom_owned(reference);
    oracle.compare(&full);
    eprintln!("rich closed units: {} nodes, {} pages, {} source bytes, {} normalized bytes, {} cache high-water, {} max retained estimate, {:?} elapsed including oracle",
        receipt.nodes(), blocks, receipt.source_utf8_bytes(), receipt.position().utf8, high, max_retained, started.elapsed());
    Ok(())
}

// This fixture deliberately cuts between every structure event and within
// every nonempty text field. The full oracle is built independently.
enum SourcePiece {
    Enter(DocumentNodeEnter, Box<AomNode>),
    Fragment(DocumentPageRecord, String),
    Leave { object: ObjectRef, occurrence: u64 },
}

// Test-only source oracle with explicit native identity arguments.
#[allow(clippy::too_many_arguments)]
fn split_node(
    pieces: &mut Vec<SourcePiece>,
    node: AomNode,
    position: DocumentNodePosition,
    occurrence: u64,
    parent_occurrence: Option<u64>,
    child_count: u64,
    next: &mut u64,
    token: &mut ObjectToken,
) -> Result<(), ErrorCode> {
    let mut header = node;
    let children = std::mem::take(&mut header.children);
    let fields = DocumentFieldDeclarations {
        name: declaration(&header.name),
        text: declaration(&header.text),
        value: declaration(&header.value),
    };
    let values = [
        (DocumentTextField::Name, header.name.take()),
        (DocumentTextField::Text, header.text.take()),
        (DocumentTextField::Value, header.value.take()),
    ];
    pieces.push(SourcePiece::Enter(
        DocumentNodeEnter {
            position,
            occurrence,
            parent_occurrence,
            known_children: Some(child_count),
            fields,
        },
        Box::new(header),
    ));
    for (field, value) in values {
        if let Some(value) = value {
            let mut rest = value.as_str();
            let mut offset = 0u64;
            let mut native = 0u64;
            loop {
                let piece = document_fragment_prefix(rest, 4)?;
                let end = native + document_fragment_units(piece, OffsetUnit::Utf16)?;
                let last = piece.len() == rest.len();
                pieces.push(SourcePiece::Fragment(
                    DocumentPageRecord::Fragment {
                        object: position.object,
                        occurrence,
                        field,
                        utf8_start: offset,
                        coordinate: FragmentCoordinate::Numeric {
                            unit: OffsetUnit::Utf16,
                            start: native,
                            end,
                        },
                        page_start: 0,
                        page_end: piece.len(),
                        last,
                        native_continuity_attested: false,
                    },
                    piece.to_owned(),
                ));
                offset += piece.len() as u64;
                native = end;
                if last {
                    break;
                }
                rest = rest.get(piece.len()..).ok_or(ErrorCode::Fault)?;
            }
        }
    }
    for (ordinal, child) in children.into_iter().enumerate() {
        *token = token.checked_next().ok_or(ErrorCode::Fault)?;
        let child_occurrence = *next;
        *next += 1;
        let object = ObjectRef {
            token: *token,
            ..position.object
        };
        let count = child.children.len() as u64;
        split_node(
            pieces,
            child,
            DocumentNodePosition {
                object,
                parent: Some(position.object),
                ordinal: ordinal as u64,
            },
            child_occurrence,
            Some(occurrence),
            count,
            next,
            token,
        )?;
    }
    pieces.push(SourcePiece::Leave {
        object: position.object,
        occurrence,
    });
    Ok(())
}

fn admit_piece(
    consumer: &mut LinkedDocumentConsumer<'_>,
    piece: SourcePiece,
    continuation: Option<DocumentContinuation>,
) -> Result<AdmittedDocumentPage, ErrorCode> {
    admit_piece_with_list(consumer, piece, continuation, None)
}

fn admit_piece_with_list(
    consumer: &mut LinkedDocumentConsumer<'_>,
    piece: SourcePiece,
    continuation: Option<DocumentContinuation>,
    list_items: Option<u64>,
) -> Result<AdmittedDocumentPage, ErrorCode> {
    admit_piece_with_container(consumer, piece, continuation, list_items, None, None)
}

fn admit_piece_with_container(
    consumer: &mut LinkedDocumentConsumer<'_>,
    piece: SourcePiece,
    continuation: Option<DocumentContinuation>,
    list_items: Option<u64>,
    table: Option<(u64, okur_core::linearize::TableColumnContext)>,
    region_children: Option<u64>,
) -> Result<AdmittedDocumentPage, ErrorCode> {
    let credit = consumer
        .reserve_page(page_allowance()?, 64 * 1024)
        .map_err(|_| ErrorCode::Fault)?;
    let request = credit.request();
    let data = match &piece {
        SourcePiece::Fragment(_, text) => text.as_bytes(),
        _ => &[],
    };
    let mut acquired = credit
        .allocate_bytes(data.len())
        .map_err(|_| ErrorCode::Fault)?;
    acquired.bytes_mut().copy_from_slice(data);
    let mut page = acquired.allocate_records(1).map_err(|_| ErrorCode::Fault)?;
    match piece {
        SourcePiece::Enter(enter, node) => {
            page.push(DocumentPageRecord::Enter(enter))
                .map_err(|_| ErrorCode::Fault)?;
            page.reserve_aom_headers(1).map_err(|_| ErrorCode::Fault)?;
            page.push_aom_header(DocumentAomHeader {
                occurrence: enter.occurrence,
                object: enter.position.object,
                node: *node,
            })
            .map_err(|_| ErrorCode::Fault)?;
            if let Some(items) = list_items {
                page.attest_streamed_list_items(enter.occurrence, enter.position.object, items)
                    .map_err(|_| ErrorCode::Fault)?;
            }
            if let Some(children) = region_children {
                assert_eq!(
                    page.attest_streamed_region(
                        enter.occurrence,
                        enter.position.object,
                        children + 1
                    ),
                    Err(Rejection::InvalidChunk)
                );
                page.attest_streamed_region(enter.occurrence, enter.position.object, children)
                    .map_err(|_| ErrorCode::Fault)?;
            }
            if let Some((rows, context)) = table {
                page.attest_streamed_table(enter.occurrence, enter.position.object, rows, context)
                    .map_err(|_| ErrorCode::Fault)?;
            }
        }
        SourcePiece::Fragment(record, _) => page.push(record).map_err(|_| ErrorCode::Fault)?,
        SourcePiece::Leave { object, occurrence } => page
            .push(DocumentPageRecord::Leave { object, occurrence })
            .map_err(|_| ErrorCode::Fault)?,
    }
    let header = DocumentPageHeader {
        key: request.key,
        sequence: request.sequence,
        requested: request.continuation,
        next: continuation,
    };
    assert!(matches!(
        consumer.stage(header, page),
        StructuredStage::Ready
    ));
    match consumer.accept_pending() {
        StructuredAdmission::Accepted(page) => Ok(page),
        _ => Err(ErrorCode::Fault),
    }
}

#[test]
fn closed_units_resume_across_every_record_and_unicode_fragment() -> Result<(), ErrorCode> {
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
    let mut id = 1;
    let mut reference = root_header();
    reference.children = vec![block(&mut id, 0), block(&mut id, 1)];
    let mut pieces = Vec::new();
    let mut next = 1;
    let mut token = root.token;
    split_node(
        &mut pieces,
        reference.clone(),
        DocumentNodePosition {
            object: root,
            parent: None,
            ordinal: 0,
        },
        0,
        None,
        2,
        &mut next,
        &mut token,
    )?;
    let count = pieces.len();
    let mut continuation = ContinuationId::FIRST;
    let mut oracle = Oracle::default();
    let mut installed = 0;
    let mut start = 0u64;
    for (index, piece) in pieces.into_iter().enumerate() {
        assert_eq!(
            sink.publish_live_contexts(generation, &[context])?,
            generation
        );
        let end = index + 1 == count;
        let page = admit_piece(
            &mut consumer,
            piece,
            (!end).then_some(DocumentContinuation {
                key,
                id: continuation,
                native_range: None,
            }),
        )?;
        if index == 0 {
            assert_eq!(
                assembly.prepare(consumer.transaction(), &mut directory, &page),
                Err(Rejection::Unsupported)
            );
        }
        let progress = assembly
            .ingest_page(consumer.transaction(), &page)
            .map_err(|_| ErrorCode::Fault)?;
        drop(page);
        match progress {
            ClosedPageProgress::NeedPage => {
                assert!(matches!(
                    directory.lookup(consumer.transaction(), start),
                    Ok(DocumentWindowLookup::Unknown)
                ));
            }
            ClosedPageProgress::UnitReady => {
                // Block all remaining cache with an ordinary build lease.
                // A staged unit must survive this temporary pressure.
                let available =
                    DOCUMENT_CACHE_BYTES - sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
                let pressure = consumer
                    .transaction()
                    .reserve_segment_build(available, 0)
                    .map_err(|_| ErrorCode::Fault)?;
                assert_eq!(
                    assembly.prepare_staged(consumer.transaction(), &mut directory),
                    Err(Rejection::WouldBlock)
                );
                drop(pressure);
                assembly
                    .prepare_staged(consumer.transaction(), &mut directory)
                    .map_err(|_| ErrorCode::Fault)?;
                assert!(matches!(
                    assembly.install(consumer.transaction(), &mut directory),
                    ClosedBlockInstallation::Installed { .. }
                ));
                let pin = match directory
                    .lookup(consumer.transaction(), start)
                    .map_err(|_| ErrorCode::Fault)?
                {
                    DocumentWindowLookup::Resident(pin) => pin,
                    _ => return Err(ErrorCode::Fault),
                };
                oracle.push(pin.buffer(), pin.closed_position().ok_or(ErrorCode::Fault)?)?;
                start = pin.range().logical_end;
                installed += 1;
            }
            ClosedPageProgress::End => assert!(end),
        }
        continuation = continuation.checked_next().ok_or(ErrorCode::Fault)?;
    }
    assert_eq!(installed, 2);
    let proof = consumer.accepted_coverage().map_err(|_| ErrorCode::Fault)?;
    let receipt = assembly
        .coverage(consumer.transaction(), proof)
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(receipt.nodes(), next);
    assert_eq!(receipt.position(), oracle.position);
    oracle.compare(&VirtualBuffer::from_aom_owned(reference));
    drop(consumer);
    assert!(t.cancellation().cancel());
    assembly
        .drain_retired(&t, &mut directory)
        .map_err(|_| ErrorCode::Fault)?;
    drop((assembly, directory, storage, t));
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[test]
fn retirement_drains_open_unit_without_releasing_held_page() -> Result<(), ErrorCode> {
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
    let mut reference = root_header();
    let mut id = 1;
    reference.children.push(block(&mut id, 0));
    let mut pieces = Vec::new();
    let mut next = 1;
    let mut token = root.token;
    split_node(
        &mut pieces,
        reference,
        DocumentNodePosition {
            object: root,
            parent: None,
            ordinal: 0,
        },
        0,
        None,
        1,
        &mut next,
        &mut token,
    )?;
    let first = pieces.into_iter().next().ok_or(ErrorCode::Fault)?;
    let page = admit_piece(
        &mut consumer,
        first,
        Some(DocumentContinuation {
            key,
            id: ContinuationId::FIRST,
            native_range: None,
        }),
    )?;
    let before = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    assert_eq!(
        assembly.ingest_page(consumer.transaction(), &page),
        Ok(ClosedPageProgress::NeedPage)
    );
    assert!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0 > before);
    assert!(consumer.transaction().cancellation().cancel());
    assembly
        .drain_retired(consumer.transaction(), &mut directory)
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        before
    );
    assert_eq!(
        assembly.ingest_page(consumer.transaction(), &page),
        Err(Rejection::Stale)
    );
    drop(consumer);
    drop((assembly, directory, storage, t));
    assert!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0 >= DOCUMENT_PAGE_BYTES);
    drop(page);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

impl NativeTraversalCommit for () {
    fn commit_accepted(&mut self, _header: &DocumentPageHeader) -> Result<(), Rejection> {
        Ok(())
    }
}

#[test]
fn shared_source_page_keeps_exact_window_extents_and_navigation_gaps() -> Result<(), ErrorCode> {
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
    let mut id = 1;
    let mut reference = root_header();
    reference.children = vec![block(&mut id, 0), block(&mut id, 1)];
    let mut payload = Vec::new();
    payload_tree(&reference, &mut payload);
    let credit = consumer
        .reserve_page(page_allowance()?, 256 * 1024)
        .map_err(|_| ErrorCode::Fault)?;
    let traversal = consumer
        .transaction()
        .reserve_native_traversal(
            DocumentTraversalAllowance::new(16 * 1024, 32).map_err(|_| ErrorCode::Fault)?,
        )
        .map_err(|_| ErrorCode::Fault)?;
    let mut traversal = traversal
        .bind(&credit, |_| Ok(()))
        .map_err(|_| ErrorCode::Fault)?;
    let request = credit.request();
    let mut acquired = credit
        .allocate_bytes(payload.len())
        .map_err(|_| ErrorCode::Fault)?;
    acquired.bytes_mut().copy_from_slice(&payload);
    let mut page = acquired
        .allocate_records(96)
        .map_err(|_| ErrorCode::Fault)?;
    page.reserve_aom_headers(32).map_err(|_| ErrorCode::Fault)?;
    let mut producer = FixtureProducer {
        root,
        next_occurrence: 1,
        token: root.token,
        byte_offset: 0,
    };
    let children = producer.enter(
        &mut page,
        reference.clone(),
        DocumentNodePosition {
            object: root,
            parent: None,
            ordinal: 0,
        },
        0,
        None,
        2,
    )?;
    for (ordinal, child) in children.into_iter().enumerate() {
        producer.subtree(&mut page, child, root, 0, ordinal as u64)?;
    }
    page.push(DocumentPageRecord::Leave {
        object: root,
        occurrence: 0,
    })
    .map_err(|_| ErrorCode::Fault)?;
    let header = DocumentPageHeader {
        key,
        sequence: request.sequence,
        requested: request.continuation,
        next: None,
    };
    assert!(matches!(
        consumer.stage(header, page),
        StructuredStage::Ready
    ));
    let page = match consumer.accept_pending() {
        StructuredAdmission::Accepted(page) => page,
        _ => return Err(ErrorCode::Fault),
    };
    // Accepted receipt acknowledges local retirement without acquiring
    // another page, including the final page of this original traversal.
    let traversal_receipt = page.traversal_receipt().ok_or(ErrorCode::Fault)?;
    traversal
        .acknowledge_accepted(traversal_receipt)
        .map_err(|_| ErrorCode::Fault)?;
    let proof = consumer.accepted_coverage().map_err(|_| ErrorCode::Fault)?;
    assert_eq!(
        assembly.prepare(consumer.transaction(), &mut directory, &page),
        Err(Rejection::Unsupported)
    );
    assert_eq!(
        assembly.ingest_page(consumer.transaction(), &page),
        Ok(ClosedPageProgress::UnitReady)
    );
    assert!(assembly.needs_same_page());
    assembly
        .prepare_staged(consumer.transaction(), &mut directory)
        .map_err(|_| ErrorCode::Fault)?;
    assert!(matches!(
        assembly.install(consumer.transaction(), &mut directory),
        ClosedBlockInstallation::Installed { .. }
    ));
    assert!(assembly.coverage(consumer.transaction(), proof).is_err());
    let a = directory
        .closed_descriptor(consumer.transaction(), 0)
        .map_err(|_| ErrorCode::Fault)?
        .ok_or(ErrorCode::Fault)?;
    assert_eq!(a.extent.first_record, 0);
    assert_eq!(a.extent.first, header);
    assert_eq!(a.extent.last, header);
    assert!(
        matches!(directory.next_closed_structure(consumer.transaction(), a.anchor.range, 0, ClosedStructure::Table),
        Ok(ClosedStructureLookup::Unknown { occurrence }) if occurrence == a.anchor.range.logical_end)
    );
    assert_eq!(
        assembly.ingest_page(consumer.transaction(), &page),
        Ok(ClosedPageProgress::UnitReady)
    );
    assert!(!assembly.needs_same_page());
    // A queued refetch demand must not be overwritten by the next forward
    // staged unit. Service it first without reacquiring the admitted page.
    let old = directory.evict(a.anchor.range).ok_or(ErrorCode::Fault)?;
    let first_request = directory
        .request_closed_refetch(consumer.transaction(), a)
        .map_err(|_| ErrorCode::Fault)?;
    let original_request = directory.next_request();
    assert_eq!(
        assembly.prepare_staged(consumer.transaction(), &mut directory),
        Err(Rejection::WouldBlock)
    );
    assert_eq!(directory.next_request(), original_request);
    let first_credit = directory
        .reserve_closed_refetch(
            consumer.transaction(),
            first_request,
            page_allowance()?,
            64 * 1024,
        )
        .map_err(|_| ErrorCode::Fault)?;
    let mut first_root = root_header();
    first_root
        .children
        .push(reference.children.first().ok_or(ErrorCode::Fault)?.clone());
    let pending = first_credit
        .finish(
            ClosedRefetchObservation {
                source: key.source,
                before: context.resolved,
                after: context.resolved,
                range: a.anchor.range,
                sensitivity: Sensitivity::Ordinary,
            },
            first_root,
        )
        .map_err(|_| ErrorCode::Fault)?;
    assert!(matches!(
        directory.install_closed_refetch(consumer.transaction(), pending),
        ClosedRefetchInstallation::Installed
    ));
    let restored = match directory
        .lookup(consumer.transaction(), 0)
        .map_err(|_| ErrorCode::Fault)?
    {
        DocumentWindowLookup::Resident(pin) => pin,
        _ => return Err(ErrorCode::Fault),
    };
    assert_eq!(old.buffer().text, restored.buffer().text);
    drop((old, restored));

    assembly
        .prepare_staged(consumer.transaction(), &mut directory)
        .map_err(|_| ErrorCode::Fault)?;
    assert!(matches!(
        assembly.install(consumer.transaction(), &mut directory),
        ClosedBlockInstallation::Installed { .. }
    ));
    drop(page);
    let b = directory
        .closed_descriptor(consumer.transaction(), a.anchor.range.logical_end)
        .map_err(|_| ErrorCode::Fault)?
        .ok_or(ErrorCode::Fault)?;
    assert_eq!(b.extent.first, header);
    assert_eq!(b.extent.first_record, a.extent.last_record_exclusive);
    let receipt = assembly
        .coverage(consumer.transaction(), proof)
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(receipt.nodes(), 25);
    assert_eq!(receipt.position(), b.end);
    let end_observation = ClosedProviderEndObservation {
        source: key.source,
        before: context.resolved,
        after: context.resolved,
        permission: Permission::Granted,
        sensitivity: Sensitivity::Ordinary,
        final_sequence: header.sequence,
        observed_nodes: receipt.nodes(),
        observed_utf8_bytes: payload.len() as u64,
        root_exhausted: true,
    };
    let wrong = ClosedProviderEndObservation {
        root_exhausted: false,
        ..end_observation
    };
    assert!(matches!(
        assembly.confirm_provider_end(consumer.transaction(), proof, wrong),
        Err(Rejection::InvalidChunk)
    ));
    let wrong = ClosedProviderEndObservation {
        observed_nodes: receipt.nodes() - 1,
        ..end_observation
    };
    assert!(matches!(
        assembly.confirm_provider_end(consumer.transaction(), proof, wrong),
        Err(Rejection::InvalidChunk)
    ));
    let wrong = ClosedProviderEndObservation {
        sensitivity: Sensitivity::Unknown,
        ..end_observation
    };
    assert!(matches!(
        assembly.confirm_provider_end(consumer.transaction(), proof, wrong),
        Err(Rejection::Protected)
    ));
    assert!(matches!(
        assembly.confirm_provider_end(consumer.transaction(), proof, end_observation),
        Err(Rejection::WouldBlock)
    ));
    drop(traversal);
    let end = assembly
        .confirm_provider_end(consumer.transaction(), proof, end_observation)
        .map_err(|_| ErrorCode::Fault)?;
    assert!(matches!(
        directory.closed_coverage_status(consumer.transaction(), &end),
        Ok(ClosedCoverageStatus::AllResident)
    ));
    assert!(matches!(
        directory.next_closed_structure_to_end(
            consumer.transaction(),
            &end,
            b.anchor.range,
            0,
            ClosedStructure::Heading(None)
        ),
        Ok(None)
    ));
    for (unit, total) in [
        (ClosedTextUnit::Line, b.end.lines),
        (ClosedTextUnit::Word, b.end.words),
        (ClosedTextUnit::Paragraph, b.end.paragraphs),
        (ClosedTextUnit::Sentence, b.end.sentences),
    ] {
        assert!(matches!(
            directory.closed_text_unit_to_end(consumer.transaction(), &end, unit, total),
            Ok(None)
        ));
        assert!(matches!(
            directory.closed_text_unit_to_end(consumer.transaction(), &end, unit, total - 1),
            Ok(Some(ClosedTextLookup::Resident { .. }))
        ));
    }
    let invented = DocumentSegmentRange {
        logical_start: receipt.nodes(),
        logical_end: receipt.nodes() + 1,
        ..b.anchor.range
    };
    assert!(matches!(
        directory.next_closed_structure_to_end(
            consumer.transaction(),
            &end,
            invented,
            0,
            ClosedStructure::Heading(None)
        ),
        Ok(Some(ClosedStructureLookup::Unknown { .. }))
    ));

    let mut refetch_root = root_header();
    refetch_root
        .children
        .push(reference.children.get(1).ok_or(ErrorCode::Fault)?.clone());
    let full = VirtualBuffer::from_aom_owned(reference);
    // Every global text ordinal maps to the existing reference, not a
    // transport boundary. Check both windows, including Unicode fields.
    for (unit, count) in [
        (ClosedTextUnit::Line, full.lines.len()),
        (ClosedTextUnit::Word, full.words.len()),
        (ClosedTextUnit::Paragraph, full.paragraphs.len()),
        (ClosedTextUnit::Sentence, full.sentence_count()),
    ] {
        for index in 0..count {
            let (segment, local_index) =
                match directory.closed_text_unit(consumer.transaction(), unit, index as u64) {
                    Ok(ClosedTextLookup::Resident {
                        segment,
                        local_index,
                    }) => (segment, local_index),
                    _ => return Err(ErrorCode::Fault),
                };
            let base = segment.closed_position().ok_or(ErrorCode::Fault)?;
            let buffer = segment.buffer();
            let (local, global) = match unit {
                ClosedTextUnit::Line => {
                    let l = buffer.lines.get(local_index).ok_or(ErrorCode::Fault)?;
                    let g = full.lines.get(index).ok_or(ErrorCode::Fault)?;
                    assert_eq!(l.speech, g.speech);
                    ((l.start_offset, &l.text), (g.start_offset, &g.text))
                }
                ClosedTextUnit::Word => {
                    let l = buffer.words.get(local_index).ok_or(ErrorCode::Fault)?;
                    let g = full.words.get(index).ok_or(ErrorCode::Fault)?;
                    ((l.start_offset, &l.text), (g.start_offset, &g.text))
                }
                ClosedTextUnit::Sentence => {
                    let l = buffer.sentence_unit(local_index).ok_or(ErrorCode::Fault)?;
                    let g = full.sentence_unit(index).ok_or(ErrorCode::Fault)?;
                    assert_eq!(l.offset as u64 + base.utf8, g.offset as u64);
                    assert_eq!(l.speech(), g.speech());
                    continue;
                }
                ClosedTextUnit::Paragraph => {
                    let l = buffer.paragraphs.get(local_index).ok_or(ErrorCode::Fault)?;
                    let g = full.paragraphs.get(index).ok_or(ErrorCode::Fault)?;
                    assert_eq!(l.speech, g.speech);
                    ((l.start_offset, &l.text), (g.start_offset, &g.text))
                }
            };
            assert_eq!(local.0 as u64 + base.utf8, global.0 as u64);
            assert_eq!(local.1, global.1);
        }
        assert!(matches!(
            directory.closed_text_unit(consumer.transaction(), unit, count as u64),
            Ok(ClosedTextLookup::Unknown { .. })
        ));
    }
    assert!(matches!(
        directory.previous_closed_structure(
            consumer.transaction(),
            a.anchor.range,
            0,
            ClosedStructure::Heading(None)
        ),
        Ok(None)
    ));
    let heading = full.headings.last().ok_or(ErrorCode::Fault)?.0 as u64;
    assert!(
        matches!(directory.previous_closed_structure(consumer.transaction(), b.anchor.range, 0, ClosedStructure::Heading(None)),
        Ok(Some(ClosedStructureLookup::Found { global_offset, .. })) if global_offset == heading)
    );
    for (kind, offset) in [
        (
            ClosedStructure::BlockQuote,
            *full.block_quotes.first().ok_or(ErrorCode::Fault)?,
        ),
        (
            ClosedStructure::ListItem,
            *full.list_items.first().ok_or(ErrorCode::Fault)?,
        ),
        (
            ClosedStructure::Landmark,
            *full.landmarks.first().ok_or(ErrorCode::Fault)?,
        ),
    ] {
        assert!(
            matches!(directory.next_closed_structure(consumer.transaction(),a.anchor.range,0,kind),Ok(ClosedStructureLookup::Found{global_offset,..}) if global_offset==offset as u64)
        );
    }
    let first_pin = directory.evict(a.anchor.range).ok_or(ErrorCode::Fault)?;
    assert!(
        matches!(directory.closed_text_unit(consumer.transaction(), ClosedTextUnit::Sentence, a.start.sentences),
        Ok(ClosedTextLookup::Demand(known)) if known == a)
    );
    assert!(
        matches!(directory.previous_closed_structure(consumer.transaction(), b.anchor.range, 0, ClosedStructure::Heading(None)),
        Ok(Some(ClosedStructureLookup::Demand(known))) if known == a)
    );
    assert!(
        matches!(directory.closed_text_unit(consumer.transaction(), ClosedTextUnit::Word, a.start.words),
        Ok(ClosedTextLookup::Demand(known)) if known == a)
    );
    // Use a real fresh refetch to restore the first window again.
    let req = directory
        .request_closed_refetch(consumer.transaction(), a)
        .map_err(|_| ErrorCode::Fault)?;
    let credit = directory
        .reserve_closed_refetch(consumer.transaction(), req, page_allowance()?, 64 * 1024)
        .map_err(|_| ErrorCode::Fault)?;
    let mut first_id = 1;
    let first_root = root_header().with_children(vec![block(&mut first_id, 0)]);
    let pending = credit
        .finish(
            ClosedRefetchObservation {
                source: key.source,
                before: context.resolved,
                after: context.resolved,
                range: a.anchor.range,
                sensitivity: Sensitivity::Ordinary,
            },
            first_root,
        )
        .map_err(|_| ErrorCode::Fault)?;
    assert!(matches!(
        directory.install_closed_refetch(consumer.transaction(), pending),
        ClosedRefetchInstallation::Installed
    ));
    drop(first_pin);
    let table_offset = full
        .table_offsets
        .first()
        .copied()
        .ok_or(ErrorCode::Fault)? as u64;
    let pin = match directory.next_closed_structure(
        consumer.transaction(),
        a.anchor.range,
        0,
        ClosedStructure::Table,
    ) {
        Ok(ClosedStructureLookup::Found {
            segment,
            local_offset,
            global_offset,
        }) => {
            assert_eq!(global_offset, table_offset);
            assert_eq!(
                segment.buffer().table_offsets.first().copied(),
                Some(local_offset)
            );
            segment
        }
        _ => return Err(ErrorCode::Fault),
    };
    assert_eq!(pin.range(), b.anchor.range);
    match directory.closed_line(consumer.transaction(), b.start.lines) {
        Ok(ClosedLineLookup::Resident {
            segment,
            local_line,
        }) => {
            assert_eq!(local_line, 0);
            assert_eq!(segment.range(), b.anchor.range);
        }
        _ => return Err(ErrorCode::Fault),
    }
    let anchor = match directory
        .closed_cursor_anchor(consumer.transaction(), b.anchor.range, 0)
        .map_err(|_| ErrorCode::Fault)?
    {
        ClosedCursorLookup::Resident { anchor, .. } => anchor,
        _ => return Err(ErrorCode::Fault),
    };
    assert_eq!(
        (anchor.global_utf8, anchor.global_line),
        (table_offset, b.start.lines)
    );
    assert_eq!(anchor.original.occurrence, b.anchor.range.logical_start);
    assert_eq!(anchor.original.object, b.anchor.range.first);
    let focus = match directory
        .closed_focus_anchor(
            consumer.transaction(),
            anchor.original.object,
            anchor.original.occurrence,
        )
        .map_err(|_| ErrorCode::Fault)?
    {
        ClosedCursorLookup::Resident { anchor, .. } => anchor,
        _ => return Err(ErrorCode::Fault),
    };
    assert_eq!(focus, anchor);
    assert!(matches!(
        directory.closed_focus_anchor(consumer.transaction(), root, anchor.original.occurrence),
        Err(Rejection::Stale)
    ));
    let mut wrong_anchor = anchor;
    wrong_anchor.global_utf8 += 1;
    assert!(matches!(
        directory.restore_closed_cursor(consumer.transaction(), wrong_anchor),
        Err(Rejection::Stale)
    ));
    drop(directory.evict(b.anchor.range));
    assert!(
        matches!(directory.restore_closed_cursor(consumer.transaction(),anchor),Ok(ClosedCursorLookup::Demand(known)) if known==b)
    );
    assert!(
        matches!(directory.closed_focus_anchor(consumer.transaction(),anchor.original.object,anchor.original.occurrence),Ok(ClosedCursorLookup::Demand(known)) if known==b)
    );

    assert_eq!(
        directory.closed_descriptor(consumer.transaction(), b.anchor.range.logical_start),
        Ok(Some(b))
    );
    assert!(
        matches!(directory.next_closed_structure(consumer.transaction(), a.anchor.range, 0, ClosedStructure::Table),
        Ok(ClosedStructureLookup::Demand(known)) if known == b)
    );
    assert!(
        matches!(directory.closed_line(consumer.transaction(), b.start.lines),
        Ok(ClosedLineLookup::Demand(known)) if known == b)
    );
    assert!(
        matches!(directory.closed_coverage_status(consumer.transaction(), &end), Ok(ClosedCoverageStatus::Demand(known)) if known == b)
    );
    assert!(
        matches!(directory.next_closed_structure_to_end(consumer.transaction(), &end, a.anchor.range, 0, ClosedStructure::Table), Ok(Some(ClosedStructureLookup::Demand(known))) if known == b)
    );
    // Fresh fixture owner query, not a reused forward continuation.
    let observation = || ClosedRefetchObservation {
        source: key.source,
        before: context.resolved,
        after: context.resolved,
        range: b.anchor.range,
        sensitivity: Sensitivity::Ordinary,
    };
    let request = directory
        .request_closed_refetch(consumer.transaction(), b)
        .map_err(|_| ErrorCode::Fault)?;
    let queued = directory.next_request();
    let before_claim = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    assert_eq!(
        directory.validate_unclaimed_closed_refetch(consumer.transaction(), request),
        Ok(())
    );
    assert_eq!(directory.next_request(), queued);
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        before_claim
    );
    let guard = sink.live.write().map_err(|_| ErrorCode::Fault)?;
    assert_eq!(
        directory.validate_unclaimed_closed_refetch(consumer.transaction(), request),
        Err(Rejection::WouldBlock)
    );
    drop(guard);
    let (foreign_sink, _foreign_rx, foreign_context, foreign_generation) = fixture()?;
    let (foreign, foreign_key) = begin(
        &foreign_sink,
        foreign_context,
        foreign_generation,
        SourceId::FIRST,
    )?;
    assert_eq!(foreign_key, key);
    assert_eq!(
        directory.validate_unclaimed_closed_refetch(&foreign, request),
        Err(Rejection::Stale)
    );
    drop(foreign);
    assert_eq!(
        foreign_sink
            .document_cache_usage()
            .ok_or(ErrorCode::Fault)?
            .0,
        0
    );
    let pressure = CacheBudget::reserve(
        &consumer.transaction().state._lease.0,
        DOCUMENT_CACHE_BYTES - before_claim,
    )
    .map_err(|_| ErrorCode::Fault)?;
    assert!(matches!(
        directory.reserve_closed_refetch(
            consumer.transaction(),
            request,
            page_allowance()?,
            64 * 1024
        ),
        Err(Rejection::WouldBlock)
    ));
    drop(pressure);
    assert_eq!(directory.next_request(), queued);
    assert_eq!(
        directory.validate_unclaimed_closed_refetch(consumer.transaction(), request),
        Ok(())
    );
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        before_claim
    );
    assert_eq!(request.revision(), key.root);
    assert_eq!(request.source(), key.source);
    let credit = directory
        .reserve_closed_refetch(
            consumer.transaction(),
            request,
            page_allowance()?,
            64 * 1024,
        )
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(
        directory.validate_unclaimed_closed_refetch(consumer.transaction(), request),
        Err(Rejection::WouldBlock)
    );
    // Native owner retains this exact claimed credit on verifier Busy.
    let claimed = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    let guard = sink.live.write().map_err(|_| ErrorCode::Fault)?;
    assert_eq!(credit.validate(), Err(Rejection::WouldBlock));
    assert_eq!(directory.next_request(), queued);
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        claimed
    );
    drop(guard);
    assert_eq!(credit.validate(), Ok(()));
    assert_eq!(credit.allowance(), page_allowance()?);
    assert_eq!(credit.scratch_bytes(), 64 * 1024);
    assert_eq!(ingress(&sink)?.1, DOCUMENT_PAGE_BYTES);
    // A refetch uses the shared native worker registration, not an extra
    // producer path that bypasses forward acquisition ownership.
    assert_eq!(
        directory
            .reserve_closed_refetch(
                consumer.transaction(),
                request,
                page_allowance()?,
                64 * 1024
            )
            .err(),
        Some(Rejection::WouldBlock)
    );
    let mut changed = refetch_root.clone();
    let table = changed.children.first_mut().ok_or(ErrorCode::Fault)?;
    // Same length, same revision claim, different content must fail.
    table.name = Some("Data 2".into());
    assert!(matches!(
        credit.finish(observation(), changed),
        Err(Rejection::Stale)
    ));
    assert!(directory.abandon_closed_refetch(request));
    let abandoned = request;
    let request = directory
        .request_closed_refetch(consumer.transaction(), b)
        .map_err(|_| ErrorCode::Fault)?;
    assert_ne!(abandoned, request);
    assert_eq!(
        directory.validate_unclaimed_closed_refetch(consumer.transaction(), abandoned),
        Err(Rejection::Stale)
    );
    assert!(!directory.abandon_closed_refetch(abandoned));
    assert_eq!(
        directory.validate_unclaimed_closed_refetch(consumer.transaction(), request),
        Ok(())
    );
    let credit = directory
        .reserve_closed_refetch(
            consumer.transaction(),
            request,
            page_allowance()?,
            64 * 1024,
        )
        .map_err(|_| ErrorCode::Fault)?;
    let mut denied = credit.stage(observation(), Permission::Denied, refetch_root.clone());
    assert!(matches!(denied.try_finish(), Err(Rejection::Protected)));
    assert!(denied.request().is_none());
    assert!(matches!(denied.try_finish(), Err(Rejection::Stale)));
    assert!(directory.abandon_closed_refetch(request));
    let request = directory
        .request_closed_refetch(consumer.transaction(), b)
        .map_err(|_| ErrorCode::Fault)?;
    let credit = directory
        .reserve_closed_refetch(
            consumer.transaction(),
            request,
            page_allowance()?,
            64 * 1024,
        )
        .map_err(|_| ErrorCode::Fault)?;
    let mut wrong = observation();
    wrong.after.revision = Some(RevisionRef {
        object: key.root.object,
        revision: key.root.revision.checked_next().ok_or(ErrorCode::Fault)?,
    });
    assert!(matches!(
        credit.finish(wrong, refetch_root.clone()),
        Err(Rejection::Stale)
    ));
    assert!(directory.abandon_closed_refetch(request));
    let request = directory
        .request_closed_refetch(consumer.transaction(), b)
        .map_err(|_| ErrorCode::Fault)?;
    let credit = directory
        .reserve_closed_refetch(
            consumer.transaction(),
            request,
            page_allowance()?,
            64 * 1024,
        )
        .map_err(|_| ErrorCode::Fault)?;
    let pending = credit
        .finish(observation(), refetch_root.clone())
        .map_err(|_| ErrorCode::Fault)?;
    let queued = directory.next_request();
    let (foreign_sink, _foreign_rx, foreign_context, foreign_generation) = fixture()?;
    let (foreign, foreign_key) = begin(
        &foreign_sink,
        foreign_context,
        foreign_generation,
        SourceId::FIRST,
    )?;
    assert_eq!(foreign_key, key);
    assert!(matches!(
        directory.install_closed_refetch(&foreign, pending),
        ClosedRefetchInstallation::Rejected(Rejection::Stale)
    ));
    assert_eq!(directory.next_request(), queued);
    assert_eq!(
        directory.validate_unclaimed_closed_refetch(consumer.transaction(), request),
        Err(Rejection::WouldBlock)
    );
    assert_eq!(ingress(&sink)?.1, 0);
    assert!(directory.abandon_closed_refetch(request));
    drop(foreign);
    assert_eq!(
        foreign_sink
            .document_cache_usage()
            .ok_or(ErrorCode::Fault)?
            .0,
        0
    );
    let request = directory
        .request_closed_refetch(consumer.transaction(), b)
        .map_err(|_| ErrorCode::Fault)?;
    let credit = directory
        .reserve_closed_refetch(
            consumer.transaction(),
            request,
            page_allowance()?,
            64 * 1024,
        )
        .map_err(|_| ErrorCode::Fault)?;
    // No payload clone or second query when preflight or the final
    // publication validation is contended. Retain the original credit
    // and both its acquisition/build reservations across these retries.
    let mut work = credit.stage(observation(), Permission::Granted, refetch_root.clone());
    let charge = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    let held = sink.live.write().map_err(|_| ErrorCode::Fault)?;
    assert!(matches!(work.prepare(), Err(Rejection::WouldBlock)));
    assert_eq!(work.request(), Some(request));
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        charge
    );
    assert_eq!(ingress(&sink)?.1, DOCUMENT_PAGE_BYTES);
    drop(held);
    work.prepare().map_err(|_| ErrorCode::Fault)?;
    let held = sink.live.write().map_err(|_| ErrorCode::Fault)?;
    assert!(matches!(work.try_finish(), Err(Rejection::WouldBlock)));
    assert_eq!(work.request(), Some(request));
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        charge
    );
    assert_eq!(ingress(&sink)?.1, DOCUMENT_PAGE_BYTES);
    drop(held);
    let pending = work.try_finish().map_err(|_| ErrorCode::Fault)?;
    assert!(work.request().is_none());
    assert!(matches!(work.try_finish(), Err(Rejection::Stale)));
    assert_eq!(ingress(&sink)?.1, 0);
    let held = sink.live.write().map_err(|_| ErrorCode::Fault)?;
    let pending = match directory.install_closed_refetch(consumer.transaction(), pending) {
        ClosedRefetchInstallation::Retry(pending) => pending,
        _ => return Err(ErrorCode::Fault),
    };
    drop(held);
    assert!(matches!(
        directory.install_closed_refetch(consumer.transaction(), pending),
        ClosedRefetchInstallation::Installed
    ));
    assert_eq!(
        directory.validate_unclaimed_closed_refetch(consumer.transaction(), request),
        Err(Rejection::Stale)
    );
    let refetched = match directory
        .lookup(consumer.transaction(), b.anchor.range.logical_start)
        .map_err(|_| ErrorCode::Fault)?
    {
        DocumentWindowLookup::Resident(refetched) => refetched,
        _ => return Err(ErrorCode::Fault),
    };
    assert_eq!(refetched.buffer().text, pin.buffer().text);
    assert_eq!(refetched.buffer().lines, pin.buffer().lines);
    assert_eq!(refetched.buffer().tables, pin.buffer().tables);
    assert_eq!(refetched.closed_extent(), pin.closed_extent());
    assert_eq!(refetched.closed_position(), pin.closed_position());
    assert!(
        matches!(directory.restore_closed_cursor(consumer.transaction(),anchor),Ok(ClosedCursorLookup::Resident{anchor:restored,..}) if restored==anchor)
    );
    drop(refetched);
    drop(directory.evict(b.anchor.range));
    let request = directory
        .request_closed_refetch(consumer.transaction(), b)
        .map_err(|_| ErrorCode::Fault)?;
    let credit = directory
        .reserve_closed_refetch(
            consumer.transaction(),
            request,
            page_allowance()?,
            64 * 1024,
        )
        .map_err(|_| ErrorCode::Fault)?;
    let pending = credit
        .finish(observation(), refetch_root)
        .map_err(|_| ErrorCode::Fault)?;
    assert!(directory.forget(b.anchor.range));
    assert_eq!(
        directory.validate_unclaimed_closed_refetch(consumer.transaction(), request),
        Err(Rejection::Stale)
    );

    assert!(
        matches!(directory.restore_closed_cursor(consumer.transaction(),anchor),Ok(ClosedCursorLookup::Unknown{occurrence}) if occurrence==b.anchor.range.logical_start)
    );

    assert!(matches!(
        directory.closed_text_unit_to_end(
            consumer.transaction(),
            &end,
            ClosedTextUnit::Sentence,
            b.start.sentences
        ),
        Ok(Some(ClosedTextLookup::Unknown { .. }))
    ));
    assert!(matches!(
        directory.closed_text_unit_to_end(
            consumer.transaction(),
            &end,
            ClosedTextUnit::Sentence,
            b.end.sentences
        ),
        Ok(None)
    ));

    assert!(matches!(
        directory.closed_text_unit(
            consumer.transaction(),
            ClosedTextUnit::Paragraph,
            b.start.paragraphs
        ),
        Ok(ClosedTextLookup::Unknown { .. })
    ));

    assert!(
        matches!(directory.closed_coverage_status(consumer.transaction(), &end), Ok(ClosedCoverageStatus::Unknown { occurrence }) if occurrence == b.anchor.range.logical_start)
    );

    assert!(matches!(
        directory.install_closed_refetch(consumer.transaction(), pending),
        ClosedRefetchInstallation::Rejected(Rejection::Stale)
    ));

    assert!(
        matches!(directory.next_closed_structure(consumer.transaction(), a.anchor.range, 0, ClosedStructure::Table),
        Ok(ClosedStructureLookup::Unknown { occurrence }) if occurrence == b.anchor.range.logical_start)
    );
    assert!(matches!(
        directory.closed_line(consumer.transaction(), b.start.lines),
        Ok(ClosedLineLookup::Unknown { .. })
    ));
    // Independent cancellation rejects a still-in-flight native reply;
    // it may not release that worker's storage before actual return.
    let mut first_root = root_header();
    let mut first_id = 1;
    first_root.children.push(block(&mut first_id, 0));
    drop(directory.evict(a.anchor.range));
    let request = directory
        .request_closed_refetch(consumer.transaction(), a)
        .map_err(|_| ErrorCode::Fault)?;
    let credit = directory
        .reserve_closed_refetch(
            consumer.transaction(),
            request,
            page_allowance()?,
            64 * 1024,
        )
        .map_err(|_| ErrorCode::Fault)?;
    let first_observation = ClosedRefetchObservation {
        source: key.source,
        before: context.resolved,
        after: context.resolved,
        range: a.anchor.range,
        sensitivity: Sensitivity::Ordinary,
    };
    let mut work = credit.stage(first_observation, Permission::Granted, first_root);
    work.prepare().map_err(|_| ErrorCode::Fault)?;
    let held_bytes = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    assert!(consumer.transaction().cancellation().cancel());
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        held_bytes
    );
    assert_eq!(work.validate(), Err(Rejection::Stale));
    assert!(matches!(
        directory.closed_coverage_status(consumer.transaction(), &end),
        Err(Rejection::Stale)
    ));
    drop(end);

    assert!(matches!(work.try_finish(), Err(Rejection::Stale)));
    assert!(work.request().is_none());
    assert!(directory.abandon_closed_refetch(request));
    assert_eq!(ingress(&sink)?.1, 0);

    assert!(matches!(
        directory.closed_line(consumer.transaction(), a.start.lines),
        Err(Rejection::Stale)
    ));
    assert!(matches!(
        directory.previous_closed_structure(
            consumer.transaction(),
            a.anchor.range,
            0,
            ClosedStructure::Heading(None)
        ),
        Err(Rejection::Stale)
    ));
    assert!(matches!(
        directory.closed_text_unit(consumer.transaction(), ClosedTextUnit::Word, 0),
        Err(Rejection::Stale)
    ));
    drop(consumer);
    drop((directory, assembly, storage, t));
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        pin.charged_bytes()
    );
    drop(pin);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[test]
fn root_only_document_preserves_title_and_empty_coverage() -> Result<(), ErrorCode> {
    for name in [None, Some("Fixture title".to_owned())] {
        let (sink, _rx, context, generation) = fixture()?;
        let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
        let mut directory = t.reserve_directory(2).map_err(|_| ErrorCode::Fault)?;
        let mut assembly = directory
            .reserve_closed_assembly(&t)
            .map_err(|_| ErrorCode::Fault)?;
        let mut storage = t
            .reserve_coverage_storage(4)
            .map_err(|_| ErrorCode::Fault)?;
        let mut consumer = storage.start_linked(&mut t).map_err(|_| ErrorCode::Fault)?;
        let root = key.root.object;
        let mut reference = root_header();
        reference.name = name;
        let mut pieces = Vec::new();
        let mut next = 1;
        let mut token = root.token;
        split_node(
            &mut pieces,
            reference.clone(),
            DocumentNodePosition {
                object: root,
                parent: None,
                ordinal: 0,
            },
            0,
            None,
            0,
            &mut next,
            &mut token,
        )?;
        let total = pieces.len();
        let mut continuation = ContinuationId::FIRST;
        for (i, piece) in pieces.into_iter().enumerate() {
            assert_eq!(
                sink.publish_live_contexts(generation, &[context])?,
                generation
            );
            let last = i + 1 == total;
            let page = admit_piece(
                &mut consumer,
                piece,
                (!last).then_some(DocumentContinuation {
                    key,
                    id: continuation,
                    native_range: None,
                }),
            )?;
            let progress = assembly
                .ingest_page(consumer.transaction(), &page)
                .map_err(|_| ErrorCode::Fault)?;
            assert_eq!(
                progress,
                if last {
                    ClosedPageProgress::UnitReady
                } else {
                    ClosedPageProgress::NeedPage
                }
            );
            continuation = continuation.checked_next().ok_or(ErrorCode::Fault)?;
        }
        assembly
            .prepare_staged(consumer.transaction(), &mut directory)
            .map_err(|_| ErrorCode::Fault)?;
        assert!(matches!(
            assembly.install(consumer.transaction(), &mut directory),
            ClosedBlockInstallation::Installed { .. }
        ));
        let proof = consumer.accepted_coverage().map_err(|_| ErrorCode::Fault)?;
        assert_eq!(
            assembly
                .coverage(consumer.transaction(), proof)
                .map_err(|_| ErrorCode::Fault)?
                .nodes(),
            1
        );
        let pin = match directory
            .lookup(consumer.transaction(), 0)
            .map_err(|_| ErrorCode::Fault)?
        {
            DocumentWindowLookup::Resident(pin) => pin,
            _ => return Err(ErrorCode::Fault),
        };
        let full = VirtualBuffer::from_aom_owned(reference);
        assert_eq!(pin.buffer().text, full.text);
        assert_eq!(pin.buffer().lines, full.lines);
        assert_eq!(pin.buffer().words, full.words);
        assert_eq!(pin.buffer().paragraphs, full.paragraphs);
        drop(consumer);
        drop((pin, assembly, directory, storage, t));
        assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    }
    Ok(())
}

#[test]
fn wide_list_streams_through_original_directory_and_refetch() -> Result<(), ErrorCode> {
    const ITEMS: u64 = 2500;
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
    let list_object = ObjectRef {
        token: root.token.checked_next().ok_or(ErrorCode::Fault)?,
        ..root
    };
    let mut producer = FixtureProducer {
        root,
        next_occurrence: 2,
        token: list_object.token,
        byte_offset: 0,
    };
    let list = AomNode::new(1, Role::List);
    let mut reference = root_header();
    let mut full_list = list.clone();
    let mut id = 2usize;
    let mut continuation = ContinuationId::FIRST;
    let mut oracle = Oracle::default();
    let mut resident = VecDeque::new();
    let mut last_item = None;
    let mut last_range = None;
    let mut final_proof = None;
    for ordinal in 0..ITEMS {
        assert_eq!(
            sink.publish_live_contexts(generation, &[context])?,
            generation
        );
        let first = ordinal == 0;
        let last = ordinal + 1 == ITEMS;
        let start = if first { 0 } else { producer.next_occurrence };
        let credit = consumer
            .reserve_page(page_allowance()?, 256 * 1024)
            .map_err(|_| ErrorCode::Fault)?;
        let request = credit.request();
        let mut item = node(&mut id, Role::ListItem);
        item.children
            .push(node(&mut id, Role::Text).with_text(format!("Item {ordinal} e\u{301}😀 ")));
        let mut nested = node(&mut id, Role::List);
        nested
            .children
            .push(node(&mut id, Role::ListItem).with_text("Nested"));
        item.children.push(nested);
        item.children
            .push(node(&mut id, Role::Text).with_text("Tail"));
        full_list.children.push(item.clone());
        if last {
            last_item = Some(item.clone());
        }
        let mut payload = Vec::new();
        if first {
            fields(&root_header(), &mut payload);
            fields(&list, &mut payload);
        }
        payload_tree(&item, &mut payload);
        let mut acquired = credit
            .allocate_bytes(payload.len())
            .map_err(|_| ErrorCode::Fault)?;
        acquired.bytes_mut().copy_from_slice(&payload);
        let mut page = acquired
            .allocate_records(32)
            .map_err(|_| ErrorCode::Fault)?;
        page.reserve_aom_headers(8).map_err(|_| ErrorCode::Fault)?;
        producer.byte_offset = 0;
        if first {
            assert!(producer
                .enter(
                    &mut page,
                    root_header(),
                    DocumentNodePosition {
                        object: root,
                        parent: None,
                        ordinal: 0,
                    },
                    0,
                    None,
                    1
                )?
                .is_empty());
            assert!(producer
                .enter(
                    &mut page,
                    list.clone(),
                    DocumentNodePosition {
                        object: list_object,
                        parent: Some(root),
                        ordinal: 0,
                    },
                    1,
                    Some(0),
                    ITEMS
                )?
                .is_empty());
            page.attest_wide_list_items(1, list_object, ITEMS)
                .map_err(|_| ErrorCode::Fault)?;
        }
        producer.subtree(&mut page, item, list_object, 1, ordinal)?;
        if last {
            page.push(DocumentPageRecord::Leave {
                object: list_object,
                occurrence: 1,
            })
            .map_err(|_| ErrorCode::Fault)?;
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
        assert_eq!(
            assembly.ingest_page(consumer.transaction(), &page),
            Ok(ClosedPageProgress::UnitReady)
        );
        assert!(!assembly.needs_same_page());
        assembly
            .prepare_staged(consumer.transaction(), &mut directory)
            .map_err(|_| ErrorCode::Fault)?;
        if last {
            let proof = consumer.accepted_coverage().map_err(|_| ErrorCode::Fault)?;
            assert!(assembly.coverage(consumer.transaction(), proof).is_err());
            final_proof = Some(proof);
        }
        drop(page);
        match assembly.install(consumer.transaction(), &mut directory) {
            ClosedBlockInstallation::Installed { retired } => drop(retired),
            ClosedBlockInstallation::Retry => {
                let old = resident.pop_front().ok_or(ErrorCode::Fault)?;
                drop(directory.evict(old));
                assert!(directory.forget(old));
                assert!(matches!(
                    assembly.install(consumer.transaction(), &mut directory),
                    ClosedBlockInstallation::Installed { .. }
                ));
            }
            _ => return Err(ErrorCode::Fault),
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
        oracle.push(pin.buffer(), pin.closed_position().ok_or(ErrorCode::Fault)?)?;
        if let Some(closed) = pin.closed_list() {
            assert!(last);
            oracle.spans.push(BufferSpan {
                start_offset: closed.start as usize,
                end_offset: closed.end as usize,
                node_id: closed.list_id,
                role: Role::List,
            });
        } else {
            assert!(!last);
        }
        resident.push_back(pin.range());
        if last {
            last_range = Some(pin.range());
        }
        continuation = continuation.checked_next().ok_or(ErrorCode::Fault)?;
    }
    let proof = final_proof.ok_or(ErrorCode::Fault)?;
    let receipt = assembly
        .coverage(consumer.transaction(), proof)
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(receipt.nodes(), 12502);
    assert_eq!(receipt.nodes(), producer.next_occurrence);
    reference.children.push(full_list);
    let full = VirtualBuffer::from_aom_owned(reference);
    oracle.compare(&full);
    assert_eq!(receipt.position(), oracle.position);
    let range = last_range.ok_or(ErrorCode::Fault)?;
    let desc = directory
        .closed_descriptor(consumer.transaction(), range.logical_start)
        .map_err(|_| ErrorCode::Fault)?
        .ok_or(ErrorCode::Fault)?;
    let original = directory.evict(range).ok_or(ErrorCode::Fault)?;
    let request = directory
        .request_closed_refetch(consumer.transaction(), desc)
        .map_err(|_| ErrorCode::Fault)?;
    let credit = directory
        .reserve_closed_refetch(
            consumer.transaction(),
            request,
            page_allowance()?,
            256 * 1024,
        )
        .map_err(|_| ErrorCode::Fault)?;
    let mut fresh = root_header();
    fresh
        .children
        .push(list.with_children(vec![last_item.ok_or(ErrorCode::Fault)?]));
    let pending = credit
        .finish(
            ClosedRefetchObservation {
                source: key.source,
                before: context.resolved,
                after: context.resolved,
                range,
                sensitivity: Sensitivity::Ordinary,
            },
            fresh,
        )
        .map_err(|_| ErrorCode::Fault)?;
    assert!(matches!(
        directory.install_closed_refetch(consumer.transaction(), pending),
        ClosedRefetchInstallation::Installed
    ));
    let restored = match directory
        .lookup(consumer.transaction(), range.logical_start)
        .map_err(|_| ErrorCode::Fault)?
    {
        DocumentWindowLookup::Resident(pin) => pin,
        _ => return Err(ErrorCode::Fault),
    };
    assert_eq!(original.buffer().lines, restored.buffer().lines);
    assert_eq!(original.closed_list(), restored.closed_list());
    assert_eq!(original.closed_position(), restored.closed_position());
    let (_, high) = sink.document_cache_usage().ok_or(ErrorCode::Fault)?;
    assert!(high <= DOCUMENT_CACHE_BYTES);
    drop((original, restored, consumer));
    assert!(t.cancellation().cancel());
    drop((directory, assembly, storage, t));
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    eprintln!(
        "wide list: {} nodes, {} windows, {} B charged peak",
        receipt.nodes(),
        ITEMS,
        high
    );
    Ok(())
}

#[test]
fn wide_list_split_closing_record_and_following_block() -> Result<(), ErrorCode> {
    const ITEMS: u64 = 32;
    let (sink, _rx, context, generation) = fixture()?;
    let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let mut directory = t.reserve_directory(2).map_err(|_| ErrorCode::Fault)?;
    let mut assembly = directory
        .reserve_closed_assembly(&t)
        .map_err(|_| ErrorCode::Fault)?;
    let mut storage = t
        .reserve_coverage_storage(8)
        .map_err(|_| ErrorCode::Fault)?;
    let mut consumer = storage.start_linked(&mut t).map_err(|_| ErrorCode::Fault)?;
    let root = key.root.object;
    let mut reference = root_header();
    reference
        .children
        .push(AomNode::new(1, Role::Paragraph).with_text("Before"));
    let list = AomNode::new(2, Role::List).with_children(
        (0..ITEMS)
            .map(|i| {
                AomNode::new(3 + i as usize, Role::ListItem).with_text(format!("e\u{301}😀 {i}"))
            })
            .collect(),
    );
    let independently_counted = list
        .children
        .iter()
        .filter(|child| child.role == Role::ListItem)
        .count() as u64;
    assert_eq!(independently_counted, ITEMS);
    reference.children.push(list);
    reference
        .children
        .push(AomNode::new(100, Role::Paragraph).with_text("After"));
    let mut pieces = Vec::new();
    let mut next = 1;
    let mut token = root.token;
    split_node(
        &mut pieces,
        reference.clone(),
        DocumentNodePosition {
            object: root,
            parent: None,
            ordinal: 0,
        },
        0,
        None,
        3,
        &mut next,
        &mut token,
    )?;
    let count = pieces.len();
    let mut continuation = ContinuationId::FIRST;
    let mut oracle = Oracle::default();
    let mut resident = VecDeque::new();
    let mut start = 0u64;
    let mut installed = 0;
    for (index, piece) in pieces.into_iter().enumerate() {
        assert_eq!(
            sink.publish_live_contexts(generation, &[context])?,
            generation
        );
        let last = index + 1 == count;
        let items = matches!(&piece, SourcePiece::Enter(_, node) if node.id == 2)
            .then_some(independently_counted);
        let final_item_leave =
            matches!(&piece, SourcePiece::Leave { occurrence, .. } if *occurrence == ITEMS + 2);
        let list_leave = matches!(&piece, SourcePiece::Leave { occurrence: 2, .. });
        let page = admit_piece_with_list(
            &mut consumer,
            piece,
            (!last).then_some(DocumentContinuation {
                key,
                id: continuation,
                native_range: None,
            }),
            items,
        )?;
        let progress = assembly
            .ingest_page(consumer.transaction(), &page)
            .map_err(|_| ErrorCode::Fault)?;
        if final_item_leave {
            assert_eq!(progress, ClosedPageProgress::NeedPage);
        }
        if list_leave {
            assert_eq!(progress, ClosedPageProgress::UnitReady);
        }
        drop(page);
        if progress == ClosedPageProgress::UnitReady {
            assembly
                .prepare_staged(consumer.transaction(), &mut directory)
                .map_err(|_| ErrorCode::Fault)?;
            match assembly.install(consumer.transaction(), &mut directory) {
                ClosedBlockInstallation::Installed { retired } => drop(retired),
                ClosedBlockInstallation::Retry => {
                    let old = resident.pop_front().ok_or(ErrorCode::Fault)?;
                    drop(directory.evict(old));
                    assert!(directory.forget(old));
                    assert!(matches!(
                        assembly.install(consumer.transaction(), &mut directory),
                        ClosedBlockInstallation::Installed { .. }
                    ));
                }
                _ => return Err(ErrorCode::Fault),
            }
            let pin = match directory
                .lookup(consumer.transaction(), start)
                .map_err(|_| ErrorCode::Fault)?
            {
                DocumentWindowLookup::Resident(pin) => pin,
                _ => return Err(ErrorCode::Fault),
            };
            oracle.push(pin.buffer(), pin.closed_position().ok_or(ErrorCode::Fault)?)?;
            if let Some(closed) = pin.closed_list() {
                assert!(list_leave);
                oracle.spans.push(BufferSpan {
                    start_offset: closed.start as usize,
                    end_offset: closed.end as usize,
                    node_id: closed.list_id,
                    role: Role::List,
                });
            }
            start = pin.range().logical_end;
            resident.push_back(pin.range());
            installed += 1;
        }
        continuation = continuation.checked_next().ok_or(ErrorCode::Fault)?;
    }
    assert_eq!(installed, ITEMS + 2);
    let proof = consumer.accepted_coverage().map_err(|_| ErrorCode::Fault)?;
    assert_eq!(
        assembly
            .coverage(consumer.transaction(), proof)
            .map_err(|_| ErrorCode::Fault)?
            .nodes(),
        next
    );
    oracle.compare(&VirtualBuffer::from_aom_owned(reference));
    drop(consumer);
    drop((directory, assembly, storage, t));
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[test]
fn wide_list_requires_owner_observed_item_count_before_publication() -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let mut directory = t.reserve_directory(2).map_err(|_| ErrorCode::Fault)?;
    let mut assembly = directory
        .reserve_closed_assembly(&t)
        .map_err(|_| ErrorCode::Fault)?;
    let mut storage = t
        .reserve_coverage_storage(8)
        .map_err(|_| ErrorCode::Fault)?;
    let mut consumer = storage.start_linked(&mut t).map_err(|_| ErrorCode::Fault)?;
    let root = key.root.object;
    let mut reference = root_header();
    reference.children.push(
        AomNode::new(1, Role::List).with_children(
            (0..32)
                .map(|i| AomNode::new(2 + i, Role::ListItem).with_text("item"))
                .collect(),
        ),
    );
    let mut pieces = Vec::new();
    let mut next = 1;
    let mut token = root.token;
    split_node(
        &mut pieces,
        reference,
        DocumentNodePosition {
            object: root,
            parent: None,
            ordinal: 0,
        },
        0,
        None,
        1,
        &mut next,
        &mut token,
    )?;
    let mut continuation = ContinuationId::FIRST;
    let mut rejected = false;
    for piece in pieces {
        assert_eq!(
            sink.publish_live_contexts(generation, &[context])?,
            generation
        );
        let list = matches!(&piece, SourcePiece::Enter(_, node) if node.id == 1);
        let page = admit_piece(
            &mut consumer,
            piece,
            Some(DocumentContinuation {
                key,
                id: continuation,
                native_range: None,
            }),
        )?;
        if list {
            assert_eq!(
                assembly.ingest_page(consumer.transaction(), &page),
                Err(Rejection::Unsupported)
            );
            rejected = true;
            break;
        }
        assert_eq!(
            assembly.ingest_page(consumer.transaction(), &page),
            Ok(ClosedPageProgress::NeedPage)
        );
        continuation = continuation.checked_next().ok_or(ErrorCode::Fault)?;
    }
    assert!(rejected);
    assert_eq!(
        consumer.transaction().terminal(),
        Some(DocumentTerminal::Failed(ErrorCode::Unsupported))
    );
    drop(consumer);
    drop((directory, assembly, storage, t));
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[test]
fn tall_table_streams_with_late_header_and_exact_row_refetch() -> Result<(), ErrorCode> {
    use okur_core::linearize::TableColumnContext;
    const ROWS: u64 = 3000;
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
    let table_object = ObjectRef {
        token: root.token.checked_next().ok_or(ErrorCode::Fault)?,
        ..root
    };
    let mut producer = FixtureProducer {
        root,
        next_occurrence: 2,
        token: table_object.token,
        byte_offset: 0,
    };
    let table = AomNode::new(1, Role::Table).with_name("Records");
    let mut reference = root_header();
    let mut full_table = table.clone();
    // Independent test-only oracle for owner observations. No production
    // full tree construction or reuse of request fields as observations.
    let mut id = 2usize;
    for ordinal in 0..ROWS {
        let mut row = node(&mut id, Role::TableRow);
        row.children.push(attribute(
            attribute(
                node(&mut id, Role::TableCell).with_text(format!("Row {ordinal}")),
                "scope",
                "row",
            ),
            "tag",
            "th",
        ));
        let mut cell = node(&mut id, Role::TableCell).with_text(format!("B {ordinal} e\u{301}😀"));
        if ordinal == 5 {
            cell.text = Some("Column B".into());
            cell = attribute(attribute(cell, "scope", "col"), "tag", "th");
        }
        row.children.push(cell);
        if ordinal + 1 != ROWS {
            row.children
                .push(node(&mut id, Role::TableCell).with_text(format!("C {ordinal}")));
        }
        full_table.children.push(row);
    }
    reference.children.push(full_table.clone());
    let full = VirtualBuffer::from_aom_owned(reference);
    let full_grid = full.tables.first().ok_or(ErrorCode::Fault)?;
    let columns = (0..full_grid.cols)
        .map(|col| {
            full_grid
                .cells
                .iter()
                .filter_map(|row| row.get(col))
                .find(|cell| cell.is_col_header)
                .map(|cell| cell.text.clone())
        })
        .collect::<Vec<_>>();
    let mut continuation = ContinuationId::FIRST;
    let mut oracle = Oracle::default();
    let mut resident = VecDeque::new();
    let mut final_proof = None;
    let mut last_range = None;
    let mut last_row = None;
    let mut all_cells = Vec::new();
    for (ordinal, row) in full_table.children.into_iter().enumerate() {
        assert_eq!(
            sink.publish_live_contexts(generation, &[context])?,
            generation
        );
        let first = ordinal == 0;
        let last = ordinal + 1 == ROWS as usize;
        let start = if first { 0 } else { producer.next_occurrence };
        let credit = consumer
            .reserve_page(page_allowance()?, 256 * 1024)
            .map_err(|_| ErrorCode::Fault)?;
        let request = credit.request();
        if last {
            last_row = Some(row.clone());
        }
        let mut payload = Vec::new();
        if first {
            fields(&root_header(), &mut payload);
            fields(&table, &mut payload);
        }
        payload_tree(&row, &mut payload);
        let mut acquired = credit
            .allocate_bytes(payload.len())
            .map_err(|_| ErrorCode::Fault)?;
        acquired.bytes_mut().copy_from_slice(&payload);
        let mut page = acquired
            .allocate_records(32)
            .map_err(|_| ErrorCode::Fault)?;
        page.reserve_aom_headers(8).map_err(|_| ErrorCode::Fault)?;
        producer.byte_offset = 0;
        if first {
            assert!(producer
                .enter(
                    &mut page,
                    root_header(),
                    DocumentNodePosition {
                        object: root,
                        parent: None,
                        ordinal: 0,
                    },
                    0,
                    None,
                    1
                )?
                .is_empty());
            assert!(producer
                .enter(
                    &mut page,
                    table.clone(),
                    DocumentNodePosition {
                        object: table_object,
                        parent: Some(root),
                        ordinal: 0,
                    },
                    1,
                    Some(0),
                    full_grid.rows as u64
                )?
                .is_empty());
            page.attest_wide_table(
                1,
                table_object,
                full_grid.rows as u64,
                TableColumnContext::new(columns.clone())?,
            )
            .map_err(|_| ErrorCode::Fault)?;
        }
        producer.subtree(&mut page, row, table_object, 1, ordinal as u64)?;
        if last {
            page.push(DocumentPageRecord::Leave {
                object: table_object,
                occurrence: 1,
            })
            .map_err(|_| ErrorCode::Fault)?;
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
        assert_eq!(
            assembly.ingest_page(consumer.transaction(), &page),
            Ok(ClosedPageProgress::UnitReady)
        );
        assert!(!assembly.needs_same_page());
        assembly
            .prepare_staged(consumer.transaction(), &mut directory)
            .map_err(|_| ErrorCode::Fault)?;
        if last {
            let proof = consumer.accepted_coverage().map_err(|_| ErrorCode::Fault)?;
            assert!(assembly.coverage(consumer.transaction(), proof).is_err());
            final_proof = Some(proof);
        }
        drop(page);
        match assembly.install(consumer.transaction(), &mut directory) {
            ClosedBlockInstallation::Installed { retired } => drop(retired),
            ClosedBlockInstallation::Retry => {
                let old = resident.pop_front().ok_or(ErrorCode::Fault)?;
                drop(directory.evict(old));
                assert!(directory.forget(old));
                assert!(matches!(
                    assembly.install(consumer.transaction(), &mut directory),
                    ClosedBlockInstallation::Installed { .. }
                ));
            }
            _ => return Err(ErrorCode::Fault),
        }
        let pin = match directory
            .lookup(consumer.transaction(), start)
            .map_err(|_| ErrorCode::Fault)?
        {
            DocumentWindowLookup::Resident(pin) => pin,
            _ => return Err(ErrorCode::Fault),
        };
        let base = pin.closed_position().ok_or(ErrorCode::Fault)?;
        oracle.push(pin.buffer(), base)?;
        let data = pin.table_row().ok_or(ErrorCode::Fault)?;
        assert_eq!(data.caption, full_grid.caption);
        assert_eq!(data.aria_grid, full_grid.aria_grid);
        assert!(pin.buffer().tables.is_empty());
        all_cells.push(
            data.cells
                .iter()
                .cloned()
                .map(|mut cell| {
                    cell.offset += base.utf8 as usize;
                    cell
                })
                .collect::<Vec<_>>(),
        );
        if let Some(closed) = pin.closed_table() {
            assert!(last);
            assert_eq!(closed.start as usize, full_grid.start_offset);
            assert_eq!(closed.end as usize, full_grid.end_offset);
            assert_eq!(closed.end_line as usize, full_grid.end_line);
            oracle.spans.push(BufferSpan {
                start_offset: closed.start as usize,
                end_offset: closed.end as usize,
                node_id: closed.table_id,
                role: Role::Table,
            });
        } else {
            assert!(!last);
        }
        resident.push_back(pin.range());
        if last {
            last_range = Some(pin.range());
        }
        continuation = continuation.checked_next().ok_or(ErrorCode::Fault)?;
    }
    assert_eq!(all_cells, full_grid.cells);
    // The reconstructed full grid is test-only; row windows never pretend
    // to be whole legacy grids.
    oracle.tables.push(full_grid.clone());
    oracle.compare(&full);
    let proof = final_proof.ok_or(ErrorCode::Fault)?;
    let receipt = assembly
        .coverage(consumer.transaction(), proof)
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(receipt.nodes(), 12001);
    assert_eq!(receipt.nodes(), producer.next_occurrence);
    assert_eq!(receipt.position(), oracle.position);
    let range = last_range.ok_or(ErrorCode::Fault)?;
    let desc = directory
        .closed_descriptor(consumer.transaction(), range.logical_start)
        .map_err(|_| ErrorCode::Fault)?
        .ok_or(ErrorCode::Fault)?;
    assert!(matches!(
        directory.closed_table_cell(consumer.transaction(), 1, 1, 1),
        Ok(ClosedTableCellLookup::Unknown { .. })
    ));
    assert!(matches!(
        directory.closed_table_cell(consumer.transaction(), 1, ROWS as usize, 3),
        Ok(ClosedTableCellLookup::MissingCell)
    ));
    assert!(matches!(
        directory.closed_table_cell(consumer.transaction(), 1, ROWS as usize, 2),
        Ok(ClosedTableCellLookup::Resident { cell_index: 1, .. })
    ));
    let original = directory.evict(range).ok_or(ErrorCode::Fault)?;
    assert!(
        matches!(directory.closed_table_cell(consumer.transaction(), 1, ROWS as usize, 2),
        Ok(ClosedTableCellLookup::Demand(known)) if known == desc)
    );
    let mut fresh = root_header();
    fresh
        .children
        .push(table.with_children(vec![last_row.ok_or(ErrorCode::Fault)?]));
    let observation = || ClosedRefetchObservation {
        source: key.source,
        before: context.resolved,
        after: context.resolved,
        range,
        sensitivity: Sensitivity::Ordinary,
    };
    let request = directory
        .request_closed_refetch(consumer.transaction(), desc)
        .map_err(|_| ErrorCode::Fault)?;
    let credit = directory
        .reserve_closed_refetch(
            consumer.transaction(),
            request,
            page_allowance()?,
            256 * 1024,
        )
        .map_err(|_| ErrorCode::Fault)?;
    let wrong = TableColumnContext::new(vec![None, Some("Column X".into()), None])?;
    assert!(matches!(
        credit.finish_table(observation(), fresh.clone(), wrong),
        Err(Rejection::Stale)
    ));
    assert!(directory.abandon_closed_refetch(request));
    let request = directory
        .request_closed_refetch(consumer.transaction(), desc)
        .map_err(|_| ErrorCode::Fault)?;
    let credit = directory
        .reserve_closed_refetch(
            consumer.transaction(),
            request,
            page_allowance()?,
            256 * 1024,
        )
        .map_err(|_| ErrorCode::Fault)?;
    let mut work = credit.stage_table(
        observation(),
        Permission::Granted,
        fresh,
        TableColumnContext::new(columns)?,
    );
    work.prepare().map_err(|_| ErrorCode::Fault)?;
    let charge = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    let held = sink.live.write().map_err(|_| ErrorCode::Fault)?;
    assert!(matches!(work.try_finish(), Err(Rejection::WouldBlock)));
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        charge
    );
    drop(held);
    let pending = work.try_finish().map_err(|_| ErrorCode::Fault)?;
    assert!(matches!(
        directory.install_closed_refetch(consumer.transaction(), pending),
        ClosedRefetchInstallation::Installed
    ));
    let restored = match directory.closed_table_cell(consumer.transaction(), 1, ROWS as usize, 2) {
        Ok(ClosedTableCellLookup::Resident { segment, .. }) => segment,
        _ => return Err(ErrorCode::Fault),
    };
    assert_eq!(
        original.table_row().ok_or(ErrorCode::Fault)?.cells,
        restored.table_row().ok_or(ErrorCode::Fault)?.cells
    );
    assert_eq!(original.closed_table(), restored.closed_table());
    let (_, high) = sink.document_cache_usage().ok_or(ErrorCode::Fault)?;
    assert!(high <= DOCUMENT_CACHE_BYTES);
    drop((original, restored, consumer));
    assert!(t.cancellation().cancel());
    drop((directory, assembly, storage, t));
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    eprintln!(
        "tall table: {} nodes, {} windows, {} B charged peak",
        receipt.nodes(),
        ROWS,
        high
    );
    Ok(())
}

#[test]
fn wide_region_split_closing_record_and_following_block() -> Result<(), ErrorCode> {
    const ITEMS: u64 = 64;
    let (sink, _rx, context, generation) = fixture()?;
    let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let mut directory = t.reserve_directory(2).map_err(|_| ErrorCode::Fault)?;
    let mut assembly = directory
        .reserve_closed_assembly(&t)
        .map_err(|_| ErrorCode::Fault)?;
    let mut storage = t
        .reserve_coverage_storage(8)
        .map_err(|_| ErrorCode::Fault)?;
    let mut consumer = storage.start_linked(&mut t).map_err(|_| ErrorCode::Fault)?;
    let root = key.root.object;
    let mut reference = root_header();
    reference
        .children
        .push(AomNode::new(1, Role::Paragraph).with_text("Before"));
    let list = AomNode::new(
        2,
        Role::Landmark {
            landmark_type: "main".into(),
        },
    )
    .with_children(
        (0..ITEMS)
            .map(|i| {
                AomNode::new(3 + i as usize, Role::Paragraph).with_text(format!("e\u{301}😀 {i}"))
            })
            .collect(),
    );
    reference.children.push(list);
    reference
        .children
        .push(AomNode::new(100, Role::Paragraph).with_text("After"));
    let mut pieces = Vec::new();
    let mut next = 1;
    let mut token = root.token;
    split_node(
        &mut pieces,
        reference.clone(),
        DocumentNodePosition {
            object: root,
            parent: None,
            ordinal: 0,
        },
        0,
        None,
        3,
        &mut next,
        &mut token,
    )?;
    let count = pieces.len();
    let mut continuation = ContinuationId::FIRST;
    let mut oracle = Oracle::default();
    let mut resident = VecDeque::new();
    let mut start = 0u64;
    let mut installed = 0;
    let mut closed_range = None;
    let mut landmarks = Vec::new();
    for (index, piece) in pieces.into_iter().enumerate() {
        assert_eq!(
            sink.publish_live_contexts(generation, &[context])?,
            generation
        );
        let last = index + 1 == count;
        let final_item_leave =
            matches!(&piece, SourcePiece::Leave { occurrence, .. } if *occurrence == ITEMS + 2);
        let list_leave = matches!(&piece, SourcePiece::Leave { occurrence: 2, .. });
        let page = admit_piece(
            &mut consumer,
            piece,
            (!last).then_some(DocumentContinuation {
                key,
                id: continuation,
                native_range: None,
            }),
        )?;
        let progress = assembly
            .ingest_page(consumer.transaction(), &page)
            .map_err(|_| ErrorCode::Fault)?;
        if final_item_leave {
            assert_eq!(progress, ClosedPageProgress::NeedPage);
        }
        if list_leave {
            assert_eq!(progress, ClosedPageProgress::UnitReady);
        }
        drop(page);
        if progress == ClosedPageProgress::UnitReady {
            assembly
                .prepare_staged(consumer.transaction(), &mut directory)
                .map_err(|_| ErrorCode::Fault)?;
            match assembly.install(consumer.transaction(), &mut directory) {
                ClosedBlockInstallation::Installed { retired } => drop(retired),
                ClosedBlockInstallation::Retry => {
                    let old = resident.pop_front().ok_or(ErrorCode::Fault)?;
                    drop(directory.evict(old));
                    assert!(directory.forget(old));
                    assert!(matches!(
                        assembly.install(consumer.transaction(), &mut directory),
                        ClosedBlockInstallation::Installed { .. }
                    ));
                }
                _ => return Err(ErrorCode::Fault),
            }
            let pin = match directory
                .lookup(consumer.transaction(), start)
                .map_err(|_| ErrorCode::Fault)?
            {
                DocumentWindowLookup::Resident(pin) => pin,
                _ => return Err(ErrorCode::Fault),
            };
            oracle.push(pin.buffer(), pin.closed_position().ok_or(ErrorCode::Fault)?)?;
            let base = pin.closed_position().ok_or(ErrorCode::Fault)?;
            landmarks.extend(
                pin.buffer()
                    .landmarks
                    .iter()
                    .map(|off| base.utf8 as usize + off),
            );
            if let Some(closed) = pin.closed_region() {
                closed_range = Some(pin.range());
                assert!(list_leave);
                oracle.spans.push(BufferSpan {
                    start_offset: closed.start as usize,
                    end_offset: closed.end as usize,
                    node_id: closed.region_id,
                    role: Role::Landmark {
                        landmark_type: "main".into(),
                    },
                });
            }
            start = pin.range().logical_end;
            resident.push_back(pin.range());
            installed += 1;
        }
        continuation = continuation.checked_next().ok_or(ErrorCode::Fault)?;
    }
    assert_eq!(installed, ITEMS + 2);
    let proof = consumer.accepted_coverage().map_err(|_| ErrorCode::Fault)?;
    assert_eq!(
        assembly
            .coverage(consumer.transaction(), proof)
            .map_err(|_| ErrorCode::Fault)?
            .nodes(),
        next
    );
    let range = closed_range.ok_or(ErrorCode::Fault)?;
    let desc = directory
        .closed_descriptor(consumer.transaction(), range.logical_start)
        .map_err(|_| ErrorCode::Fault)?
        .ok_or(ErrorCode::Fault)?;
    let original = directory.evict(range).ok_or(ErrorCode::Fault)?;
    let mut fresh = root_header();
    let mut region = reference.children.get(1).ok_or(ErrorCode::Fault)?.clone();
    let final_child = region.children.pop().ok_or(ErrorCode::Fault)?;
    region.children = vec![final_child];
    fresh.children.push(region);
    let request = directory
        .request_closed_refetch(consumer.transaction(), desc)
        .map_err(|_| ErrorCode::Fault)?;
    let credit = directory
        .reserve_closed_refetch(
            consumer.transaction(),
            request,
            page_allowance()?,
            64 * 1024,
        )
        .map_err(|_| ErrorCode::Fault)?;
    let pending = credit
        .finish(
            ClosedRefetchObservation {
                source: key.source,
                before: context.resolved,
                after: context.resolved,
                range,
                sensitivity: Sensitivity::Ordinary,
            },
            fresh,
        )
        .map_err(|_| ErrorCode::Fault)?;
    assert!(matches!(
        directory.install_closed_refetch(consumer.transaction(), pending),
        ClosedRefetchInstallation::Installed
    ));
    let restored = match directory
        .lookup(consumer.transaction(), range.logical_start)
        .map_err(|_| ErrorCode::Fault)?
    {
        DocumentWindowLookup::Resident(pin) => pin,
        _ => return Err(ErrorCode::Fault),
    };
    assert_eq!(restored.buffer().lines, original.buffer().lines);
    assert_eq!(restored.closed_region(), original.closed_region());
    drop((original, restored));
    let full = VirtualBuffer::from_aom_owned(reference);
    assert_eq!(landmarks, full.landmarks);
    oracle.compare(&full);
    drop(consumer);
    drop((directory, assembly, storage, t));
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

// Real accepted W3 pages and resident pins, the actual W1 commitment
// fixture and actual W2 TtsManager owner. Only native playback evidence
// is controlled; this is not a physical-device claim.
#[test]
fn combined_window_reading_refetch_progress_and_retirement() -> Result<(), String> {
    use crate::command_admission::tests::{commit_reading, reading_fixture, rearm};
    use crate::speech::output_port::{
        CallbackDisposition, NativeProgress, NativeTerminal, Route, WindowReadingStep,
    };
    use crate::speech::{SilentSynthesizers, TtsManager};
    use crate::synthesizer::{TtsEngine, TtsError, VoiceInfo};
    use okur_core::settings::{Punctuation, SayAllUnit, Synthesizer, TextProcessing};
    use std::borrow::Borrow;
    use std::sync::{Arc, Mutex};

    struct RecordingEngine(Arc<Mutex<Option<(String, u64)>>>);
    impl TtsEngine for RecordingEngine {
        fn name(&self) -> &str {
            "Combined W3 recording fixture"
        }
        fn speak(&mut self, _: &str, _: bool) -> Result<(), TtsError> {
            Err(TtsError::Unsupported("expected marked speech".into()))
        }
        fn speak_marked(&mut self, text: &str, mark: u64, _: i32, _: bool) -> Result<(), TtsError> {
            *self
                .0
                .lock()
                .map_err(|_| TtsError::InitFailed("fixture".into()))? =
                Some((text.to_owned(), mark));
            Ok(())
        }
        fn follows_marks(&self) -> bool {
            true
        }
        fn stop(&mut self) -> Result<(), TtsError> {
            Ok(())
        }
        fn pause(&mut self) -> Result<(), TtsError> {
            Ok(())
        }
        fn resume(&mut self) -> Result<(), TtsError> {
            Ok(())
        }
        fn set_rate(&mut self, _: i32) -> Result<(), TtsError> {
            Ok(())
        }
        fn get_rate(&self) -> i32 {
            0
        }
        fn set_volume(&mut self, _: u16) -> Result<(), TtsError> {
            Ok(())
        }
        fn get_volume(&self) -> u16 {
            100
        }
        fn is_speaking(&self) -> bool {
            false
        }
        fn get_voices(&self) -> Vec<VoiceInfo> {
            Vec::new()
        }
        fn set_voice(&mut self, _: &str) -> Result<(), TtsError> {
            Ok(())
        }
        fn wait_until_done(&mut self, _: u32) -> Result<(), TtsError> {
            Ok(())
        }
    }

    // Keep the extensive synchronous fixture off the async state
    // machine's stack. Only the small original revocation future is
    // driven by this runtime. No enlarged test-thread stack.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let _entered = runtime.enter();
    // Distinct scenarios share the real W3 pipeline, not a fabricated
    // PublishedDocumentSegment or same-numbered transfer.
    #[derive(Clone, Copy, Eq, PartialEq)]
    enum CancelAt {
        Never,
        Preparation,
        Invocation,
        Progress,
        Fragment,
        FinalFragment,
        PreflightReject,
        SilentRuns,
        AllSilent,
    }
    for (unit, cancel, inside, oversized) in [
        (SayAllUnit::Line, CancelAt::Never, false, false),
        (SayAllUnit::Line, CancelAt::Preparation, false, false),
        (SayAllUnit::Line, CancelAt::Invocation, false, false),
        (SayAllUnit::Line, CancelAt::Progress, false, false),
        (SayAllUnit::Paragraph, CancelAt::Never, false, false),
        (SayAllUnit::Sentence, CancelAt::Never, false, false),
        (SayAllUnit::Sentence, CancelAt::Never, true, false),
        (SayAllUnit::Paragraph, CancelAt::Never, false, true),
        (SayAllUnit::Paragraph, CancelAt::Fragment, false, true),
        (SayAllUnit::Paragraph, CancelAt::FinalFragment, false, true),
        (
            SayAllUnit::Paragraph,
            CancelAt::PreflightReject,
            false,
            true,
        ),
        (SayAllUnit::Sentence, CancelAt::Never, false, true),
        (SayAllUnit::Sentence, CancelAt::FinalFragment, false, true),
        (SayAllUnit::Paragraph, CancelAt::SilentRuns, false, true),
        (SayAllUnit::Paragraph, CancelAt::AllSilent, false, true),
    ] {
        let (mut f, port) = reading_fixture()?;
        let map = |e: ErrorCode| format!("semantic: {e:?}");
        let reject = |e: Rejection| format!("document: {e:?}");
        let generation = f.eligibility.lease.generation;
        let second = SourceId::FIRST.checked_next().ok_or("source")?;
        let (mut transaction, key) = begin(&f.sink, f.context, generation, second).map_err(map)?;
        let mut directory = transaction.reserve_directory(2).map_err(reject)?;
        let mut assembly = directory
            .reserve_closed_assembly(&transaction)
            .map_err(reject)?;
        let mut storage = transaction.reserve_coverage_storage(16).map_err(reject)?;
        let mut consumer = storage.start_linked(&mut transaction).map_err(reject)?;
        let root = key.root.object;
        let fragmented_stage = if unit == SayAllUnit::Sentence {
            64
        } else {
            512
        };
        let reference = root_header().with_children(vec![
            AomNode::new(1, Role::Paragraph).with_text(if oversized && unit == SayAllUnit::Sentence {
                "Alpha beta café gamma delta שלום epsilon zeta eta theta iota kappa lambda. Next.".to_owned()
            } else if cancel == CancelAt::SilentRuns {
                format!("{}{}{}{}{}", "skip ".repeat(25), "alpha new york beta delta ".repeat(8),
                    "skip ".repeat(25), "gamma new YORK beta delta ".repeat(8), "skip ".repeat(25))
            } else if cancel == CancelAt::AllSilent {
                "skip ".repeat(160)
            } else if oversized {
                let mut text = "spacebar café é שלום 😀 getElementById 12345 total! ".repeat(15);
                if cancel == CancelAt::PreflightReject { text.push_str(" late late late"); }
                text
            } else {
                "One. Two. Three שלום😀. The paragraph continues with words. ".repeat(3)
            }),
            AomNode::new(2, Role::Heading { level: 2 }).with_text("Second café é. Final sentence!"),
        ]);
        let mut payload = Vec::new();
        payload_tree(&reference, &mut payload);
        let credit = consumer
            .reserve_page(page_allowance().map_err(map)?, 256 * 1024)
            .map_err(reject)?;
        let request = credit.request();
        let mut acquired = credit.allocate_bytes(payload.len()).map_err(reject)?;
        acquired.bytes_mut().copy_from_slice(&payload);
        let mut page = acquired.allocate_records(96).map_err(reject)?;
        page.reserve_aom_headers(32).map_err(reject)?;
        let mut producer = FixtureProducer {
            root,
            next_occurrence: 1,
            token: root.token,
            byte_offset: 0,
        };
        let children = producer
            .enter(
                &mut page,
                reference.clone(),
                DocumentNodePosition {
                    object: root,
                    parent: None,
                    ordinal: 0,
                },
                0,
                None,
                2,
            )
            .map_err(map)?;
        for (ordinal, child) in children.into_iter().enumerate() {
            producer
                .subtree(&mut page, child, root, 0, ordinal as u64)
                .map_err(map)?;
        }
        page.push(DocumentPageRecord::Leave {
            object: root,
            occurrence: 0,
        })
        .map_err(reject)?;
        let header = DocumentPageHeader {
            key,
            sequence: request.sequence,
            requested: request.continuation,
            next: None,
        };
        assert!(matches!(
            consumer.stage(header, page),
            StructuredStage::Ready
        ));
        let page = match consumer.accept_pending() {
            StructuredAdmission::Accepted(page) => page,
            _ => return Err("accepted page".into()),
        };
        let proof = consumer.accepted_coverage().map_err(reject)?;
        for _ in 0..2 {
            assert_eq!(
                assembly.ingest_page(consumer.transaction(), &page),
                Ok(ClosedPageProgress::UnitReady)
            );
            assembly
                .prepare_staged(consumer.transaction(), &mut directory)
                .map_err(reject)?;
            assert!(matches!(
                assembly.install(consumer.transaction(), &mut directory),
                ClosedBlockInstallation::Installed { .. }
            ));
        }
        drop(page);
        let a = directory
            .closed_descriptor(consumer.transaction(), 0)
            .map_err(reject)?
            .ok_or("first window")?;
        let b = directory
            .closed_descriptor(consumer.transaction(), a.anchor.range.logical_end)
            .map_err(reject)?
            .ok_or("second window")?;
        let coverage = assembly
            .coverage(consumer.transaction(), proof)
            .map_err(reject)?;
        let end = assembly
            .confirm_provider_end(
                consumer.transaction(),
                proof,
                ClosedProviderEndObservation {
                    source: key.source,
                    before: f.context.resolved,
                    after: f.context.resolved,
                    permission: Permission::Granted,
                    sensitivity: Sensitivity::Ordinary,
                    final_sequence: header.sequence,
                    observed_nodes: coverage.nodes(),
                    observed_utf8_bytes: payload.len() as u64,
                    root_exhausted: true,
                },
            )
            .map_err(reject)?;
        let work = commit_reading(&mut f)?;
        let original = work.output_origin();
        let session = port.start_reading(&original, key.root, root).map_err(map)?;
        let mut reader = port
            .bind_document_reading(&session, consumer.transaction())
            .map_err(map)?;
        work.finish(crate::command_admission::TerminalOutcome::Completed)
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(
            port.submit_reading(&session, "not a resident unit", &[]),
            Err(ErrorCode::Unsupported)
        );
        let mut skip = 0;
        let mut cursor = if inside {
            let ClosedLineLookup::Resident {
                segment,
                local_line,
            } = reader
                .line(
                    &port,
                    &session,
                    consumer.transaction(),
                    &directory,
                    a.start.lines,
                )
                .map_err(map)?
            else {
                return Err("resident start".into());
            };
            let buffer = segment.buffer();
            let invalid = buffer.text.find('😀').ok_or("emoji")? + 1;
            assert!(matches!(
                reader.initial_cursor_at_resident_offset(
                    &port,
                    &session,
                    consumer.transaction(),
                    &directory,
                    a.start.lines,
                    a.start.utf8 + invalid as u64,
                    unit,
                ),
                Err(ErrorCode::InvalidBoundary)
            ));
            let mut selected = None;
            for index in local_line..buffer.lines.len() {
                let mut pieces = buffer.bounded_sentence_pieces(index, 16384).map_err(map)?;
                let first = pieces.next();
                if let Some((offset, _)) = pieces.next() {
                    selected = Some((index, offset));
                    skip += usize::from(first.is_some());
                    break;
                }
                skip += usize::from(first.is_some());
            }
            let (selected_line, offset) = selected.ok_or("multi-sentence line")?;
            let inside_offset = offset + 1;
            assert!(buffer.text.is_char_boundary(inside_offset));
            let cursor = reader
                .initial_cursor_at_resident_offset(
                    &port,
                    &session,
                    consumer.transaction(),
                    &directory,
                    a.start.lines + selected_line as u64,
                    a.start.utf8 + inside_offset as u64,
                    unit,
                )
                .map_err(map)?;
            assert_eq!(cursor.offset, inside_offset);
            cursor
        } else if oversized {
            let ClosedLineLookup::Resident { segment, .. } = reader
                .line(
                    &port,
                    &session,
                    consumer.transaction(),
                    &directory,
                    a.start.lines,
                )
                .map_err(map)?
            else {
                return Err("resident oversized source".into());
            };
            let legacy = okur_core::VirtualCursor::new(segment.buffer().clone());
            let units = legacy.say_all_units(unit).ok_or("legacy mode")?;
            let (index, (offset, _)) = units
                .iter()
                .enumerate()
                .find(|(_, (_, text))| text.len() > fragmented_stage)
                .ok_or_else(|| {
                    format!(
                        "no oversized resident paragraph: lengths {:?}",
                        units.iter().map(|(_, text)| text.len()).collect::<Vec<_>>()
                    )
                })?;
            let local = segment
                .buffer()
                .lines
                .partition_point(|line| line.start_offset <= *offset)
                .checked_sub(1)
                .ok_or("original line")?;
            skip = index;
            reader
                .initial_cursor_at_resident_offset(
                    &port,
                    &session,
                    consumer.transaction(),
                    &directory,
                    a.start.lines + local as u64,
                    a.start.utf8 + *offset as u64 + 1,
                    unit,
                )
                .map_err(map)?
        } else {
            reader
                .initial_cursor_for_unit(
                    &port,
                    &session,
                    consumer.transaction(),
                    &directory,
                    a.start.lines,
                    unit,
                )
                .map_err(map)?
        };
        let old_revocation = reader.revoked();
        assert!(!reader
            .at_verified_end(&port, &session, consumer.transaction(), &directory, &end)
            .map_err(map)?);
        let route = Route {
            backend_revision: 1,
            settings_revision: 1,
        };
        let calls = Arc::new(Mutex::new(None));
        let mut manager = TtsManager::with_engine(
            Arc::new(SilentSynthesizers),
            Box::new(RecordingEngine(calls.clone())),
            Synthesizer::Auto,
        );
        let dictionary = if cancel == CancelAt::PreflightReject {
            vec![okur_core::dictionary::DictionaryEntry::new(
                "late",
                "X".repeat(300),
            )]
        } else if matches!(cancel, CancelAt::SilentRuns | CancelAt::AllSilent) {
            vec![
                okur_core::dictionary::DictionaryEntry::new("skip", ""),
                okur_core::dictionary::DictionaryEntry::new("new york", "NY"),
            ]
        } else if oversized && unit == SayAllUnit::Paragraph {
            vec![okur_core::dictionary::DictionaryEntry::new(
                "café", "coffee",
            )]
        } else {
            Vec::new()
        };
        if !dictionary.is_empty() {
            okur_core::speech::SpeechOutput::set_dictionary(&mut manager, &dictionary);
        }
        // Independent owned-buffer legacy oracle is permitted in the
        // synthetic test only. Production uses the exact resident Arc.
        let mut expected_units = Vec::new();
        for descriptor in [a, b] {
            let ClosedLineLookup::Resident { segment, .. } = reader
                .line(
                    &port,
                    &session,
                    consumer.transaction(),
                    &directory,
                    descriptor.start.lines,
                )
                .map_err(map)?
            else {
                return Err("oracle resident".into());
            };
            let mut legacy = okur_core::VirtualCursor::new(segment.buffer().clone());
            let units = if unit == SayAllUnit::Line {
                legacy
                    .buffer
                    .lines
                    .iter()
                    .map(|l| (l.start_offset, l.speech.clone()))
                    .collect()
            } else {
                legacy.say_all_units(unit).ok_or("legacy reading mode")?
            };
            for (offset, speech) in units {
                let local = legacy
                    .buffer
                    .lines
                    .partition_point(|l| l.start_offset <= offset)
                    .saturating_sub(1);
                match unit {
                    SayAllUnit::Line => legacy.move_to_line(local),
                    _ => legacy.move_to(offset),
                }
                expected_units.push((
                    descriptor.start.lines + local as u64,
                    offset,
                    legacy.current_node_id,
                    speech,
                ));
            }
        }
        if unit == SayAllUnit::Paragraph {
            assert!(
                (expected_units.len() as u64) < coverage.position().lines,
                "fixture needs a wrapped paragraph"
            );
        }
        if unit == SayAllUnit::Sentence {
            assert!(
                expected_units
                    .windows(2)
                    .any(|pair| matches!(pair, [a,b] if a.0 == b.0)),
                "fixture needs multiple sentences on one line"
            );
        }
        // The resident first window stays pinned while the next window
        // is evicted; real refetch must restore the original descriptor.
        drop(directory.evict(b.anchor.range));
        let mut refetched = false;
        let mut last_mark = 0;
        for (unit_index, (ordinal, expected_offset, expected_node, expected_speech)) in
            expected_units.into_iter().skip(skip).enumerate()
        {
            if ordinal == b.start.lines && !refetched {
                refetched = true;
                let demand = match reader
                    .prepare_next_line(
                        &port,
                        &session,
                        consumer.transaction(),
                        &directory,
                        &cursor,
                        &manager,
                        route,
                        512,
                    )
                    .map_err(map)?
                {
                    WindowReadingStep::Demand(demand) => demand,
                    _ => return Err("exact refetch demand".into()),
                };
                assert_eq!(demand, b);
                assert!(matches!(
                    reader.request_refetch(
                        &port,
                        &session,
                        consumer.transaction(),
                        &mut directory,
                        a,
                    ),
                    Err(ErrorCode::Stale)
                ));
                let req = reader
                    .request_refetch(
                        &port,
                        &session,
                        consumer.transaction(),
                        &mut directory,
                        demand,
                    )
                    .map_err(map)?;
                let credit = directory
                    .reserve_closed_refetch(
                        consumer.transaction(),
                        req,
                        page_allowance().map_err(map)?,
                        64 * 1024,
                    )
                    .map_err(reject)?;
                let node = reference.children.get(1).ok_or("second node")?.clone();
                let pending = credit
                    .finish(
                        ClosedRefetchObservation {
                            source: key.source,
                            before: f.context.resolved,
                            after: f.context.resolved,
                            range: b.anchor.range,
                            sensitivity: Sensitivity::Ordinary,
                        },
                        root_header().with_children(vec![node]),
                    )
                    .map_err(reject)?;
                assert!(matches!(
                    directory.install_closed_refetch(consumer.transaction(), pending),
                    ClosedRefetchInstallation::Installed
                ));
            }
            let pin = match reader
                .line(&port, &session, consumer.transaction(), &directory, ordinal)
                .map_err(map)?
            {
                ClosedLineLookup::Resident { segment, .. } => segment,
                _ => return Err("resident expected".into()),
            };
            let before = (cursor.offset, cursor.current_node_id);
            let before_buffer: &VirtualBuffer = cursor.buffer.borrow();
            let before_ptr = std::ptr::from_ref(before_buffer);
            if oversized && unit_index == 0 {
                assert!(expected_speech.len() > fragmented_stage);
                assert_ne!(before.0, expected_offset);
                let expected = okur_core::pronounce::spoken_in(
                    &expected_speech,
                    Punctuation::default(),
                    TextProcessing::default(),
                    &dictionary,
                );
                if matches!(cancel, CancelAt::SilentRuns | CancelAt::AllSilent) {
                    let plan = okur_core::pronounce::WholeUnitPlan::new(
                        &expected_speech,
                        TextProcessing::default(),
                        &dictionary,
                        fragmented_stage,
                    )
                    .map_err(map)?;
                    let mut offset = 0;
                    let mut kinds = Vec::new();
                    while let Some((range, next)) =
                        plan.next(&expected_speech, offset).map_err(map)?
                    {
                        let part = expected_speech.get(range).ok_or("fragment range")?;
                        kinds.push(
                            okur_core::pronounce::spoken_bounded(
                                part,
                                Punctuation::default(),
                                TextProcessing::default(),
                                &dictionary,
                                fragmented_stage,
                            )
                            .map_err(map)?
                            .is_empty(),
                        );
                        offset = next;
                    }
                    if cancel == CancelAt::SilentRuns {
                        assert_eq!(kinds.first(), Some(&true));
                        assert_eq!(kinds.last(), Some(&true));
                        assert!(kinds
                            .windows(3)
                            .any(|p| p == [false, true, true] || p == [false, true, false]));
                        assert!(expected.contains("NY"));
                    } else {
                        assert!(kinds.iter().all(|silent| *silent));
                        assert!(expected.is_empty());
                    }
                }
                let mut rendered = String::new();
                let mut fragments = 0;
                loop {
                    let job = match reader
                        .prepare_next_line(
                            &port,
                            &session,
                            consumer.transaction(),
                            &directory,
                            &cursor,
                            &manager,
                            route,
                            fragmented_stage,
                        )
                        .map_err(map)?
                    {
                        WindowReadingStep::Ready(job) => job,
                        _ => return Err("whole unit lost its resident pin".into()),
                    };
                    if matches!(cancel, CancelAt::PreflightReject | CancelAt::AllSilent) {
                        let error = if cancel == CancelAt::AllSilent {
                            ErrorCode::Partial
                        } else {
                            ErrorCode::InvalidBudget
                        };
                        assert_eq!(job.run(), Err(error));
                        assert_eq!(port.accounting().map_err(map)?.charged_bytes, 0);
                        assert!(port.take_dispatch().map_err(map)?.is_none());
                        assert!(calls.lock().map_err(|_| "calls")?.is_none());
                        assert_eq!((cursor.offset, cursor.current_node_id), before);
                        assert!(consumer.transaction().cancellation().cancel());
                        break;
                    }
                    let tag = job.run().map_err(map)?;
                    let ready = port.take_dispatch().map_err(map)?.ok_or("dispatch")?;
                    assert_eq!(ready.tag(), tag);
                    let mut native = port.begin_native_call(&ready).map_err(map)?;
                    manager
                        .invoke_fenced_speech(&port, route, &mut native)
                        .map_err(map)?;
                    let said = calls
                        .lock()
                        .map_err(|_| "calls")?
                        .take()
                        .ok_or("native call")?;
                    assert_eq!(said.1, tag.id());
                    if fragments != 0 {
                        rendered.push(' ');
                    }
                    rendered.push_str(&said.0);
                    assert!(expected.starts_with(&rendered));
                    fragments += 1;
                    let mut started = native
                        .retain_progress(NativeProgress::Started)
                        .map_err(map)?;
                    assert_eq!(
                        started.acknowledge(&port).map_err(map)?,
                        CallbackDisposition::Current
                    );
                    let mark = native.logical_start_mark(tag.id()).ok_or("mark")?;
                    assert!(mark > last_mark);
                    last_mark = mark;
                    let mut progress = native
                        .retain_progress(NativeProgress::Mark(mark))
                        .map_err(map)?;
                    let mut terminal = native.release(NativeTerminal::Completed);
                    assert_eq!(terminal.acknowledge(&port), Err(ErrorCode::Busy));
                    assert_eq!(
                        progress
                            .acknowledge_window_line(
                                &port,
                                &mut reader,
                                &session,
                                consumer.transaction(),
                                &mut cursor,
                            )
                            .map_err(map)?,
                        CallbackDisposition::Current
                    );
                    assert_eq!((cursor.offset, cursor.current_node_id), before);
                    assert_eq!(terminal.acknowledge(&port), Err(ErrorCode::Unsupported));
                    if cancel == CancelAt::Fragment && fragments == 2 {
                        assert!(consumer.transaction().cancellation().cancel());
                        assert_eq!(
                            terminal
                                .acknowledge_window_completion(
                                    &port,
                                    &mut reader,
                                    &session,
                                    consumer.transaction(),
                                    &mut cursor,
                                )
                                .map_err(map)?,
                            CallbackDisposition::StaleRetired
                        );
                        assert_eq!((cursor.offset, cursor.current_node_id), before);
                        break;
                    }
                    f.sink
                        .with_live_write_held(|| {
                            assert_eq!(
                                terminal.acknowledge_window_completion(
                                    &port,
                                    &mut reader,
                                    &session,
                                    consumer.transaction(),
                                    &mut cursor,
                                ),
                                Err(ErrorCode::Busy)
                            );
                        })
                        .map_err(map)?;
                    assert_eq!((cursor.offset, cursor.current_node_id), before);
                    if cancel == CancelAt::FinalFragment && rendered == expected {
                        let cancellation = consumer.transaction().cancellation();
                        assert_eq!(
                            terminal
                                .acknowledge_window_completion_at_boundary(
                                    &port,
                                    &mut reader,
                                    &session,
                                    consumer.transaction(),
                                    &mut cursor,
                                    || {
                                        assert!(cancellation.cancel());
                                    },
                                )
                                .map_err(map)?,
                            CallbackDisposition::StaleRetired
                        );
                        assert_eq!((cursor.offset, cursor.current_node_id), before);
                        assert_eq!(port.accounting().map_err(map)?.charged_bytes, 0);
                        break;
                    }
                    assert_eq!(
                        terminal
                            .acknowledge_window_completion(
                                &port,
                                &mut reader,
                                &session,
                                consumer.transaction(),
                                &mut cursor,
                            )
                            .map_err(map)?,
                        CallbackDisposition::Current
                    );
                    assert_eq!(port.accounting().map_err(map)?.charged_bytes, 0);
                    let anchor = reader
                        .completed_window_anchor(&port, &session, consumer.transaction(), tag)
                        .map_err(map)?;
                    if rendered == expected {
                        let anchor = anchor.ok_or("final mapped original anchor")?;
                        let desc = if ordinal < b.start.lines { a } else { b };
                        assert_eq!(anchor.key, key);
                        assert_eq!(anchor.local_utf8, expected_offset);
                        assert_eq!(anchor.global_utf8, desc.start.utf8 + expected_offset as u64);
                        assert_eq!(anchor.global_line, ordinal);
                        assert_eq!(Some(anchor.original.node_id), expected_node);
                        assert_eq!(
                            (cursor.offset, cursor.current_node_id),
                            (expected_offset, expected_node)
                        );
                        let current: &VirtualBuffer = cursor.buffer.borrow();
                        assert!(std::ptr::eq(current, pin.buffer()));
                        break;
                    }
                    assert_eq!(anchor, None);
                    assert_eq!((cursor.offset, cursor.current_node_id), before);
                    if fragments == 1 {
                        // Same source remains pinned even when evicted
                        // from the directory. No refetch or renewed origin.
                        if unit == SayAllUnit::Paragraph {
                            drop(directory.evict(a.anchor.range));
                        }
                        assert!(matches!(
                            reader.prepare_next_line(
                                &port,
                                &session,
                                consumer.transaction(),
                                &directory,
                                &cursor,
                                &manager,
                                route,
                                fragmented_stage / 2,
                            ),
                            Err(ErrorCode::Stale)
                        ));
                    }
                }
                if matches!(cancel, CancelAt::PreflightReject | CancelAt::AllSilent) {
                    break;
                }
                assert!(fragments > 1);
                if matches!(cancel, CancelAt::Fragment | CancelAt::FinalFragment) {
                    break;
                }
                assert_eq!(rendered, expected);
                continue;
            }
            if unit_index == 0 {
                // An insufficient stage allowance is an explicit refusal,
                // not an empty unit or partial speech. Retry uses the same
                // original source and session without advancing.
                assert!(matches!(
                    reader.prepare_next_line(
                        &port,
                        &session,
                        consumer.transaction(),
                        &directory,
                        &cursor,
                        &manager,
                        route,
                        1,
                    ),
                    Err(ErrorCode::InvalidBudget)
                ));
                assert_eq!(port.accounting().map_err(map)?.charged_bytes, 0);
                assert_eq!((cursor.offset, cursor.current_node_id), before);
                let dropped = match reader
                    .prepare_next_line(
                        &port,
                        &session,
                        consumer.transaction(),
                        &directory,
                        &cursor,
                        &manager,
                        route,
                        512,
                    )
                    .map_err(map)?
                {
                    WindowReadingStep::Ready(job) => job,
                    _ => return Err("prepare".into()),
                };
                drop(dropped);
                assert_eq!(port.accounting().map_err(map)?.charged_bytes, 0);
                assert_eq!((cursor.offset, cursor.current_node_id), before);
            }
            let job = match reader
                .prepare_next_line(
                    &port,
                    &session,
                    consumer.transaction(),
                    &directory,
                    &cursor,
                    &manager,
                    route,
                    512,
                )
                .map_err(map)?
            {
                WindowReadingStep::Ready(job) => job,
                _ => return Err("prepare".into()),
            };
            if cancel == CancelAt::Preparation {
                let held = port.accounting().map_err(map)?;
                assert_eq!((held.rendering, held.committed), (1, 0));
                assert!(consumer.transaction().cancellation().cancel());
                assert_eq!(
                    port.accounting().map_err(map)?.charged_bytes,
                    held.charged_bytes
                );
                assert_eq!(job.run(), Err(ErrorCode::Stale));
                assert_eq!(port.accounting().map_err(map)?.charged_bytes, 0);
                assert!(port.take_dispatch().map_err(map)?.is_none());
                assert!(calls.lock().map_err(|_| "calls")?.is_none());
                assert_eq!((cursor.offset, cursor.current_node_id), before);
                break;
            }
            let tag = job.run().map_err(map)?;
            assert_eq!((cursor.offset, cursor.current_node_id), before);
            let ready = port.take_dispatch().map_err(map)?.ok_or("dispatch")?;
            assert_eq!(ready.tag(), tag);
            let mut native = port.begin_native_call(&ready).map_err(map)?;
            if cancel == CancelAt::Invocation {
                assert!(consumer.transaction().cancellation().cancel());
                assert_eq!(
                    manager.invoke_fenced_speech(&port, route, &mut native),
                    Err(ErrorCode::CancelledBeforeDispatch)
                );
                assert!(calls.lock().map_err(|_| "calls")?.is_none());
                assert_eq!((cursor.offset, cursor.current_node_id), before);
                let mut release = native.release(NativeTerminal::Cancelled);
                assert_eq!(
                    release.acknowledge(&port).map_err(map)?,
                    CallbackDisposition::StaleRetired
                );
                assert_eq!(port.accounting().map_err(map)?.charged_bytes, 0);
                break;
            }
            // Exact real selected manager call; successful return is not
            // progress. The controlled native owner reports actual tags.
            manager
                .invoke_fenced_speech(&port, route, &mut native)
                .map_err(map)?;
            let said = calls
                .lock()
                .map_err(|_| "calls")?
                .take()
                .ok_or("native call")?;
            assert_eq!(said.1, tag.id());
            assert_eq!(said.0, native.text());
            assert_eq!(
                said.0,
                okur_core::pronounce::spoken_in(
                    &expected_speech,
                    Punctuation::default(),
                    TextProcessing::default(),
                    &dictionary
                )
            );
            let mut started = native
                .retain_progress(NativeProgress::Started)
                .map_err(map)?;
            assert_eq!(
                started.acknowledge(&port).map_err(map)?,
                CallbackDisposition::Current
            );
            let mark = native.logical_start_mark(tag.id()).ok_or("mark")?;
            assert!(mark > last_mark);
            last_mark = mark;
            let mut progress = native
                .retain_progress(NativeProgress::Mark(mark))
                .map_err(map)?;
            if unit_index == 0 {
                // Even identical public transfer coordinates in a
                // different runtime cannot consume the original mark.
                let (foreign, _foreign_port) = reading_fixture()?;
                let (foreign_transaction, foreign_key) =
                    begin(&foreign.sink, foreign.context, generation, second).map_err(map)?;
                assert_eq!(foreign_key, key);
                assert_eq!(
                    progress.acknowledge_window_line(
                        &port,
                        &mut reader,
                        &session,
                        &foreign_transaction,
                        &mut cursor,
                    ),
                    Err(ErrorCode::Stale)
                );
                assert_eq!((cursor.offset, cursor.current_node_id), before);
                assert!(port.reading_session_current(&session).map_err(map)?);
                drop(foreign_transaction);
            }
            f.sink
                .with_live_write_held(|| {
                    assert_eq!(
                        progress.acknowledge_window_line(
                            &port,
                            &mut reader,
                            &session,
                            consumer.transaction(),
                            &mut cursor
                        ),
                        Err(ErrorCode::Busy)
                    );
                })
                .map_err(map)?;
            assert_eq!((cursor.offset, cursor.current_node_id), before);
            let mut terminal = native.release(if cancel == CancelAt::Progress {
                NativeTerminal::Cancelled
            } else {
                NativeTerminal::Completed
            });
            assert_eq!(terminal.acknowledge(&port), Err(ErrorCode::Busy));
            if cancel == CancelAt::Progress {
                let cancellation = consumer.transaction().cancellation();
                assert_eq!(
                    progress
                        .acknowledge_window_line_at_boundary(
                            &port,
                            &mut reader,
                            &session,
                            consumer.transaction(),
                            &mut cursor,
                            || {
                                assert!(cancellation.cancel());
                            }
                        )
                        .map_err(map)?,
                    CallbackDisposition::Stale
                );
                assert_eq!((cursor.offset, cursor.current_node_id), before);
                let current: &VirtualBuffer = cursor.buffer.borrow();
                assert_eq!(std::ptr::from_ref(current), before_ptr);
                assert!(port.control().cancellation_requested(tag));
                assert_eq!(
                    terminal.acknowledge(&port).map_err(map)?,
                    CallbackDisposition::StaleRetired
                );
                break;
            }
            assert_eq!(
                progress
                    .acknowledge_window_line(
                        &port,
                        &mut reader,
                        &session,
                        consumer.transaction(),
                        &mut cursor
                    )
                    .map_err(map)?,
                CallbackDisposition::Current
            );
            let current: &VirtualBuffer = cursor.buffer.borrow();
            assert!(std::ptr::eq(current, pin.buffer()));
            assert_eq!(
                (cursor.offset, cursor.current_node_id),
                (expected_offset, expected_node)
            );
            assert_eq!(
                reader
                    .completed_window_anchor(&port, &session, consumer.transaction(), tag)
                    .map_err(map)?,
                None
            );
            assert_eq!(
                terminal
                    .acknowledge_window_completion(
                        &port,
                        &mut reader,
                        &session,
                        consumer.transaction(),
                        &mut cursor,
                    )
                    .map_err(map)?,
                CallbackDisposition::Current
            );
            let anchor = reader
                .completed_window_anchor(&port, &session, consumer.transaction(), tag)
                .map_err(map)?
                .ok_or("ordinary mapped original anchor")?;
            let desc = if ordinal < b.start.lines { a } else { b };
            assert_eq!(anchor.key, key);
            assert_eq!(anchor.local_utf8, expected_offset);
            assert_eq!(anchor.global_utf8, desc.start.utf8 + expected_offset as u64);
            assert_eq!(anchor.global_line, ordinal);
            assert_eq!(Some(anchor.original.node_id), expected_node);
        }
        if !matches!(cancel, CancelAt::Never | CancelAt::SilentRuns) {
            assert!(!port.reading_session_current(&session).map_err(map)?);
            rearm(&mut f)?;
            let work = commit_reading(&mut f)?;
            let replacement = port
                .start_reading(&work.output_origin(), key.root, root)
                .map_err(map)?;
            work.finish(crate::command_admission::TerminalOutcome::Completed)
                .map_err(|e| format!("{e:?}"))?;
            let third = second.checked_next().ok_or("third source")?;
            let (new_transaction, _) = begin(&f.sink, f.context, generation, third).map_err(map)?;
            let new_reader = port
                .bind_document_reading(&replacement, &new_transaction)
                .map_err(map)?;
            assert_eq!(
                runtime.block_on(old_revocation),
                DocumentTerminal::Cancelled
            );
            assert!(port.reading_session_current(&replacement).map_err(map)?);
            drop((new_reader, replacement, new_transaction));
        } else {
            assert!(
                matches!(reader.prepare_next_line(&port, &session, consumer.transaction(),
                &directory, &cursor, &manager, route, 512).map_err(map)?,
                WindowReadingStep::Unknown { line } if line == coverage.position().lines)
            );
            assert!(reader
                .at_verified_end(&port, &session, consumer.transaction(), &directory, &end)
                .map_err(map)?);
            drop(old_revocation);
        }
        drop((reader, cursor, session, end, assembly, directory));
        drop(consumer);
        drop(storage);
        drop(transaction);
        assert_eq!(port.accounting().map_err(map)?.charged_bytes, 0);
        assert_eq!(f.sink.document_cache_usage().ok_or("cache")?.0, 0);
    }
    Ok(())
}

#[test]
fn nested_wide_regions_preserve_actual_cascading_closures_and_recovery() -> Result<(), ErrorCode> {
    qualify_nested_wide_regions(
        Role::Landmark {
            landmark_type: "navigation".into(),
        },
        false,
    )
}

#[test]
fn nested_region_with_wide_list_preserves_original_item_count_and_closures() -> Result<(), ErrorCode>
{
    qualify_nested_wide_regions(Role::List, false)
}

#[test]
fn nested_region_with_tall_table_preserves_headers_and_cell_lookup() -> Result<(), ErrorCode> {
    qualify_nested_wide_regions(Role::Table, false)
}

#[test]
fn narrow_attested_region_path_streams_oversized_table_subtree() -> Result<(), ErrorCode> {
    qualify_nested_wide_regions(Role::Table, true)
}

fn qualify_nested_wide_regions(role: Role, narrow: bool) -> Result<(), ErrorCode> {
    let rows = if narrow { 20usize } else { 1024 };
    let last_id = 1000 + rows - 1;
    let late_id = 1000 + rows / 2;
    use okur_core::linearize::TableColumnContext;
    let with_list = role == Role::List;
    let with_table = role == Role::Table;
    let columns = || TableColumnContext::new(vec![None, Some("Late column".into())]);
    let (sink, _rx, context, generation) = fixture()?;
    let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let mut directory = t.reserve_directory(3).map_err(|_| ErrorCode::Fault)?;
    let mut assembly = directory
        .reserve_closed_assembly(&t)
        .map_err(|_| ErrorCode::Fault)?;
    let mut storage = t
        .reserve_coverage_storage(8)
        .map_err(|_| ErrorCode::Fault)?;
    let mut consumer = storage.start_linked(&mut t).map_err(|_| ErrorCode::Fault)?;
    let root = key.root.object;
    let outer = || {
        AomNode::new(
            2,
            Role::Landmark {
                landmark_type: "main".into(),
            },
        )
    };
    let middle = || AomNode::new(200, Role::BlockQuote);
    let inner = || {
        let node = AomNode::new(300, role.clone());
        if with_table {
            node.with_name("Records")
        } else {
            node
        }
    };
    let paragraph =
        |id| AomNode::new(id, Role::Paragraph).with_text(format!("Block {id} e\u{301}😀"));
    let leaf = |id| {
        if with_list {
            AomNode::new(id, Role::ListItem).with_text(format!("Item {id} e\u{301}😀"))
        } else if with_table {
            let a = attribute(
                attribute(
                    AomNode::new(10000 + id * 2, Role::TableCell).with_text(format!("Row {id}")),
                    "scope",
                    "row",
                ),
                "tag",
                "th",
            );
            let b = AomNode::new(10001 + id * 2, Role::TableCell).with_text(if id == late_id {
                "Late column".into()
            } else {
                format!("Data {id}")
            });
            let b = if id == late_id {
                attribute(attribute(b, "scope", "col"), "tag", "th")
            } else {
                b
            };
            AomNode::new(id, Role::TableRow).with_children(vec![a, b])
        } else {
            paragraph(id)
        }
    };
    let mut early = AomNode::new(3, Role::BlockQuote);
    early.children = (10..42).map(paragraph).collect();
    let mut final_inner = inner();
    final_inner.children = (1000..1000 + rows).map(leaf).collect();
    let mut final_middle = middle();
    if !narrow {
        final_middle.children = (201..233).map(paragraph).collect();
    }
    final_middle.children.push(final_inner);
    let mut region = outer();
    region.children.push(early);
    if !narrow {
        region.children.extend((50..81).map(paragraph));
    }
    region.children.push(final_middle);
    let mut reference = root_header();
    reference
        .children
        .push(AomNode::new(1, Role::Paragraph).with_text("Before"));
    reference.children.push(region);
    reference
        .children
        .push(AomNode::new(3000, Role::Paragraph).with_text("After"));
    let mut pieces = Vec::new();
    let mut next = 1;
    let mut token = root.token;
    split_node(
        &mut pieces,
        reference.clone(),
        DocumentNodePosition {
            object: root,
            parent: None,
            ordinal: 0,
        },
        0,
        None,
        3,
        &mut next,
        &mut token,
    )?;
    let count = pieces.len();
    let mut continuation = ContinuationId::FIRST;
    let mut oracle = Oracle::default();
    let mut landmarks = Vec::new();
    let mut list_items = Vec::new();
    let mut closures = Vec::new();
    let mut table_cells = Vec::new();
    let mut closed_table = None;
    let mut resident = VecDeque::new();
    let mut start = 0;
    let mut final_range = None;
    let mut triple_close = false;
    for (index, piece) in pieces.into_iter().enumerate() {
        assert_eq!(
            sink.publish_live_contexts(generation, &[context])?,
            generation
        );
        let items = match &piece {
            SourcePiece::Enter(enter, node) if with_list && node.id == 300 => enter.known_children,
            _ => None,
        };
        let table = match &piece {
            SourcePiece::Enter(enter, node) if with_table && node.id == 300 => {
                Some((enter.known_children.ok_or(ErrorCode::Fault)?, columns()?))
            }
            _ => None,
        };
        let region_children = match &piece {
            SourcePiece::Enter(enter, node) if narrow && matches!(node.id, 2 | 200) => {
                enter.known_children
            }
            _ => None,
        };
        let page = admit_piece_with_container(
            &mut consumer,
            piece,
            (index + 1 != count).then_some(DocumentContinuation {
                key,
                id: continuation,
                native_range: None,
            }),
            items,
            table,
            region_children,
        )?;
        let progress = assembly
            .ingest_page(consumer.transaction(), &page)
            .map_err(|_| ErrorCode::Fault)?;
        drop(page);
        if progress == ClosedPageProgress::UnitReady {
            assembly
                .prepare_staged(consumer.transaction(), &mut directory)
                .map_err(|_| ErrorCode::Fault)?;
            match assembly.install(consumer.transaction(), &mut directory) {
                ClosedBlockInstallation::Installed { retired } => drop(retired),
                ClosedBlockInstallation::Retry => {
                    let old = resident.pop_front().ok_or(ErrorCode::Fault)?;
                    drop(directory.evict(old));
                    assert!(directory.forget(old));
                    assert!(matches!(
                        assembly.install(consumer.transaction(), &mut directory),
                        ClosedBlockInstallation::Installed { .. }
                    ));
                }
                _ => return Err(ErrorCode::Fault),
            }
            let pin = match directory
                .lookup(consumer.transaction(), start)
                .map_err(|_| ErrorCode::Fault)?
            {
                DocumentWindowLookup::Resident(pin) => pin,
                _ => return Err(ErrorCode::Fault),
            };
            let base = pin.closed_position().ok_or(ErrorCode::Fault)?;
            let before_spans = oracle.spans.len();
            oracle.push(pin.buffer(), base)?;
            landmarks.extend(
                pin.buffer()
                    .landmarks
                    .iter()
                    .map(|off| base.utf8 as usize + off),
            );
            list_items.extend(
                pin.buffer()
                    .list_items
                    .iter()
                    .map(|off| base.utf8 as usize + off),
            );
            if let Some(row) = pin.table_row() {
                assert_eq!(row.table_id, 300);
                assert_eq!(row.caption.as_deref(), Some("Records"));
                table_cells.push(
                    row.cells
                        .iter()
                        .cloned()
                        .map(|mut cell| {
                            cell.offset += base.utf8 as usize;
                            cell
                        })
                        .collect::<Vec<_>>(),
                );
                assert!(pin.buffer().tables.is_empty());
            }
            if let Some(closed) = pin.closed_table() {
                closed_table = Some(closed);
            }
            if let Some(path) = pin.closed_region_path() {
                let closed_count = path.iter().flatten().count();
                if closed_count == 3 {
                    triple_close = true;
                    final_range = Some(pin.range());
                }
                for closed in path.iter().rev().flatten() {
                    closures.push((closed.start as usize, closed.end_line as usize));
                }
                oracle.spans.truncate(before_spans);
                pin.visit_region_window_spans(|span| {
                    oracle.spans.push(BufferSpan {
                        node_id: span.node_id,
                        role: span.role.clone(),
                        start_offset: span.start as usize,
                        end_offset: span.end as usize,
                    })
                })
                .map_err(|_| ErrorCode::Fault)?;
            } else if pin.closed_region().is_some() {
                oracle.spans.truncate(before_spans);
                pin.visit_region_window_spans(|span| {
                    oracle.spans.push(BufferSpan {
                        node_id: span.node_id,
                        role: span.role.clone(),
                        start_offset: span.start as usize,
                        end_offset: span.end as usize,
                    })
                })
                .map_err(|_| ErrorCode::Fault)?;
            }
            start = pin.range().logical_end;
            resident.push_back(pin.range());
        }
        continuation = continuation.checked_next().ok_or(ErrorCode::Fault)?;
    }
    assert!(triple_close);
    assert_eq!(closures.len(), 4);
    let proof = consumer.accepted_coverage().map_err(|_| ErrorCode::Fault)?;
    let coverage = assembly
        .coverage(consumer.transaction(), proof)
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(coverage.nodes(), next);
    assert_eq!(coverage.position(), oracle.position);
    let range = final_range.ok_or(ErrorCode::Fault)?;
    let desc = directory
        .closed_descriptor(consumer.transaction(), range.logical_start)
        .map_err(|_| ErrorCode::Fault)?
        .ok_or(ErrorCode::Fault)?;
    if with_table {
        assert!(matches!(
            directory.closed_table_cell(consumer.transaction(), 300, rows, 2),
            Ok(ClosedTableCellLookup::Resident { cell_index: 1, .. })
        ));
    }
    let original = directory.evict(range).ok_or(ErrorCode::Fault)?;
    if with_table {
        assert!(
            matches!(directory.closed_table_cell(consumer.transaction(),300,rows,2),Ok(ClosedTableCellLookup::Demand(known)) if known==desc)
        );
    }
    let fresh = || {
        root_header().with_children(vec![outer().with_children(vec![
            middle().with_children(vec![inner().with_children(vec![leaf(last_id)])])
        ])])
    };
    let observation = || ClosedRefetchObservation {
        source: key.source,
        before: context.resolved,
        after: context.resolved,
        range,
        sensitivity: Sensitivity::Ordinary,
    };
    let request = directory
        .request_closed_refetch(consumer.transaction(), desc)
        .map_err(|_| ErrorCode::Fault)?;
    let credit = directory
        .reserve_closed_refetch(
            consumer.transaction(),
            request,
            page_allowance()?,
            64 * 1024,
        )
        .map_err(|_| ErrorCode::Fault)?;
    let mut work = if with_table {
        credit.stage_table(observation(), Permission::Granted, fresh(), columns()?)
    } else {
        credit.stage(observation(), Permission::Granted, fresh())
    };
    work.prepare().map_err(|_| ErrorCode::Fault)?;
    let held = sink.live.write().map_err(|_| ErrorCode::Fault)?;
    assert!(matches!(work.try_finish(), Err(Rejection::WouldBlock)));
    drop(held);
    let pending = work.try_finish().map_err(|_| ErrorCode::Fault)?;
    assert!(matches!(
        directory.install_closed_refetch(consumer.transaction(), pending),
        ClosedRefetchInstallation::Installed
    ));
    let restored = match directory
        .lookup(consumer.transaction(), range.logical_start)
        .map_err(|_| ErrorCode::Fault)?
    {
        DocumentWindowLookup::Resident(pin) => pin,
        _ => return Err(ErrorCode::Fault),
    };
    assert_eq!(restored.buffer().lines, original.buffer().lines);
    assert_eq!(restored.closed_region_path(), original.closed_region_path());
    if with_table {
        assert_eq!(
            restored.table_row().ok_or(ErrorCode::Fault)?.cells,
            original.table_row().ok_or(ErrorCode::Fault)?.cells
        );
        assert_eq!(restored.closed_table(), original.closed_table());
        assert!(matches!(
            directory.closed_table_cell(consumer.transaction(), 300, rows, 2),
            Ok(ClosedTableCellLookup::Resident { cell_index: 1, .. })
        ));
    }
    drop((original, restored));
    // Original epoch retirement while the raw native result is retained,
    // before any render; no current authority or second acquisition.
    drop(directory.evict(range));
    let request = directory
        .request_closed_refetch(consumer.transaction(), desc)
        .map_err(|_| ErrorCode::Fault)?;
    let credit = directory
        .reserve_closed_refetch(
            consumer.transaction(),
            request,
            page_allowance()?,
            64 * 1024,
        )
        .map_err(|_| ErrorCode::Fault)?;
    let mut raw = if with_table {
        credit.stage_table(observation(), Permission::Granted, fresh(), columns()?)
    } else {
        credit.stage(observation(), Permission::Granted, fresh())
    };
    let charge = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    let held = sink.live.write().map_err(|_| ErrorCode::Fault)?;
    assert!(matches!(raw.prepare(), Err(Rejection::WouldBlock)));
    sink.document_epoch().advance();
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        charge
    );
    assert!(matches!(raw.try_finish(), Err(Rejection::Stale)));
    assert!(raw.request().is_none());
    drop(held);
    assert!(directory.abandon_closed_refetch(request));
    assert_eq!(ingress(&sink)?.1, 0);
    let (_, high) = sink.document_cache_usage().ok_or(ErrorCode::Fault)?;
    assert!(high <= DOCUMENT_CACHE_BYTES);
    drop((raw, work, consumer));
    drop((directory, assembly, storage, t));
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    let full = VirtualBuffer::from_aom_owned(reference);
    assert_eq!(landmarks, full.landmarks);
    assert_eq!(list_items, full.list_items);
    assert_eq!(closures, full.bounded);
    if with_table {
        let grid = full.tables.first().ok_or(ErrorCode::Fault)?;
        let closed = closed_table.ok_or(ErrorCode::Fault)?;
        assert_eq!(table_cells, grid.cells);
        assert_eq!(
            (
                closed.start as usize,
                closed.end as usize,
                closed.end_line as usize
            ),
            (grid.start_offset, grid.end_offset, grid.end_line)
        );
        oracle.tables.push(grid.clone());
    }
    oracle.compare(&full);
    eprintln!("nested region fixture: {next} nodes, {high} bytes peak charged");
    Ok(())
}

mod committed_reading;
