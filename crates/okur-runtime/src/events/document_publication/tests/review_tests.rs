use super::*;
use okur_core::{AomNode, Role, VirtualBuffer};

fn window(key: DocumentTransferKey, start: u64, end: u64) -> DocumentWindowAnchor {
    DocumentWindowAnchor {
        range: DocumentSegmentRange {
            first: key.root.object,
            logical_start: start,
            logical_end: end,
        },
        continuation: (start != 0).then_some(DocumentContinuation {
            key,
            id: ContinuationId::FIRST,
            native_range: None,
        }),
    }
}

fn built(
    directory: &mut DocumentDirectory,
    t: &DocumentTransaction,
    request: DocumentWindowRequest,
) -> Result<RequestedDocumentSegment, ErrorCode> {
    let build = directory
        .reserve_build(t, request, 256 * 1024, 256 * 1024)
        .map_err(|_| ErrorCode::Fault)?;
    let node = AomNode::new(0, Role::Document).with_children(vec![AomNode::new(
        1,
        Role::Heading { level: 1 },
    )
    .with_text("fixture window")]);
    let buffer = VirtualBuffer::from_aom_owned(node);
    buffer.prepare_segment_indices();
    build.finish(buffer).map_err(|_| ErrorCode::Fault)
}

#[test]
fn directory_demand_supersedes_old_build_and_refetch_preserves_anchor() -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let (t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let mut directory = t.reserve_directory(2).map_err(|_| ErrorCode::Fault)?;
    let a = window(key, 0, 10);
    let b = window(key, 10, 20);
    let prefetch = directory
        .request(&t, a, DocumentWindowPriority::Prefetch)
        .map_err(|_| ErrorCode::Fault)?;
    let old = built(&mut directory, &t, prefetch)?;
    let demand = directory
        .request(&t, a, DocumentWindowPriority::Demand)
        .map_err(|_| ErrorCode::Fault)?;
    let next = built(&mut directory, &t, demand)?;
    assert!(matches!(
        directory.install(&t, next),
        DirectoryInstallation::Installed { .. }
    ));
    assert!(matches!(
        directory.install(&t, old),
        DirectoryInstallation::Rejected(Rejection::Stale)
    ));
    let pin = match directory.lookup(&t, 1).map_err(|_| ErrorCode::Fault)? {
        DocumentWindowLookup::Resident(pin) => pin,
        _ => return Err(ErrorCode::Fault),
    };
    drop(directory.evict(a.range));
    assert!(
        matches!(directory.lookup(&t, 1), Ok(DocumentWindowLookup::Refetch(anchor)) if anchor == a)
    );
    let demand = directory
        .request(&t, a, DocumentWindowPriority::Demand)
        .map_err(|_| ErrorCode::Fault)?;
    let prefetch = directory
        .request(&t, b, DocumentWindowPriority::Prefetch)
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(directory.next_request(), Some(demand));
    assert_eq!(
        directory.reserve_build(&t, prefetch, 256 * 1024, 0).err(),
        Some(Rejection::Stale)
    );
    let refetched = built(&mut directory, &t, demand)?;
    assert!(matches!(
        directory.install(&t, refetched),
        DirectoryInstallation::Installed { .. }
    ));
    assert_eq!(directory.next_request(), Some(prefetch));
    let ahead = built(&mut directory, &t, prefetch)?;
    assert!(matches!(
        directory.install(&t, ahead),
        DirectoryInstallation::Installed { .. }
    ));
    let c = window(key, 20, 30);
    let demand = directory
        .request(&t, c, DocumentWindowPriority::Demand)
        .map_err(|_| ErrorCode::Fault)?;
    let next = built(&mut directory, &t, demand)?;
    let next = match directory.install(&t, next) {
        DirectoryInstallation::Retry(pending) => pending,
        _ => return Err(ErrorCode::Fault),
    };
    drop(directory.evict(b.range));
    assert!(directory.forget(b.range));
    assert!(matches!(
        directory.install(&t, next),
        DirectoryInstallation::Installed { .. }
    ));
    assert!(matches!(
        directory.lookup(&t, 15),
        Ok(DocumentWindowLookup::Unknown)
    ));
    assert!(matches!(
        directory.lookup(&t, 25),
        Ok(DocumentWindowLookup::Resident(_))
    ));
    assert!(t.cancellation().cancel());
    assert_eq!(directory.lookup(&t, 1).err(), Some(Rejection::Stale));
    drop(directory);
    drop(t);
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        256 * 1024
    );
    drop(pin);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[tokio::test]
async fn cancellation_and_epoch_wake_all_independent_waiters() -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let (a, _) = begin(&sink, context, generation, SourceId::FIRST)?;
    let second = SourceId::FIRST.checked_next().ok_or(ErrorCode::Fault)?;
    let (b, _) = begin(&sink, context, generation, second)?;
    let ca = a.cancellation();
    let ca2 = ca.clone();
    let cb = b.cancellation();
    // Both cancellation observers are registered before cancellation.
    let (first, second, _) = tokio::join!(ca.revoked(), ca2.revoked(), async {
        tokio::task::yield_now().await;
        assert!(ca.cancel());
    },);
    assert_eq!(first, DocumentTerminal::Cancelled);
    assert_eq!(second, DocumentTerminal::Cancelled);
    assert!(!ca2.cancel());
    assert_eq!(b.terminal(), None);
    let cb2 = cb.clone();
    let (first, second, _) = tokio::join!(cb.revoked(), cb2.revoked(), async {
        tokio::task::yield_now().await;
        sink.document_epoch().advance();
    },);
    assert_eq!(first, DocumentTerminal::Superseded);
    assert_eq!(second, DocumentTerminal::Superseded);
    drop((a, b, ca, ca2, cb, cb2));
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

fn absent_fields() -> DocumentFieldDeclarations {
    DocumentFieldDeclarations {
        name: DocumentFieldPresence::Absent,
        text: DocumentFieldPresence::Absent,
        value: DocumentFieldPresence::Absent,
    }
}

#[test]
fn linked_pages_prove_100001_nodes_and_exact_40mb_only_after_admission() -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let mut storage = t
        .reserve_coverage_storage(4)
        .map_err(|_| ErrorCode::Fault)?;
    let mut consumer = storage.start_linked(&mut t).map_err(|_| ErrorCode::Fault)?;
    let text = "e\u{301}😀 ".repeat(50);
    let units = document_fragment_units(&text, OffsetUnit::Utf16)?;
    let mut token = key.root.object.token;
    let root = key.root.object;
    let mut ordinal = 0u64;
    let mut continuation_id = ContinuationId::FIRST;
    let mut received_bytes = 0u64;
    let mut hash = 0u64;
    let mut final_sequence = Sequence::FIRST;
    while ordinal < 100_000 {
        assert_eq!(
            sink.publish_live_contexts(generation, &[context])?,
            generation
        );
        let count = (100_000u64 - ordinal).min(256) as usize;
        let first = ordinal == 0;
        let final_page = ordinal + count as u64 == 100_000;
        let credit = consumer
            .reserve_page(page_allowance()?, 0)
            .map_err(|_| ErrorCode::Fault)?;
        let request = credit.request();
        let mut acquired = credit
            .allocate_bytes(count * text.len())
            .map_err(|_| ErrorCode::Fault)?;
        for bytes in acquired.bytes_mut().chunks_exact_mut(text.len()) {
            bytes.copy_from_slice(text.as_bytes());
        }
        let mut page = acquired
            .allocate_records(count * 3 + usize::from(first) + usize::from(final_page))
            .map_err(|_| ErrorCode::Fault)?;
        if first {
            page.push(DocumentPageRecord::Enter(DocumentNodeEnter {
                position: DocumentNodePosition {
                    object: root,
                    parent: None,
                    ordinal: 0,
                },
                occurrence: 0,
                parent_occurrence: None,
                known_children: Some(100_000),
                fields: absent_fields(),
            }))
            .map_err(|_| ErrorCode::Fault)?;
        }
        for index in 0..count {
            token = token.checked_next().ok_or(ErrorCode::Fault)?;
            let object = ObjectRef { token, ..root };
            let occurrence = ordinal + 1;
            page.push(DocumentPageRecord::Enter(DocumentNodeEnter {
                position: DocumentNodePosition {
                    object,
                    parent: Some(root),
                    ordinal,
                },
                occurrence,
                parent_occurrence: Some(0),
                known_children: Some(0),
                fields: DocumentFieldDeclarations {
                    text: DocumentFieldPresence::Present,
                    ..absent_fields()
                },
            }))
            .map_err(|_| ErrorCode::Fault)?;
            page.push(DocumentPageRecord::Fragment {
                object,
                occurrence,
                field: DocumentTextField::Text,
                utf8_start: 0,
                coordinate: FragmentCoordinate::Numeric {
                    unit: OffsetUnit::Utf16,
                    start: 0,
                    end: units,
                },
                page_start: index * text.len(),
                page_end: (index + 1) * text.len(),
                last: true,
                native_continuity_attested: false,
            })
            .map_err(|_| ErrorCode::Fault)?;
            page.push(DocumentPageRecord::Leave { object, occurrence })
                .map_err(|_| ErrorCode::Fault)?;
            ordinal += 1;
        }
        if final_page {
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
            next: (!final_page).then_some(DocumentContinuation {
                key,
                id: continuation_id,
                native_range: None,
            }),
        };
        assert!(matches!(
            consumer.stage(header, page),
            StructuredStage::Ready
        ));
        assert_eq!(consumer.accepted_coverage(), Err(Rejection::InvalidChunk));
        if first {
            let held = sink.live.write().map_err(|_| ErrorCode::Fault)?;
            assert!(matches!(
                consumer.accept_pending(),
                StructuredAdmission::Retry
            ));
            drop(held);
            assert_eq!(consumer.accepted_coverage(), Err(Rejection::InvalidChunk));
        }
        let retained = match consumer.accept_pending() {
            StructuredAdmission::Accepted(retained) => retained,
            _ => return Err(ErrorCode::Fault),
        };
        received_bytes += retained.bytes().len() as u64;
        for byte in retained.bytes() {
            hash = hash.wrapping_mul(31).wrapping_add(u64::from(*byte));
        }
        drop(retained);
        final_sequence = request.sequence;
        continuation_id = continuation_id.checked_next().ok_or(ErrorCode::Fault)?;
    }
    let proof = consumer.accepted_coverage().map_err(|_| ErrorCode::Fault)?;
    let mut reference_hash = 0u64;
    for _ in 0..100_000 {
        for byte in text.bytes() {
            reference_hash = reference_hash
                .wrapping_mul(31)
                .wrapping_add(u64::from(byte));
        }
    }
    assert_eq!(hash, reference_hash);
    assert_eq!(proof.final_sequence(), final_sequence);
    assert_eq!(proof.proof().key(), key);
    assert_eq!(proof.proof().nodes(), 100_001);
    assert_eq!(proof.proof().utf8_bytes(), received_bytes);
    assert_eq!(received_bytes, 40_000_000);
    drop(consumer);
    assert_eq!(t.terminal(), None);
    assert!(!t.terminate(DocumentTerminal::Complete));
    drop(storage);
    drop(t);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[test]
fn linked_final_page_rejects_missing_fragment_and_unconsumed_bytes() -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    for (id, extra) in [
        (SourceId::FIRST, false),
        (
            SourceId::FIRST.checked_next().ok_or(ErrorCode::Fault)?,
            true,
        ),
    ] {
        let (mut t, key) = begin(&sink, context, generation, id)?;
        let mut storage = t
            .reserve_coverage_storage(4)
            .map_err(|_| ErrorCode::Fault)?;
        let mut consumer = storage.start_linked(&mut t).map_err(|_| ErrorCode::Fault)?;
        let credit = consumer
            .reserve_page(page_allowance()?, 0)
            .map_err(|_| ErrorCode::Fault)?;
        let mut acquired = credit
            .allocate_bytes(usize::from(extra))
            .map_err(|_| ErrorCode::Fault)?;
        acquired.bytes_mut().fill(b'x');
        let mut page = acquired.allocate_records(2).map_err(|_| ErrorCode::Fault)?;
        let root = key.root.object;
        page.push(DocumentPageRecord::Enter(DocumentNodeEnter {
            position: DocumentNodePosition {
                object: root,
                parent: None,
                ordinal: 0,
            },
            occurrence: 0,
            parent_occurrence: None,
            known_children: Some(0),
            fields: DocumentFieldDeclarations {
                name: if extra {
                    DocumentFieldPresence::Absent
                } else {
                    DocumentFieldPresence::Present
                },
                ..absent_fields()
            },
        }))
        .map_err(|_| ErrorCode::Fault)?;
        if extra {
            page.push(DocumentPageRecord::Leave {
                object: root,
                occurrence: 0,
            })
            .map_err(|_| ErrorCode::Fault)?;
        }
        let header = DocumentPageHeader {
            key,
            sequence: Sequence::FIRST,
            requested: None,
            next: None,
        };
        assert!(matches!(
            consumer.stage(header, page),
            StructuredStage::Rejected(Rejection::InvalidChunk)
        ));
        assert!(consumer.accepted_coverage().is_err());
        drop(consumer);
        assert!(matches!(t.terminal(), Some(DocumentTerminal::Failed(_))));
        assert!(!t.declared_end());
        drop(storage);
        drop(t);
        assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    }
    Ok(())
}

#[test]
fn admitted_records_feed_oversized_plain_field_under_same_cache_ledger() -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let mut storage = t
        .reserve_coverage_storage(4)
        .map_err(|_| ErrorCode::Fault)?;
    let mut consumer = storage.start_linked(&mut t).map_err(|_| ErrorCode::Fault)?;
    let root = key.root.object;
    let mut builder = consumer
        .reserve_plain_field(root, 0, 127)
        .map_err(|_| ErrorCode::Fault)?;
    let text = "😀".repeat(1024);
    let mut id = ContinuationId::FIRST;
    let mut raw_end = 0u64;
    let mut native_end = 0u64;
    let mut normalized_end = 0u64;
    let mut boundaries = 0;
    let mut word_count = 0;
    let mut hash = 0u64;
    let mut reference_hash = 0u64;
    for n in 0..300 {
        assert_eq!(
            sink.publish_live_contexts(generation, &[context])?,
            generation
        );
        let last = n == 299;
        let credit = consumer
            .reserve_page(page_allowance()?, 0)
            .map_err(|_| ErrorCode::Fault)?;
        let request = credit.request();
        let mut acquired = credit
            .allocate_bytes(text.len())
            .map_err(|_| ErrorCode::Fault)?;
        acquired.bytes_mut().copy_from_slice(text.as_bytes());
        let mut page = acquired.allocate_records(3).map_err(|_| ErrorCode::Fault)?;
        if n == 0 {
            page.push(DocumentPageRecord::Enter(DocumentNodeEnter {
                position: DocumentNodePosition {
                    object: root,
                    parent: None,
                    ordinal: 0,
                },
                occurrence: 0,
                parent_occurrence: None,
                known_children: Some(0),
                fields: DocumentFieldDeclarations {
                    text: DocumentFieldPresence::Present,
                    ..absent_fields()
                },
            }))
            .map_err(|_| ErrorCode::Fault)?;
        }
        let fragment_index = usize::from(n == 0);
        let next_native = native_end + document_fragment_units(&text, OffsetUnit::Utf16)?;
        page.push(DocumentPageRecord::Fragment {
            object: root,
            occurrence: 0,
            field: DocumentTextField::Text,
            utf8_start: raw_end,
            coordinate: FragmentCoordinate::Numeric {
                unit: OffsetUnit::Utf16,
                start: native_end,
                end: next_native,
            },
            page_start: 0,
            page_end: text.len(),
            last,
            native_continuity_attested: false,
        })
        .map_err(|_| ErrorCode::Fault)?;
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
                id,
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
        assert_eq!(page.header(), header);
        assert!(!page.records().is_empty());
        assert_eq!(
            page.fragment_at(fragment_index)
                .map_err(|_| ErrorCode::Fault)?
                .0,
            0
        );
        let before = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
        assert!(before >= DOCUMENT_PAGE_BYTES);
        if n == 0 {
            builder
                .prepare_piece(&page, fragment_index)
                .map_err(|_| ErrorCode::Fault)?;
            let held = sink.live.write().map_err(|_| ErrorCode::Fault)?;
            let mut busy_words = 0;
            assert!(matches!(
                builder.take_piece_with_words(&page, fragment_index, |_, _, _| busy_words += 1),
                Err(Rejection::WouldBlock)
            ));
            assert_eq!(busy_words, 0);
            drop(held);
        }
        loop {
            let piece = builder
                .next_piece_with_words(&page, fragment_index, |line, start, end| {
                    assert_eq!((line, start, end), (0, 0, 1_228_800));
                    word_count += 1;
                })
                .map_err(|_| ErrorCode::Fault)?;
            assert_eq!(piece.utf8_start, normalized_end);
            assert_eq!(piece.line_ordinal, 0);
            assert!(piece.text.len() <= 127);
            assert!(piece.text.chars().all(|ch| ch == '😀'));
            normalized_end += piece.text.len() as u64;
            boundaries += usize::from(piece.line_end);
            for byte in piece.text.bytes() {
                hash = hash.wrapping_mul(31).wrapping_add(u64::from(byte));
            }
            if piece.fragment_done {
                assert_eq!(piece.field_done, last);
                break;
            }
        }
        assert!(matches!(
            builder.next_piece(&page, fragment_index),
            Err(Rejection::InvalidChunk)
        ));
        drop(page);
        assert_eq!(
            sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
            before - DOCUMENT_PAGE_BYTES
        );
        for byte in text.bytes() {
            reference_hash = reference_hash
                .wrapping_mul(31)
                .wrapping_add(u64::from(byte));
        }
        raw_end += text.len() as u64;
        native_end = next_native;
        id = id.checked_next().ok_or(ErrorCode::Fault)?;
    }
    assert_eq!(normalized_end, 1_228_800);
    assert_eq!(boundaries, 1);
    assert_eq!(word_count, 1);
    assert_eq!(hash, reference_hash);
    let proof = consumer.accepted_coverage().map_err(|_| ErrorCode::Fault)?;
    assert_eq!(proof.proof().utf8_bytes(), raw_end);
    drop(consumer);
    assert!(t.cancellation().cancel());
    drop(builder);
    drop(storage);
    drop(t);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[test]
fn linked_fragment_wrong_occurrence_never_admits() -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let mut storage = t
        .reserve_coverage_storage(4)
        .map_err(|_| ErrorCode::Fault)?;
    let mut consumer = storage.start_linked(&mut t).map_err(|_| ErrorCode::Fault)?;
    let credit = consumer
        .reserve_page(page_allowance()?, 0)
        .map_err(|_| ErrorCode::Fault)?;
    let mut acquired = credit.allocate_bytes(1).map_err(|_| ErrorCode::Fault)?;
    acquired.bytes_mut().copy_from_slice(b"a");
    let mut page = acquired.allocate_records(3).map_err(|_| ErrorCode::Fault)?;
    let root = key.root.object;
    page.push(DocumentPageRecord::Enter(DocumentNodeEnter {
        position: DocumentNodePosition {
            object: root,
            parent: None,
            ordinal: 0,
        },
        occurrence: 0,
        parent_occurrence: None,
        known_children: Some(0),
        fields: DocumentFieldDeclarations {
            text: DocumentFieldPresence::Present,
            ..absent_fields()
        },
    }))
    .map_err(|_| ErrorCode::Fault)?;
    page.push(DocumentPageRecord::Fragment {
        object: root,
        occurrence: 1,
        field: DocumentTextField::Text,
        utf8_start: 0,
        coordinate: FragmentCoordinate::Numeric {
            unit: OffsetUnit::Utf8Byte,
            start: 0,
            end: 1,
        },
        page_start: 0,
        page_end: 1,
        last: true,
        native_continuity_attested: false,
    })
    .map_err(|_| ErrorCode::Fault)?;
    page.push(DocumentPageRecord::Leave {
        object: root,
        occurrence: 0,
    })
    .map_err(|_| ErrorCode::Fault)?;
    let header = DocumentPageHeader {
        key,
        sequence: Sequence::FIRST,
        requested: None,
        next: None,
    };
    assert!(matches!(
        consumer.stage(header, page),
        StructuredStage::Rejected(Rejection::InvalidChunk)
    ));
    drop(consumer);
    assert!(matches!(t.terminal(), Some(DocumentTerminal::Failed(_))));
    assert!(!t.declared_end());
    drop(storage);
    drop(t);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

mod native_connection;
mod native_traversal;
mod reading_binding;
mod rich_pipeline;

#[test]
fn scratch_sublease_conserves_original_credit_and_last_backing_owner() -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let baseline = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    let scratch = 64 * 1024;
    let mut credit = t
        .reserve_page_with_scratch(page_allowance()?, scratch)
        .map_err(|_| ErrorCode::Fault)?;
    let charged = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    assert_eq!(charged, baseline + DOCUMENT_PAGE_BYTES + scratch);
    let pool = credit.scratch_pool().map_err(|_| ErrorCode::Fault)?;
    assert_eq!(pool.usage().0, 0);
    let (_, usable) = pool.usage();
    assert!(usable < scratch);
    let first = pool.try_reserve(8192).map_err(|_| ErrorCode::Fault)?;
    let clone = first.clone();
    let used = pool.usage().0;
    assert!(used > 8192);
    assert_eq!(first.payload_bytes(), 8192);
    let another = credit.scratch_pool().map_err(|_| ErrorCode::Fault)?;
    assert_eq!(another.usage(), pool.usage());
    assert_eq!(pool.try_reserve(usable).err(), Some(Rejection::WouldBlock));
    drop(first);
    assert_eq!(pool.usage().0, used);
    drop(clone);
    assert_eq!(pool.usage().0, 0);
    let backing = pool.try_reserve(16384).map_err(|_| ErrorCode::Fault)?;
    let backing_clone = backing.clone();
    let mut acquired = credit.allocate_bytes(2).map_err(|_| ErrorCode::Fault)?;
    acquired.bytes_mut().copy_from_slice(b"ok");
    let header = DocumentPageHeader {
        key,
        sequence: Sequence::FIRST,
        requested: None,
        next: Some(DocumentContinuation {
            key,
            id: ContinuationId::FIRST,
            native_range: None,
        }),
    };
    let retained = match t.accept_bytes(&header, 1, acquired) {
        PageAcceptance::Accepted(retained) => retained,
        _ => return Err(ErrorCode::Fault),
    };
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        charged
    );
    assert_eq!(ingress(&sink)?.1, 0);
    assert_eq!(pool.try_reserve(1).err(), Some(Rejection::Stale));
    // Even after the parent accepted, a native backing owner still exists;
    // don't recycle the provider's outstanding-worker registration.
    assert_eq!(
        t.reserve_page(page_allowance()?).err(),
        Some(Rejection::WouldBlock)
    );
    assert!(t.cancellation().cancel());
    assert_eq!(backing.terminal(), Some(DocumentTerminal::Cancelled));
    assert_eq!(backing.validate(), Err(Rejection::Stale));
    drop(retained);
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        baseline + scratch
    );
    drop(t);
    drop(pool);
    drop(another);
    drop(backing);
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        baseline + scratch
    );
    drop(backing_clone);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[test]
fn scratch_pressure_and_revision_retirement_do_not_release_live_backing() -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let (mut t, _) = begin(&sink, context, generation, SourceId::FIRST)?;
    let mut credit = t
        .reserve_page_with_scratch(page_allowance()?, 64 * 1024)
        .map_err(|_| ErrorCode::Fault)?;
    let pool = credit.scratch_pool().map_err(|_| ErrorCode::Fault)?;
    // Concurrent real owners draw from one atomic allowance; the parent
    // reservation is unchanged. No extra global cache charges.
    let charge = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    let leases = std::thread::scope(|scope| {
        let mut workers = Vec::new();
        for _ in 0..16 {
            let pool = pool.clone();
            workers.push(scope.spawn(move || pool.try_reserve(8192)));
        }
        workers
            .into_iter()
            .map(|worker| worker.join().map_err(|_| ErrorCode::Fault))
            .collect::<Result<Vec<_>, _>>()
    })?;
    let accepted = leases.iter().filter(|lease| lease.is_ok()).count();
    assert!(accepted > 0 && accepted < 16);
    assert!(leases
        .iter()
        .filter_map(|lease| lease.as_ref().err())
        .all(|reason| *reason == Rejection::WouldBlock));
    assert!(pool.usage().0 <= pool.usage().1);
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        charge
    );
    sink.document_epoch().advance();
    assert_eq!(pool.try_reserve(1).err(), Some(Rejection::Stale));
    assert!(t.terminate(DocumentTerminal::Superseded));
    drop(credit);
    drop(t);
    drop(pool);
    assert!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0 >= 64 * 1024);
    drop(leases);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[tokio::test]
async fn scratch_parent_release_and_cancellation_wake_without_backing_drain(
) -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let (t, _) = begin(&sink, context, generation, SourceId::FIRST)?;
    let mut credit = t
        .reserve_page_with_scratch(page_allowance()?, 64 * 1024)
        .map_err(|_| ErrorCode::Fault)?;
    let pool = credit.scratch_pool().map_err(|_| ErrorCode::Fault)?;
    let lease = pool.try_reserve(4096).map_err(|_| ErrorCode::Fault)?;
    let other = pool.clone();
    let (first, second, _) = tokio::join!(pool.wait_closed(), other.wait_closed(), async {
        tokio::task::yield_now().await;
        drop(credit);
    },);
    assert_eq!(first, DocumentScratchEnd::ParentReleased);
    assert_eq!(second, DocumentScratchEnd::ParentReleased);
    assert_eq!(lease.validate(), Err(Rejection::Stale));
    assert_eq!(
        t.reserve_page(page_allowance()?).err(),
        Some(Rejection::WouldBlock)
    );
    drop((pool, other, lease));
    let mut credit = t
        .reserve_page_with_scratch(page_allowance()?, 64 * 1024)
        .map_err(|_| ErrorCode::Fault)?;
    let pool = credit.scratch_pool().map_err(|_| ErrorCode::Fault)?;
    let lease = pool.try_reserve(4096).map_err(|_| ErrorCode::Fault)?;
    let other = pool.clone();
    let (first, second, _) = tokio::join!(pool.wait_closed(), other.wait_closed(), async {
        tokio::task::yield_now().await;
        assert!(t.cancellation().cancel());
    },);
    assert_eq!(
        first,
        DocumentScratchEnd::Terminal(DocumentTerminal::Cancelled)
    );
    assert_eq!(
        second,
        DocumentScratchEnd::Terminal(DocumentTerminal::Cancelled)
    );
    assert_eq!(lease.validate(), Err(Rejection::Stale));
    drop((credit, pool, other, t));
    assert!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0 >= 64 * 1024);
    drop(lease);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[test]
fn concurrent_bulk_credit_contention_preserves_critical_service_and_progress(
) -> Result<(), ErrorCode> {
    let (sink, mut rx, context, generation) = fixture()?;
    let mut transactions = Vec::new();
    let mut source = SourceId::FIRST;
    for _ in 0..8 {
        let (t, _) = begin(&sink, context, generation, source)?;
        transactions.push(t);
        source = source.checked_next().ok_or(ErrorCode::Fault)?;
    }
    let allowance = page_allowance()?;
    let mut pending = (0..transactions.len()).collect::<Vec<_>>();
    let mut completed = 0usize;
    // A fixture-level fair caller revisits each unserved transaction.
    // This is not qualification of the actual host demand scheduler.
    for round in 0..8 {
        if pending.is_empty() {
            break;
        }
        assert_eq!(
            sink.publish_live_contexts(generation, &[context])?,
            generation
        );
        if round == 0 {
            for _ in 0..220 {
                assert!(sink.send(AccessibilityEvent::PageChanged));
            }
        }
        let barrier = std::sync::Barrier::new(pending.len());
        let results = std::thread::scope(|scope| {
            let mut handles = Vec::new();
            for index in &pending {
                let t = transactions.get(*index).ok_or(ErrorCode::Fault)?;
                let barrier = &barrier;
                handles.push(scope.spawn(move || {
                    barrier.wait();
                    (*index, t.reserve_page(allowance))
                }));
            }
            handles
                .into_iter()
                .map(|handle| handle.join().map_err(|_| ErrorCode::Fault))
                .collect::<Result<Vec<_>, _>>()
        })?;
        let successes = results.iter().filter(|(_, result)| result.is_ok()).count();
        assert!(successes <= 3);
        let (slots, bytes) = ingress(&sink)?;
        assert!(slots >= 32);
        assert!(bytes <= 3 * DOCUMENT_PAGE_BYTES);
        assert!(sink.send(AccessibilityEvent::PageChanged));
        assert!(!sink.is_closed());
        let mut retry = Vec::new();
        for (index, result) in results {
            match result {
                Ok(credit) => {
                    completed += 1;
                    drop(credit);
                }
                Err(Rejection::WouldBlock) => retry.push(index),
                Err(_) => return Err(ErrorCode::Fault),
            }
        }
        let queued = if round == 0 { 221 } else { 1 };
        for _ in 0..queued {
            assert!(matches!(rx.try_recv(), Ok(AccessibilityEvent::PageChanged)));
        }
        assert_eq!(ingress(&sink)?, (256, 0));
        pending = retry;
    }
    assert_eq!(completed, transactions.len());
    assert!(pending.is_empty());
    drop(transactions);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[test]
fn scratch_close_reserve_race_keeps_won_backing_and_never_reopens() -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let (t, _) = begin(&sink, context, generation, SourceId::FIRST)?;
    for _ in 0..32 {
        assert_eq!(
            sink.publish_live_contexts(generation, &[context])?,
            generation
        );
        let mut credit = t
            .reserve_page_with_scratch(page_allowance()?, 64 * 1024)
            .map_err(|_| ErrorCode::Fault)?;
        let pool = credit.scratch_pool().map_err(|_| ErrorCode::Fault)?;
        let already = pool.try_reserve(4096).map_err(|_| ErrorCode::Fault)?;
        let barrier = std::sync::Barrier::new(2);
        let raced = std::thread::scope(|scope| {
            let handle = scope.spawn(|| {
                barrier.wait();
                pool.try_reserve(4096)
            });
            barrier.wait();
            drop(credit);
            handle.join().map_err(|_| ErrorCode::Fault)
        })?;
        // A reservation that wins before the atomic close can remain owned.
        // Whether the final validation rejects it or it returns a lease is
        // deliberately not forced by scheduling.
        match raced.as_ref() {
            Ok(lease) => assert_eq!(lease.validate(), Err(Rejection::Stale)),
            Err(reason) => assert_eq!(*reason, Rejection::Stale),
        }
        assert_eq!(already.validate(), Err(Rejection::Stale));
        assert_eq!(pool.try_reserve(1).err(), Some(Rejection::Stale));
        assert_eq!(
            t.reserve_page(page_allowance()?).err(),
            Some(Rejection::WouldBlock)
        );
        drop(raced);
        drop(already);
        assert_eq!(pool.usage().0, 0);
        assert_eq!(pool.try_reserve(1).err(), Some(Rejection::Stale));
        drop(pool);
        assert_eq!(ingress(&sink)?.1, 0);
    }
    drop(t);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[test]
fn published_oversized_plain_field_has_exact_ranges_and_owned_retry() -> Result<(), ErrorCode> {
    qualify_published_plain_history(300, 1024, 127, false)
}

#[test]
fn published_plain_field_exceeds_cache_capacity_with_exact_recovery() -> Result<(), ErrorCode> {
    qualify_published_plain_history(640, 16384, 32767, false)
}

#[test]
fn published_plain_field_replays_entire_40mib_unit_twice_from_evicted_checkpoints(
) -> Result<(), ErrorCode> {
    qualify_published_plain_history(640, 16384, 32767, true)
}

fn qualify_published_plain_history(
    pages: usize,
    scalars: usize,
    output_bytes: usize,
    replay: bool,
) -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let mut storage = t
        .reserve_coverage_storage(4)
        .map_err(|_| ErrorCode::Fault)?;
    let mut consumer = storage.start_linked(&mut t).map_err(|_| ErrorCode::Fault)?;
    let root = key.root.object;
    let child = ObjectRef {
        token: root.token.checked_next().ok_or(ErrorCode::Fault)?,
        ..root
    };
    let mut builder = None;
    let mut first_pin: Option<Arc<PublishedPlainPiece>> = None;
    let mut final_pin: Option<Arc<PublishedPlainPiece>> = None;
    let mut ordinal = 0u64;
    let mut raw_published = 0u64;
    let text = "😀".repeat(scalars);
    let alternate = if replay {
        "😁".repeat(scalars)
    } else {
        String::new()
    };
    let metadata_capacity = pages
        .checked_mul(scalars.div_ceil(output_bytes / 4))
        .ok_or(ErrorCode::Fault)?;
    let total = (text.len() as u64)
        .checked_mul(pages as u64)
        .ok_or(ErrorCode::Fault)?;
    let mut id = ContinuationId::FIRST;
    let mut raw_end = 0u64;
    let mut native_end = 0u64;
    let mut normalized_end = 0u64;
    let mut boundaries = 0;
    let mut word_count = 0;
    let mut hash = 0u64;
    let mut reference_hash = 0u64;
    let mut field_end = None;
    for n in 0..pages {
        assert_eq!(
            sink.publish_live_contexts(generation, &[context])?,
            generation
        );
        let last = n + 1 == pages;
        let page_text = if replay && n % 2 == 1 && !last {
            &alternate
        } else {
            &text
        };
        let credit = consumer
            .reserve_page(page_allowance()?, 64 * 1024)
            .map_err(|_| ErrorCode::Fault)?;
        let request = credit.request();
        let mut acquired = credit
            .allocate_bytes(page_text.len())
            .map_err(|_| ErrorCode::Fault)?;
        acquired.bytes_mut().copy_from_slice(page_text.as_bytes());
        let mut page = acquired.allocate_records(4).map_err(|_| ErrorCode::Fault)?;
        if n == 0 {
            page.push(DocumentPageRecord::Enter(DocumentNodeEnter {
                position: DocumentNodePosition {
                    object: root,
                    parent: None,
                    ordinal: 0,
                },
                occurrence: 0,
                parent_occurrence: None,
                known_children: Some(1),
                fields: absent_fields(),
            }))
            .map_err(|_| ErrorCode::Fault)?;
            page.push(DocumentPageRecord::Enter(DocumentNodeEnter {
                position: DocumentNodePosition {
                    object: child,
                    parent: Some(root),
                    ordinal: 0,
                },
                occurrence: 1,
                parent_occurrence: Some(0),
                known_children: Some(0),
                fields: DocumentFieldDeclarations {
                    text: DocumentFieldPresence::Present,
                    ..absent_fields()
                },
            }))
            .map_err(|_| ErrorCode::Fault)?;
            page.reserve_aom_headers(2).map_err(|_| ErrorCode::Fault)?;
            page.push_aom_header(DocumentAomHeader {
                occurrence: 0,
                object: root,
                node: AomNode::new(0, Role::Document),
            })
            .map_err(|_| ErrorCode::Fault)?;
            page.push_aom_header(DocumentAomHeader {
                occurrence: 1,
                object: child,
                node: AomNode::new(1, Role::Paragraph),
            })
            .map_err(|_| ErrorCode::Fault)?;
        }
        let fragment_index = 2 * usize::from(n == 0);
        let next_native = native_end + document_fragment_units(page_text, OffsetUnit::Utf16)?;
        page.push(DocumentPageRecord::Fragment {
            object: child,
            occurrence: 1,
            field: DocumentTextField::Text,
            utf8_start: raw_end,
            coordinate: FragmentCoordinate::Numeric {
                unit: OffsetUnit::Utf16,
                start: native_end,
                end: next_native,
            },
            page_start: 0,
            page_end: page_text.len(),
            last,
            native_continuity_attested: false,
        })
        .map_err(|_| ErrorCode::Fault)?;
        let header = DocumentPageHeader {
            key,
            sequence: request.sequence,
            requested: request.continuation,
            next: Some(DocumentContinuation {
                key,
                id,
                native_range: None,
            }),
        };
        if last {
            field_end = Some(header.sequence);
        }
        assert!(matches!(
            consumer.stage(header, page),
            StructuredStage::Ready
        ));
        let page = match consumer.accept_pending() {
            StructuredAdmission::Accepted(page) => page,
            _ => return Err(ErrorCode::Fault),
        };
        assert_eq!(page.header(), header);
        assert!(!page.records().is_empty());
        assert_eq!(
            page.fragment_at(fragment_index)
                .map_err(|_| ErrorCode::Fault)?
                .0,
            1
        );
        if n == 0 && replay {
            assert!(matches!(
                consumer.reserve_published_plain_field_with_replay_history(
                    &page,
                    1,
                    output_bytes,
                    0,
                    1
                ),
                Err(Rejection::InvalidChunk)
            ));
            assert!(matches!(
                consumer.reserve_published_plain_field_with_replay_history(
                    &page,
                    1,
                    output_bytes,
                    4,
                    16_385
                ),
                Err(Rejection::InvalidChunk)
            ));
            let before = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
            let pressure = CacheBudget::reserve(
                &consumer.transaction().state._lease.0,
                DOCUMENT_CACHE_BYTES - before,
            )
            .map_err(|_| ErrorCode::Fault)?;
            assert!(matches!(
                consumer.reserve_published_plain_field_with_replay_history(
                    &page,
                    1,
                    output_bytes,
                    4,
                    metadata_capacity
                ),
                Err(Rejection::WouldBlock)
            ));
            drop(pressure);
            assert_eq!(
                sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
                before
            );
        }
        if n == 0 {
            builder = Some(
                if replay {
                    consumer.reserve_published_plain_field_with_replay_history(
                        &page,
                        1,
                        output_bytes,
                        4,
                        metadata_capacity,
                    )
                } else {
                    consumer.reserve_published_plain_field_with_history(&page, 1, output_bytes, 4)
                }
                .map_err(|_| ErrorCode::Fault)?,
            );
            assert_eq!(
                consumer
                    .reserve_published_plain_field(&page, 1, output_bytes)
                    .err(),
                Some(Rejection::InvalidChunk)
            );
        }
        if n == 0 {
            assert_eq!(
                consumer.transaction().reserve_directory(2).err(),
                Some(Rejection::InvalidChunk)
            );
        }
        let builder = builder.as_mut().ok_or(ErrorCode::Fault)?;
        let before = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
        if n == 0 {
            builder
                .prepare_piece(&page, fragment_index)
                .map_err(|_| ErrorCode::Fault)?;
            let pressure = CacheBudget::reserve(
                &consumer.transaction().state._lease.0,
                DOCUMENT_CACHE_BYTES - before,
            )
            .map_err(|_| ErrorCode::Fault)?;
            assert_eq!(
                builder.publish_next_piece(&page, fragment_index).err(),
                Some(Rejection::WouldBlock)
            );
            drop(pressure);
            // Hold the existing commit guard, NOT the live read guard:
            // preparation consumes source once, then retains immutable
            // pending storage through an actual commit retry.
            let guard = consumer
                .transaction()
                .state
                .commit
                .lock()
                .map_err(|_| ErrorCode::Fault)?;
            assert_eq!(
                builder.publish_next_piece(&page, fragment_index).err(),
                Some(Rejection::WouldBlock)
            );
            let held = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
            assert!(held > before);
            assert_eq!(
                builder.publish_next_piece(&page, fragment_index).err(),
                Some(Rejection::WouldBlock)
            );
            assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, held);
            assert_eq!(
                builder.published_progress(),
                Some(PlainFieldProgress::default())
            );
            assert_eq!(
                builder.prepare_piece(&page, fragment_index),
                Err(Rejection::WouldBlock)
            );
            drop(guard);
        }
        loop {
            if ordinal >= 4 {
                let forget = ordinal - 3;
                // Leave the first evicted descriptor and the two most
                // recent pieces; history capacity is never expanded.
                assert!(builder.evict_published_piece(forget).is_some());
                if !replay {
                    assert!(builder.forget_published_piece(forget));
                }
            }
            let piece = builder
                .publish_next_piece(&page, fragment_index)
                .map_err(|_| ErrorCode::Fault)?;
            let desc = piece.descriptor();
            assert_eq!(desc.ordinal, ordinal);
            ordinal += 1;
            assert_eq!(piece.key(), key);
            assert_eq!(desc.source_page, header);
            assert_eq!(desc.source_record, fragment_index);
            assert_eq!(desc.raw_start, raw_published);
            assert!(desc.raw_end >= desc.raw_start);
            raw_published = desc.raw_end;
            assert_eq!(desc.utf8_start, normalized_end);
            assert_eq!(desc.line_ordinal, 0);
            assert_eq!(desc.line_start, 0);
            assert!(piece.text().len() <= output_bytes);
            assert!(piece.text().chars().all(|ch| page_text.starts_with(ch)));
            assert_eq!(piece.validate(consumer.transaction()), Ok(()));
            normalized_end += piece.text().len() as u64;
            boundaries += usize::from(desc.line_end);
            for &(start, end) in piece.words() {
                assert_eq!((start, end), (0, total));
                word_count += 1;
            }
            for byte in piece.text().bytes() {
                hash = hash.wrapping_mul(31).wrapping_add(u64::from(byte));
            }
            if first_pin.is_none() {
                first_pin = Some(piece.clone());
                let evicted = builder.evict_published_piece(0).ok_or(ErrorCode::Fault)?;
                assert!(Arc::ptr_eq(&evicted, &piece));
                assert!(
                    matches!(builder.published_byte(consumer.transaction(),0),Ok(PlainHistoryLookup::Demand(desc)) if desc == piece.descriptor())
                );
            }
            if desc.field_done {
                final_pin = Some(piece.clone());
            }
            if desc.fragment_done {
                assert_eq!(desc.field_done, last);
                break;
            }
        }
        assert!(matches!(
            builder.publish_next_piece(&page, fragment_index),
            Err(Rejection::InvalidChunk | Rejection::WouldBlock)
        ));
        drop(page);
        for byte in page_text.bytes() {
            reference_hash = reference_hash
                .wrapping_mul(31)
                .wrapping_add(u64::from(byte));
        }
        raw_end += page_text.len() as u64;
        native_end = next_native;
        id = id.checked_next().ok_or(ErrorCode::Fault)?;
    }
    assert_eq!(normalized_end, total);
    assert_eq!(raw_published, raw_end);
    assert_eq!(boundaries, 1);
    assert_eq!(word_count, 1);
    assert_eq!(hash, reference_hash);
    assert!(!consumer.transaction().declared_end());
    assert!(builder
        .as_ref()
        .ok_or(ErrorCode::Fault)?
        .published_coverage(&consumer)
        .is_err());
    let credit = consumer
        .reserve_page(page_allowance()?, 64 * 1024)
        .map_err(|_| ErrorCode::Fault)?;
    let request = credit.request();
    let mut closing = credit
        .allocate_bytes(0)
        .map_err(|_| ErrorCode::Fault)?
        .allocate_records(2)
        .map_err(|_| ErrorCode::Fault)?;
    closing
        .push(DocumentPageRecord::Leave {
            object: child,
            occurrence: 1,
        })
        .map_err(|_| ErrorCode::Fault)?;
    closing
        .push(DocumentPageRecord::Leave {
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
        consumer.stage(header, closing),
        StructuredStage::Ready
    ));
    let closed = match consumer.accept_pending() {
        StructuredAdmission::Accepted(page) => page,
        _ => return Err(ErrorCode::Fault),
    };
    drop(closed);
    let proof = consumer.accepted_coverage().map_err(|_| ErrorCode::Fault)?;
    assert_eq!(proof.proof().utf8_bytes(), raw_end);
    let coverage = builder
        .as_ref()
        .ok_or(ErrorCode::Fault)?
        .published_coverage(&consumer)
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(coverage.key(), key);
    assert_eq!(coverage.final_sequence(), proof.final_sequence());
    assert_ne!(Some(coverage.final_sequence()), field_end);
    assert_eq!(
        coverage.progress(),
        PlainFieldProgress {
            pieces: ordinal,
            raw_bytes: raw_end,
            normalized_bytes: normalized_end,
            lines: 1,
            words: 1,
            final_sequence: field_end,
        }
    );
    let builder_ref = builder.as_mut().ok_or(ErrorCode::Fault)?;
    let first = first_pin.as_ref().ok_or(ErrorCode::Fault)?;
    let final_piece = final_pin.as_ref().ok_or(ErrorCode::Fault)?;
    if replay {
        assert_eq!(
            builder_ref.plain_history_counts(consumer.transaction()),
            Ok((metadata_capacity, 3))
        );
        let metadata_charge = builder_ref
            .plain_history_metadata_charge(consumer.transaction())
            .map_err(|_| ErrorCode::Fault)?;
        assert!(metadata_charge > 0 && metadata_charge < DOCUMENT_CACHE_BYTES);
        // Original x64 reservation was 944 bytes per checkpoint plus
        // fixed margin. Require a substantial reduction without assuming
        // an identical physical struct layout on every architecture.
        assert!(metadata_charge <= metadata_capacity * 640 + 32);

        eprintln!(
            "replay history: {metadata_capacity} fixed slots, {metadata_charge} bytes reserved"
        );

        assert!(matches!(
            builder_ref.published_piece(consumer.transaction(), 1),
            Ok(PlainHistoryLookup::Demand(_))
        ));
    } else {
        assert!(matches!(
            builder_ref.published_piece(consumer.transaction(), 1),
            Ok(PlainHistoryLookup::Unknown)
        ));
    }
    assert!(
        matches!(builder_ref.published_word(consumer.transaction(),0),Ok(PlainHistoryLookup::Resident(pin)) if Arc::ptr_eq(&pin,final_piece))
    );
    assert!(matches!(
        builder_ref.published_word(consumer.transaction(), 1),
        Ok(PlainHistoryLookup::Unknown)
    ));
    let final_desc = final_piece.descriptor();
    assert!(builder_ref
        .evict_published_piece(final_desc.ordinal)
        .is_some());
    assert!(
        matches!(builder_ref.published_word(consumer.transaction(),0),Ok(PlainHistoryLookup::Demand(desc)) if desc == final_desc)
    );
    // Fresh original-revision native-fixture range, not a consumed
    // sequential token. Restore beginning and final delayed word.
    for original in [first, final_piece] {
        let desc = original.descriptor();
        let mut credit = builder_ref
            .reserve_plain_refetch(consumer.transaction(), desc, page_allowance()?, 64 * 1024)
            .map_err(|_| ErrorCode::Fault)?;
        let request = credit.request();
        let extent = request.fragment();
        let observation = PlainRefetchObservation {
            source: key.source,
            before: context.resolved,
            after: context.resolved,
            permission: Permission::Granted,
            sensitivity: Sensitivity::Ordinary,
            extent,
        };
        {
            let (original_credit, destination) =
                credit.native_destination().map_err(|_| ErrorCode::Fault)?;
            assert_eq!(original_credit.request().key, key);
            assert!(original_credit.request().continuation.is_none());
            destination.copy_from_slice(text.as_bytes());
            // Same-length valid UTF-8 scalar, different original content.
            destination
                .get_mut(..4)
                .ok_or(ErrorCode::Fault)?
                .copy_from_slice("😁".as_bytes());
        }
        credit
            .set_reply_len(text.len())
            .map_err(|_| ErrorCode::Fault)?;
        assert!(matches!(credit.finish(&observation), Err(Rejection::Stale)));
        assert!(matches!(credit.finish(&observation), Err(Rejection::Stale)));
        assert!(builder_ref.abandon_plain_refetch(request));
        drop(credit);
        let mut credit = builder_ref
            .reserve_plain_refetch(consumer.transaction(), desc, page_allowance()?, 64 * 1024)
            .map_err(|_| ErrorCode::Fault)?;

        {
            let (_, destination) = credit.native_destination().map_err(|_| ErrorCode::Fault)?;
            destination.copy_from_slice(text.as_bytes());
        }
        credit
            .set_reply_len(text.len())
            .map_err(|_| ErrorCode::Fault)?;
        let before = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
        let pressure = CacheBudget::reserve(
            &consumer.transaction().state._lease.0,
            DOCUMENT_CACHE_BYTES - before,
        )
        .map_err(|_| ErrorCode::Fault)?;
        assert!(matches!(
            credit.finish(&observation),
            Err(Rejection::WouldBlock)
        ));
        drop(pressure);
        assert_eq!(
            sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
            before
        );
        // The native reply is frozen even before rendering. Preserve both
        // its original charge and the measured rendered piece on late Busy.
        assert!(matches!(credit.native_destination(), Err(Rejection::Stale)));
        credit.prepare(&observation).map_err(|_| ErrorCode::Fault)?;
        let prepared_charge = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
        let guard = sink.live.write().map_err(|_| ErrorCode::Fault)?;
        assert!(matches!(
            credit.finish(&observation),
            Err(Rejection::WouldBlock)
        ));
        assert_eq!(
            sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
            prepared_charge
        );
        assert!(matches!(credit.native_destination(), Err(Rejection::Stale)));
        drop(guard);
        let pending = credit.finish(&observation).map_err(|_| ErrorCode::Fault)?;
        drop(credit);
        let guard = consumer
            .transaction()
            .state
            .commit
            .lock()
            .map_err(|_| ErrorCode::Fault)?;
        assert_eq!(
            builder_ref.install_plain_refetch(consumer.transaction(), &pending),
            Err(Rejection::WouldBlock)
        );
        drop(guard);
        assert_eq!(
            builder_ref.install_plain_refetch(consumer.transaction(), &pending),
            Ok(())
        );
        assert_eq!(
            builder_ref.install_plain_refetch(consumer.transaction(), &pending),
            Err(Rejection::Stale)
        );
        let restored = match builder_ref
            .published_piece(consumer.transaction(), desc.ordinal)
            .map_err(|_| ErrorCode::Fault)?
        {
            PlainHistoryLookup::Resident(pin) => pin,
            _ => return Err(ErrorCode::Fault),
        };
        assert_eq!(restored.descriptor(), desc);
        assert_eq!(restored.text(), original.text());
        assert_eq!(restored.words(), original.words());
        assert_eq!(builder_ref.published_progress(), Some(coverage.progress()));
    }
    if replay {
        use crate::command_admission::CommandAdmission;
        use crate::command_profile::CommandProfile;
        use okur_core::settings::KeyboardSettings;
        let profile = CommandProfile::new(1, 1, KeyboardSettings::default(), Vec::new())
            .map_err(|_| ErrorCode::Fault)?;
        let lane = CommandAdmission::new(sink.clone(), profile).map_err(|_| ErrorCode::Fault)?;
        let binding = consumer
            .transaction()
            .bind_reading(
                &lane,
                DocumentReadingOrigin {
                    root: key.root,
                    scope: key.scope,
                    generation,
                    document_epoch: sink.document_epoch().current(),
                },
            )
            .map_err(|_| ErrorCode::Fault)?;
        // Fixture owner independently maps the original numeric UTF-16
        // range to the actual original page content. Interior pages have
        // distinct content, so a wrong raw range cannot silently pass.
        let source_for = |extent: PlainFragmentExtent| -> Result<&str, ErrorCode> {
            let page = usize::try_from(extent.utf8_start / (text.len() as u64))
                .map_err(|_| ErrorCode::Fault)?;
            assert!(page < pages);
            assert_eq!(extent.object, child);
            assert_eq!(extent.utf8_start, page as u64 * text.len() as u64);
            assert_eq!(extent.utf8_bytes, text.len());
            assert_eq!(extent.last, page + 1 == pages);
            assert_eq!(
                extent.coordinate,
                FragmentCoordinate::Numeric {
                    unit: OffsetUnit::Utf16,
                    start: (page * scalars * 2) as u64,
                    end: ((page + 1) * scalars * 2) as u64,
                }
            );
            Ok(if page % 2 == 1 && page + 1 != pages {
                alternate.as_str()
            } else {
                text.as_str()
            })
        };
        let fetch = |builder: &mut DocumentPlainFieldBuilder,
                     desc: PlainPieceDescriptor|
         -> Result<PendingPlainRefetch, ErrorCode> {
            let mut credit = builder
                .reserve_plain_refetch(consumer.transaction(), desc, page_allowance()?, 64 * 1024)
                .map_err(|_| ErrorCode::Fault)?;
            let extent = credit.request().fragment();
            let original = source_for(extent)?;
            credit
                .native_destination()
                .map_err(|_| ErrorCode::Fault)?
                .1
                .copy_from_slice(original.as_bytes());
            credit
                .set_reply_len(original.len())
                .map_err(|_| ErrorCode::Fault)?;
            credit
                .finish(&PlainRefetchObservation {
                    source: key.source,
                    before: context.resolved,
                    after: context.resolved,
                    permission: Permission::Granted,
                    sensitivity: Sensitivity::Ordinary,
                    extent,
                })
                .map_err(|_| ErrorCode::Fault)
        };
        // Retain the exact pending owner when all resident slots are
        // occupied, then install without reacquisition or rendering.
        assert_eq!(
            builder_ref.plain_history_counts(consumer.transaction()),
            Ok((metadata_capacity, 4))
        );
        let demand = match builder_ref
            .published_piece(consumer.transaction(), 1)
            .map_err(|_| ErrorCode::Fault)?
        {
            PlainHistoryLookup::Demand(desc) => desc,
            _ => return Err(ErrorCode::Fault),
        };
        let pending = fetch(builder_ref, demand)?;
        let charge = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
        assert_eq!(
            builder_ref.install_plain_refetch(consumer.transaction(), &pending),
            Err(Rejection::WouldBlock)
        );
        assert_eq!(
            sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
            charge
        );
        assert!(builder_ref.evict_published_piece(ordinal - 2).is_some());
        builder_ref
            .install_plain_refetch(consumer.transaction(), &pending)
            .map_err(|_| ErrorCode::Fault)?;
        drop(pending);
        for i in 1..ordinal - 1 {
            drop(builder_ref.evict_published_piece(i));
        }
        assert_eq!(
            builder_ref.plain_history_counts(consumer.transaction()),
            Ok((metadata_capacity, 2))
        );
        let mut reader = match binding
            .open_plain_unit(
                &lane,
                consumer.transaction(),
                builder_ref,
                PlainLogicalUnit::Word(0),
            )
            .map_err(|_| ErrorCode::Fault)?
        {
            PlainUnitOpen::Ready(reader) => reader,
            _ => return Err(ErrorCode::Fault),
        };
        assert_eq!((reader.extent().start, reader.extent().end), (0, total));
        let mut acquisitions = 0usize;
        let mut recoveries = 0usize;
        let mut acquisition_bytes = 0usize;
        let mut tested_busy = false;
        let replay_started = std::time::Instant::now();
        let mut first_demand_elapsed = None;
        for pass in 0..2 {
            let mut actual_hash = 0u64;
            let mut actual_bytes = 0u64;
            let mut retained: Option<PlainRefetchCredit> = None;
            loop {
                // The fixture native owner keeps the SAME original
                // live context observed; no revision or generation renewal.
                assert_eq!(
                    sink.publish_live_contexts(generation, &[context])?,
                    generation
                );
                let (start, end) = match binding
                    .plain_input(&lane, consumer.transaction(), builder_ref, &mut reader)
                    .map_err(|_| ErrorCode::Fault)?
                {
                    PlainUnitInput::Demand(desc) => {
                        let demand_started = std::time::Instant::now();
                        let reused = if let Some(credit) = retained.as_mut() {
                            if !tested_busy {
                                let guard = sink.live.write().map_err(|_| ErrorCode::Fault)?;
                                let old_request = credit.request();
                                let old_charge =
                                    sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
                                assert_eq!(
                                    builder_ref.reuse_plain_fragment(
                                        consumer.transaction(),
                                        credit,
                                        desc
                                    ),
                                    Err(Rejection::WouldBlock)
                                );
                                assert_eq!(credit.request(), old_request);
                                assert_eq!(
                                    sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
                                    old_charge
                                );
                                drop(guard);
                                tested_busy = true;
                            }
                            match builder_ref.reuse_plain_fragment(
                                consumer.transaction(),
                                credit,
                                desc,
                            ) {
                                Ok(()) => true,
                                Err(Rejection::Unsupported) => false,
                                _ => return Err(ErrorCode::Fault),
                            }
                        } else {
                            false
                        };
                        if !reused {
                            // The old actual native owner must drain before
                            // another fragment reserves the same worker.
                            drop(retained.take());
                            let mut credit = builder_ref
                                .reserve_plain_refetch(
                                    consumer.transaction(),
                                    desc,
                                    page_allowance()?,
                                    64 * 1024,
                                )
                                .map_err(|_| ErrorCode::Fault)?;
                            let original = source_for(credit.request().fragment())?;
                            credit
                                .native_destination()
                                .map_err(|_| ErrorCode::Fault)?
                                .1
                                .copy_from_slice(original.as_bytes());
                            credit
                                .set_reply_len(original.len())
                                .map_err(|_| ErrorCode::Fault)?;
                            acquisitions += 1;
                            acquisition_bytes += original.len();
                            retained = Some(credit);
                        }
                        let credit = retained.as_mut().ok_or(ErrorCode::Fault)?;
                        assert!(matches!(credit.native_destination(), Err(Rejection::Stale)));
                        let pending = credit
                            .finish_retaining_fragment(&PlainRefetchObservation {
                                source: key.source,
                                before: context.resolved,
                                after: context.resolved,
                                permission: Permission::Granted,
                                sensitivity: Sensitivity::Ordinary,
                                extent: credit.request().fragment(),
                            })
                            .map_err(|_| ErrorCode::Fault)?;
                        builder_ref
                            .install_plain_refetch(consumer.transaction(), &pending)
                            .map_err(|_| ErrorCode::Fault)?;
                        recoveries += 1;
                        if first_demand_elapsed.is_none() {
                            first_demand_elapsed = Some(demand_started.elapsed());
                        }
                        continue;
                    }
                    PlainUnitInput::Slice { text, start, end } => {
                        for byte in text.bytes() {
                            actual_hash =
                                actual_hash.wrapping_mul(31).wrapping_add(u64::from(byte));
                        }
                        actual_bytes += text.len() as u64;
                        (start, end)
                    }
                    PlainUnitInput::Exhausted => break,
                    PlainUnitInput::Unknown { .. } => return Err(ErrorCode::Fault),
                };
                binding
                    .consume_plain_input(&lane, consumer.transaction(), &mut reader, start, end)
                    .map_err(|_| ErrorCode::Fault)?;
                let descriptor = match builder_ref
                    .published_byte(consumer.transaction(), start)
                    .map_err(|_| ErrorCode::Fault)?
                {
                    PlainHistoryLookup::Resident(pin) => pin.descriptor(),
                    _ => return Err(ErrorCode::Fault),
                };
                if descriptor.ordinal != 0 && descriptor.ordinal != ordinal - 1 {
                    assert!(builder_ref
                        .evict_published_piece(descriptor.ordinal)
                        .is_some());
                }
                assert_eq!(
                    builder_ref.plain_history_counts(consumer.transaction()),
                    Ok((metadata_capacity, 2))
                );
            }
            drop(retained);
            assert_eq!(ingress(&sink)?.1, 0);
            assert_eq!(actual_hash, reference_hash);
            assert_eq!(actual_bytes, total);
            assert_eq!(reader.next_offset(), total);
            assert_eq!(builder_ref.published_progress(), Some(coverage.progress()));
            if pass == 0 {
                binding
                    .rewind_plain_unit(&lane, consumer.transaction(), &mut reader)
                    .map_err(|_| ErrorCode::Fault)?;
            }
        }
        assert_eq!(recoveries, 2 * (metadata_capacity - 2));
        assert_eq!(acquisitions, 2 * pages);
        assert_eq!(acquisition_bytes, 2 * pages * text.len());
        assert!(tested_busy);
        assert_eq!(
            binding.rewind_plain_unit(&lane, consumer.transaction(), &mut reader),
            Err(Rejection::InvalidChunk)
        );
        eprintln!("complete two-pass original unit: {total} bytes per pass, {metadata_capacity} checkpoints, {recoveries} demand recoveries, {acquisitions} fragment queries, {acquisition_bytes} acquisition bytes; two resident directory owners between demands");
        eprintln!(
            "controlled replay first recovered content: {:?}; both passes: {:?}",
            first_demand_elapsed,
            replay_started.elapsed()
        );
        drop((reader, binding, lane));
    } else {
        // Closing metadata proves the whole unit, not just the final slice.
        // Unknown intervening history must not advance or fabricate input.
        for unit in [PlainLogicalUnit::Word(0), PlainLogicalUnit::Line(0)] {
            let mut reader = match builder_ref
                .open_logical_unit(consumer.transaction(), unit)
                .map_err(|_| ErrorCode::Fault)?
            {
                PlainUnitOpen::Ready(reader) => reader,
                _ => return Err(ErrorCode::Fault),
            };
            assert_eq!(reader.extent().start, 0);
            assert_eq!(reader.extent().end, total);
            let evicted = builder_ref
                .evict_published_piece(0)
                .ok_or(ErrorCode::Fault)?;
            assert!(
                matches!(reader.input(consumer.transaction(),builder_ref),Ok(PlainUnitInput::Demand(desc)) if desc==evicted.descriptor())
            );
            let mut credit = builder_ref
                .reserve_plain_refetch(
                    consumer.transaction(),
                    evicted.descriptor(),
                    page_allowance()?,
                    64 * 1024,
                )
                .map_err(|_| ErrorCode::Fault)?;
            let extent = credit.request().fragment();
            credit
                .native_destination()
                .map_err(|_| ErrorCode::Fault)?
                .1
                .copy_from_slice(text.as_bytes());
            credit
                .set_reply_len(text.len())
                .map_err(|_| ErrorCode::Fault)?;
            let pending = credit
                .finish(&PlainRefetchObservation {
                    source: key.source,
                    before: context.resolved,
                    after: context.resolved,
                    permission: Permission::Granted,
                    sensitivity: Sensitivity::Ordinary,
                    extent,
                })
                .map_err(|_| ErrorCode::Fault)?;
            drop(credit);
            builder_ref
                .install_plain_refetch(consumer.transaction(), &pending)
                .map_err(|_| ErrorCode::Fault)?;
            let stop = match reader
                .input(consumer.transaction(), builder_ref)
                .map_err(|_| ErrorCode::Fault)?
            {
                PlainUnitInput::Slice {
                    text,
                    start: 0,
                    end,
                } => {
                    assert_eq!(text, first.text());
                    end
                }
                _ => return Err(ErrorCode::Fault),
            };
            assert_eq!(reader.next_offset(), 0);
            assert_eq!(
                reader.consume(consumer.transaction(), 0, stop + 1),
                Err(Rejection::Stale)
            );
            let guard = consumer
                .transaction()
                .state
                .commit
                .lock()
                .map_err(|_| ErrorCode::Fault)?;
            assert_eq!(
                reader.consume(consumer.transaction(), 0, stop),
                Err(Rejection::WouldBlock)
            );
            drop(guard);
            assert!(
                matches!(reader.input(consumer.transaction(),builder_ref),Ok(PlainUnitInput::Slice {start:0,end,..}) if end==stop)
            );
            reader
                .consume(consumer.transaction(), 0, stop)
                .map_err(|_| ErrorCode::Fault)?;
            assert!(
                matches!(reader.input(consumer.transaction(),builder_ref),Ok(PlainUnitInput::Unknown{offset}) if offset==stop)
            );
            assert_eq!(reader.next_offset(), stop);
        }
    }
    // An abandoned/forgotten request cannot reconstruct known coverage.
    assert!(builder_ref.evict_published_piece(0).is_some());
    let mut credit = builder_ref
        .reserve_plain_refetch(
            consumer.transaction(),
            first.descriptor(),
            page_allowance()?,
            64 * 1024,
        )
        .map_err(|_| ErrorCode::Fault)?;
    let request = credit.request();
    credit
        .native_destination()
        .map_err(|_| ErrorCode::Fault)?
        .1
        .copy_from_slice(text.as_bytes());
    credit
        .set_reply_len(text.len())
        .map_err(|_| ErrorCode::Fault)?;
    let pending = credit
        .finish(&PlainRefetchObservation {
            source: key.source,
            before: context.resolved,
            after: context.resolved,
            permission: Permission::Granted,
            sensitivity: Sensitivity::Ordinary,
            extent: request.fragment(),
        })
        .map_err(|_| ErrorCode::Fault)?;
    drop(credit);
    assert!(builder_ref.forget_published_piece(0));
    assert_eq!(
        builder_ref.install_plain_refetch(consumer.transaction(), &pending),
        Err(Rejection::Stale)
    );
    drop(pending);
    assert!(matches!(
        builder_ref.published_byte(consumer.transaction(), 0),
        Ok(PlainHistoryLookup::Unknown)
    ));

    let observation = ClosedProviderEndObservation {
        source: key.source,
        before: context.resolved,
        after: context.resolved,
        permission: Permission::Granted,
        sensitivity: Sensitivity::Ordinary,
        final_sequence: coverage.final_sequence(),
        observed_nodes: 2,
        observed_utf8_bytes: raw_end,
        root_exhausted: true,
    };
    let wrong = ClosedProviderEndObservation {
        final_sequence: field_end.ok_or(ErrorCode::Fault)?,
        ..observation
    };
    assert!(matches!(
        builder_ref.confirm_published_provider_end(&consumer, wrong),
        Err(Rejection::InvalidChunk)
    ));
    let wrong = ClosedProviderEndObservation {
        root_exhausted: false,
        ..observation
    };
    assert!(matches!(
        builder_ref.confirm_published_provider_end(&consumer, wrong),
        Err(Rejection::InvalidChunk)
    ));
    let wrong = ClosedProviderEndObservation {
        sensitivity: Sensitivity::Sensitive,
        ..observation
    };
    assert!(matches!(
        builder_ref.confirm_published_provider_end(&consumer, wrong),
        Err(Rejection::Protected)
    ));
    let guard = consumer
        .transaction()
        .state
        .commit
        .lock()
        .map_err(|_| ErrorCode::Fault)?;
    assert!(matches!(
        builder_ref.confirm_published_provider_end(&consumer, observation),
        Err(Rejection::WouldBlock)
    ));
    drop(guard);
    let end = builder_ref
        .confirm_published_provider_end(&consumer, observation)
        .map_err(|_| ErrorCode::Fault)?;
    assert_eq!(end.coverage(), coverage);
    for (unit, total) in [
        (PlainHistoryUnit::Piece, coverage.progress().pieces),
        (PlainHistoryUnit::Byte, coverage.progress().normalized_bytes),
        (PlainHistoryUnit::LineEnd, coverage.progress().lines),
        (PlainHistoryUnit::Word, coverage.progress().words),
    ] {
        assert!(matches!(
            builder_ref.published_unit_to_end(consumer.transaction(), &end, unit, total),
            Ok(None)
        ));
        assert!(matches!(
            builder_ref.published_unit_to_end(consumer.transaction(), &end, unit, total - 1),
            Ok(Some(PlainHistoryLookup::Resident(_)))
        ));
    }
    assert!(matches!(
        builder_ref.published_unit_to_end(consumer.transaction(), &end, PlainHistoryUnit::Byte, 0),
        Ok(Some(PlainHistoryLookup::Unknown))
    ));

    assert_eq!(end.validate(consumer.transaction()), Ok(()));
    if replay {
        // Independently retire the original transfer while its actual
        // frozen acquisition and prepared adjacent result remain charged.
        // Neither cancellation nor a late Busy may grant another query.
        let first_desc = match builder_ref
            .published_piece(consumer.transaction(), 1)
            .map_err(|_| ErrorCode::Fault)?
        {
            PlainHistoryLookup::Demand(desc) => desc,
            _ => return Err(ErrorCode::Fault),
        };
        let second_desc = match builder_ref
            .published_piece(consumer.transaction(), 2)
            .map_err(|_| ErrorCode::Fault)?
        {
            PlainHistoryLookup::Demand(desc) => desc,
            _ => return Err(ErrorCode::Fault),
        };
        let mut credit = builder_ref
            .reserve_plain_refetch(
                consumer.transaction(),
                first_desc,
                page_allowance()?,
                64 * 1024,
            )
            .map_err(|_| ErrorCode::Fault)?;
        credit
            .native_destination()
            .map_err(|_| ErrorCode::Fault)?
            .1
            .copy_from_slice(text.as_bytes());
        credit
            .set_reply_len(text.len())
            .map_err(|_| ErrorCode::Fault)?;
        let observation = PlainRefetchObservation {
            source: key.source,
            before: context.resolved,
            after: context.resolved,
            permission: Permission::Granted,
            sensitivity: Sensitivity::Ordinary,
            extent: credit.request().fragment(),
        };
        let pending = credit
            .finish_retaining_fragment(&observation)
            .map_err(|_| ErrorCode::Fault)?;
        assert_eq!(
            builder_ref.reuse_plain_fragment(consumer.transaction(), &mut credit, second_desc),
            Err(Rejection::WouldBlock)
        );
        builder_ref
            .install_plain_refetch(consumer.transaction(), &pending)
            .map_err(|_| ErrorCode::Fault)?;
        drop(pending);
        builder_ref
            .reuse_plain_fragment(consumer.transaction(), &mut credit, second_desc)
            .map_err(|_| ErrorCode::Fault)?;
        credit.prepare(&observation).map_err(|_| ErrorCode::Fault)?;
        let request = credit.request();
        let charge = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
        let guard = sink.live.write().map_err(|_| ErrorCode::Fault)?;
        assert!(matches!(
            credit.finish_retaining_fragment(&observation),
            Err(Rejection::WouldBlock)
        ));
        assert_eq!(
            sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
            charge
        );
        assert!(consumer.transaction().cancellation().cancel());
        assert_eq!(
            sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
            charge
        );
        drop(guard);
        assert!(matches!(
            credit.finish_retaining_fragment(&observation),
            Err(Rejection::Stale)
        ));
        assert!(matches!(credit.native_destination(), Err(Rejection::Stale)));
        assert!(builder_ref.abandon_plain_refetch(request));
        drop(credit);
        assert_eq!(ingress(&sink)?.1, 0);
    } else {
        assert!(consumer.transaction().cancellation().cancel());
    }
    drop(consumer);
    let first = first_pin.ok_or(ErrorCode::Fault)?;
    let last = final_pin.ok_or(ErrorCode::Fault)?;
    assert_eq!(first.validate(&t), Err(Rejection::Stale));
    assert_eq!(last.validate(&t), Err(Rejection::Stale));
    assert_eq!(end.validate(&t), Err(Rejection::Stale));
    drop(end);
    assert!(last.descriptor().field_done && last.descriptor().line_end);
    assert_eq!(last.words(), &[(0, total)]);
    let (_, high) = sink.document_cache_usage().ok_or(ErrorCode::Fault)?;
    drop((builder, storage, t));
    assert!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0
            >= first.charged_bytes() + last.charged_bytes()
    );
    drop((first, last));
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    assert!(high <= DOCUMENT_CACHE_BYTES);
    eprintln!("published oversized field: {ordinal} immutable pieces, {normalized_end} bytes, {high} B peak charged");
    Ok(())
}

#[test]
fn plain_unit_reader_delivers_exact_original_word_and_line_without_false_boundary(
) -> Result<(), ErrorCode> {
    use crate::command_admission::CommandAdmission;
    use crate::command_profile::CommandProfile;
    use okur_core::settings::KeyboardSettings;
    let (sink, _rx, context, generation) = fixture()?;
    let profile = CommandProfile::new(1, 1, KeyboardSettings::default(), Vec::new())
        .map_err(|_| ErrorCode::Fault)?;
    let lane = CommandAdmission::new(sink.clone(), profile).map_err(|_| ErrorCode::Fault)?;
    let (mut t, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let binding = t
        .bind_reading(
            &lane,
            DocumentReadingOrigin {
                root: key.root,
                scope: key.scope,
                generation,
                document_epoch: sink.document_epoch().current(),
            },
        )
        .map_err(|_| ErrorCode::Fault)?;
    let mut storage = t
        .reserve_coverage_storage(4)
        .map_err(|_| ErrorCode::Fault)?;
    let mut consumer = storage.start_linked(&mut t).map_err(|_| ErrorCode::Fault)?;
    let root = key.root.object;
    let child = ObjectRef {
        token: root.token.checked_next().ok_or(ErrorCode::Fault)?,
        ..root
    };
    let text = &format!(
        "alpha abcdefgh😀ijkl - 3.5% {} next e\u{301} finish",
        "x".repeat(151)
    );
    let credit = consumer
        .reserve_page(page_allowance()?, 64 * 1024)
        .map_err(|_| ErrorCode::Fault)?;
    let request = credit.request();
    let mut acquired = credit
        .allocate_bytes(text.len())
        .map_err(|_| ErrorCode::Fault)?;
    acquired.bytes_mut().copy_from_slice(text.as_bytes());
    let mut page = acquired.allocate_records(5).map_err(|_| ErrorCode::Fault)?;
    for (object, parent, occurrence, children, fields) in [
        (root, None, 0, 1, absent_fields()),
        (
            child,
            Some(root),
            1,
            0,
            DocumentFieldDeclarations {
                text: DocumentFieldPresence::Present,
                ..absent_fields()
            },
        ),
    ] {
        page.push(DocumentPageRecord::Enter(DocumentNodeEnter {
            position: DocumentNodePosition {
                object,
                parent,
                ordinal: 0,
            },
            occurrence,
            parent_occurrence: parent.map(|_| 0),
            known_children: Some(children),
            fields,
        }))
        .map_err(|_| ErrorCode::Fault)?;
    }
    page.reserve_aom_headers(2).map_err(|_| ErrorCode::Fault)?;
    for (object, occurrence, node) in [
        (root, 0, AomNode::new(0, Role::Document)),
        (child, 1, AomNode::new(1, Role::Paragraph)),
    ] {
        page.push_aom_header(DocumentAomHeader {
            occurrence,
            object,
            node,
        })
        .map_err(|_| ErrorCode::Fault)?;
    }
    page.push(DocumentPageRecord::Fragment {
        object: child,
        occurrence: 1,
        field: DocumentTextField::Text,
        utf8_start: 0,
        coordinate: FragmentCoordinate::Numeric {
            unit: OffsetUnit::Utf16,
            start: 0,
            end: document_fragment_units(text, OffsetUnit::Utf16)?,
        },
        page_start: 0,
        page_end: text.len(),
        last: true,
        native_continuity_attested: false,
    })
    .map_err(|_| ErrorCode::Fault)?;
    page.push(DocumentPageRecord::Leave {
        object: child,
        occurrence: 1,
    })
    .map_err(|_| ErrorCode::Fault)?;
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
    let mut builder = consumer
        .reserve_published_plain_field_with_history(&page, 1, 7, 64)
        .map_err(|_| ErrorCode::Fault)?;
    loop {
        let pin = builder
            .publish_next_piece(&page, 2)
            .map_err(|_| ErrorCode::Fault)?;
        if pin.descriptor().field_done {
            break;
        }
    }
    drop(page);
    let reference = VirtualBuffer::from_aom_owned(
        AomNode::new(0, Role::Document)
            .with_children(vec![AomNode::new(1, Role::Paragraph).with_text(text)]),
    );
    assert!(reference.lines.len() > 1);
    let units = reference
        .lines
        .iter()
        .map(|line| {
            (
                PlainLogicalUnit::Line(line.line_index as u64),
                line.text.as_str(),
                line.start_offset,
                line.end_offset,
                Some(line.line_index),
            )
        })
        .chain(reference.words.iter().map(|w| {
            (
                PlainLogicalUnit::Word(w.word_index as u64),
                w.text.as_str(),
                w.start_offset,
                w.end_offset,
                reference
                    .line_at_offset(w.start_offset)
                    .map(|line| line.line_index),
            )
        }));
    for (unit, expected, global_start, global_end, global_line) in units {
        let global_line = global_line.ok_or(ErrorCode::Fault)?;
        let mut reader = match binding
            .open_plain_unit(&lane, consumer.transaction(), &builder, unit)
            .map_err(|_| ErrorCode::Fault)?
        {
            PlainUnitOpen::Ready(reader) => reader,
            _ => return Err(ErrorCode::Fault),
        };
        let mapping = binding
            .plain_global_unit(&lane, consumer.transaction(), &reader)
            .map_err(|_| ErrorCode::Fault)?;
        assert_eq!(
            (
                mapping.key,
                mapping.object,
                mapping.occurrence,
                mapping.unit
            ),
            (key, child, 1, unit)
        );
        assert_eq!(
            (mapping.start, mapping.end, mapping.line),
            (global_start as u64, global_end as u64, global_line as u64)
        );
        assert_eq!(
            binding.rewind_plain_unit(&lane, consumer.transaction(), &mut reader),
            Err(Rejection::InvalidChunk)
        );
        for pass in 0..2 {
            let mut actual = String::new();
            loop {
                let (start, end) = match binding
                    .plain_input(&lane, consumer.transaction(), &builder, &mut reader)
                    .map_err(|_| ErrorCode::Fault)?
                {
                    PlainUnitInput::Slice { text, start, end } => {
                        actual.push_str(text);
                        (start, end)
                    }
                    PlainUnitInput::Exhausted => break,
                    _ => return Err(ErrorCode::Fault),
                };
                binding
                    .consume_plain_input(&lane, consumer.transaction(), &mut reader, start, end)
                    .map_err(|_| ErrorCode::Fault)?;
            }
            assert_eq!(actual, expected);
            assert_eq!(
                binding.plain_global_unit(&lane, consumer.transaction(), &reader),
                Ok(mapping)
            );
            assert_eq!(reader.next_offset(), reader.extent().end);
            if pass == 0 {
                let guard = consumer
                    .transaction()
                    .state
                    .commit
                    .lock()
                    .map_err(|_| ErrorCode::Fault)?;
                assert_eq!(
                    binding.rewind_plain_unit(&lane, consumer.transaction(), &mut reader),
                    Err(Rejection::WouldBlock)
                );
                assert_eq!(reader.next_offset(), reader.extent().end);
                drop(guard);
                binding
                    .rewind_plain_unit(&lane, consumer.transaction(), &mut reader)
                    .map_err(|_| ErrorCode::Fault)?;
                assert_eq!(reader.next_offset(), reader.extent().start);
            } else {
                assert_eq!(
                    binding.rewind_plain_unit(&lane, consumer.transaction(), &mut reader),
                    Err(Rejection::InvalidChunk)
                );
            }
        }
    }
    let mut reader = match binding
        .open_plain_unit(
            &lane,
            consumer.transaction(),
            &builder,
            PlainLogicalUnit::Line(0),
        )
        .map_err(|_| ErrorCode::Fault)?
    {
        PlainUnitOpen::Ready(reader) => reader,
        _ => return Err(ErrorCode::Fault),
    };
    let end = match reader
        .input(consumer.transaction(), &builder)
        .map_err(|_| ErrorCode::Fault)?
    {
        PlainUnitInput::Slice { start: 0, end, .. } => end,
        _ => return Err(ErrorCode::Fault),
    };
    let removed = builder.evict_published_piece(0).ok_or(ErrorCode::Fault)?;
    assert!(builder.forget_published_piece(0));
    drop(removed);
    assert!(
        matches!(reader.input(consumer.transaction(),&builder),Ok(PlainUnitInput::Slice{start:0,end:again,..}) if again==end)
    );
    let charge = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    assert!(consumer.transaction().cancellation().cancel());
    assert_eq!(
        sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0,
        charge
    );
    assert_eq!(
        reader.consume(consumer.transaction(), 0, end),
        Err(Rejection::Stale)
    );
    assert_eq!(reader.next_offset(), 0);
    assert_eq!(
        binding.plain_global_unit(&lane, consumer.transaction(), &reader),
        Err(Rejection::Stale)
    );
    assert_eq!(
        binding.rewind_plain_unit(&lane, consumer.transaction(), &mut reader),
        Err(Rejection::Stale)
    );

    assert!(matches!(
        reader.input(consumer.transaction(), &builder),
        Err(Rejection::Stale)
    ));
    drop((consumer, builder, binding));
    drop((storage, t));
    assert!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0 > 0);
    drop(reader);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}
