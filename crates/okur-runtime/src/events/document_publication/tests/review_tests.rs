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
