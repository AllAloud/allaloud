use super::*;
use okur_core::semantic_contract::ScopeState;

#[test]
fn ordinary_form_navigation_keeps_original_focus_and_global_offsets() -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    use crate::command_admission::CommandAdmission;
    use crate::command_profile::CommandProfile;
    use okur_core::settings::KeyboardSettings;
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
    let mut directory = t.reserve_directory(4).map_err(|_| ErrorCode::Fault)?;
    let mut assembly = directory
        .reserve_closed_assembly(&t)
        .map_err(|_| ErrorCode::Fault)?;
    let mut storage = t
        .reserve_coverage_storage(8)
        .map_err(|_| ErrorCode::Fault)?;
    let mut consumer = storage.start_linked(&mut t).map_err(|_| ErrorCode::Fault)?;
    let root = key.root.object;
    let mut edit = AomNode::new(4, Role::Edit).with_name("Name");
    edit.value = Some("Example".into());
    let mut check = AomNode::new(5, Role::CheckBox).with_name("Subscribe");
    check.states.checked = Some(true);
    let mut radio = AomNode::new(6, Role::RadioButton).with_name("Standard");
    radio.states.checked = Some(false);
    let mut combo = AomNode::new(7, Role::ComboBox).with_name("Category");
    combo.value = Some("Books".into());
    let mut slider = AomNode::new(8, Role::Slider).with_name("Volume");
    slider.value = Some("50".into());
    let group = attribute(
        AomNode::new(2, Role::Group).with_name("Preferences"),
        "aria_role",
        "group",
    )
    .with_children(vec![
        AomNode::new(3, Role::Paragraph).with_text("Name"),
        edit,
        check,
        radio,
        combo,
        slider,
        AomNode::new(9, Role::Button).with_name("Save"),
    ]);
    let reference = root_header().with_children(vec![
        AomNode::new(1, Role::Heading { level: 1 }).with_text("Account"),
        group.clone(),
        AomNode::new(10, Role::Paragraph).with_text("After"),
    ]);
    let mut oracle = Oracle::default();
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
    let mut start = 0;
    let mut originals = Vec::new();
    for (index, piece) in pieces.into_iter().enumerate() {
        if let SourcePiece::Enter(enter, node) = &piece {
            originals.push((node.id, enter.position.object, enter.occurrence));
        }
        let page = admit_piece(
            &mut consumer,
            piece,
            (index + 1 != count).then_some(DocumentContinuation {
                key,
                id: continuation,
                native_range: None,
            }),
        )?;
        let progress = assembly
            .ingest_page(consumer.transaction(), &page)
            .map_err(|_| ErrorCode::Fault)?;
        drop(page);
        if progress == ClosedPageProgress::UnitReady {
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
        }
        continuation = continuation.checked_next().ok_or(ErrorCode::Fault)?;
    }
    let full = VirtualBuffer::from_aom_owned(reference);
    oracle.compare(&full);
    let first = directory
        .closed_descriptor(consumer.transaction(), 0)
        .map_err(|_| ErrorCode::Fault)?
        .ok_or(ErrorCode::Fault)?;
    for (kind, offsets) in [
        (ClosedStructure::FormControl, &full.form_controls),
        (ClosedStructure::Button, &full.buttons),
        (ClosedStructure::Edit, &full.edits),
        (ClosedStructure::CheckBox, &full.checkboxes),
        (ClosedStructure::RadioButton, &full.radio_buttons),
        (ClosedStructure::ComboBox, &full.comboboxes),
        (ClosedStructure::Slider, &full.sliders),
        (ClosedStructure::TabStop, &full.tab_stops),
    ] {
        assert!(!offsets.is_empty());
        let mut range = first.anchor.range;
        let mut offset = 0;
        for expected in offsets {
            match directory
                .next_closed_structure(consumer.transaction(), range, offset, kind)
                .map_err(|_| ErrorCode::Fault)?
            {
                ClosedStructureLookup::Found {
                    segment,
                    local_offset,
                    global_offset,
                } => {
                    assert_eq!(global_offset, *expected as u64);
                    range = segment.range();
                    offset = local_offset;
                }
                _ => return Err(ErrorCode::Fault),
            }
        }
    }
    let mut anchor = None;
    for (id, object, occurrence) in originals
        .into_iter()
        .filter(|(id, _, _)| (4..=9).contains(id))
    {
        let expected = full.start_of(id).ok_or(ErrorCode::Fault)?;
        let actual = match directory
            .closed_focus_anchor(consumer.transaction(), object, occurrence)
            .map_err(|_| ErrorCode::Fault)?
        {
            ClosedCursorLookup::Resident { anchor, .. } => anchor,
            _ => return Err(ErrorCode::Fault),
        };
        assert_eq!(
            actual.original,
            OriginalDocumentNode {
                node_id: id,
                object,
                occurrence
            }
        );
        assert_eq!(actual.global_utf8, expected as u64);
        assert_eq!(
            actual.global_line,
            full.line_at_offset(expected)
                .ok_or(ErrorCode::Fault)?
                .line_index as u64
        );
        anchor = Some(actual);
    }
    let anchor = anchor.ok_or(ErrorCode::Fault)?;
    let desc = directory
        .closed_descriptor(consumer.transaction(), anchor.original.occurrence)
        .map_err(|_| ErrorCode::Fault)?
        .ok_or(ErrorCode::Fault)?;
    let retained = directory.evict(anchor.range).ok_or(ErrorCode::Fault)?;
    assert_eq!(
        binding.pinned_cursor_anchor(&lane, consumer.transaction(), &retained, anchor.local_utf8),
        Ok(anchor)
    );

    assert!(
        matches!(directory.restore_closed_cursor(consumer.transaction(),anchor),Ok(ClosedCursorLookup::Demand(known)) if known==desc)
    );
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
                range: anchor.range,
                sensitivity: Sensitivity::Ordinary,
            },
            root_header().with_children(vec![group]),
        )
        .map_err(|_| ErrorCode::Fault)?;
    let guard = sink.live.write().map_err(|_| ErrorCode::Fault)?;
    let pending = match directory.install_closed_refetch(consumer.transaction(), pending) {
        ClosedRefetchInstallation::Retry(pending) => pending,
        _ => return Err(ErrorCode::Fault),
    };
    assert!(matches!(
        directory.restore_closed_cursor(consumer.transaction(), anchor),
        Err(Rejection::WouldBlock)
    ));
    assert_eq!(
        binding.pinned_cursor_anchor(&lane, consumer.transaction(), &retained, anchor.local_utf8),
        Err(Rejection::WouldBlock)
    );
    drop(guard);
    assert!(matches!(
        directory.install_closed_refetch(consumer.transaction(), pending),
        ClosedRefetchInstallation::Installed
    ));
    assert!(
        matches!(directory.restore_closed_cursor(consumer.transaction(),anchor),Ok(ClosedCursorLookup::Resident{anchor:actual,..}) if actual==anchor)
    );
    // The live host still has an actual original cursor pin, even if
    // directory metadata has been forgotten. Only that pin can resolve
    // the coordinate. No recovery request or acquisition is needed.
    drop(directory.evict(anchor.range));
    assert!(directory.forget(anchor.range));
    assert!(matches!(
        directory.restore_closed_cursor(consumer.transaction(), anchor),
        Ok(ClosedCursorLookup::Unknown { .. })
    ));
    assert_eq!(
        binding.pinned_cursor_anchor(&lane, consumer.transaction(), &retained, anchor.local_utf8),
        Ok(anchor)
    );
    let old_epoch = sink.document_epoch().current();
    // Real shared lifecycle publication of a changed revision of the
    // SAME root object, rather than an injected epoch increment alone.
    let revision = key.root.revision.checked_next().ok_or(ErrorCode::Fault)?;
    let changed = LiveContext {
        resolved: ScopeState {
            revision: Some(RevisionRef {
                revision,
                ..key.root
            }),
            ..context.resolved
        },
        ..context
    };
    let next_generation = sink.publish_live_contexts(generation, &[changed])?;
    assert!(next_generation > generation);
    assert!(sink.document_epoch().current() > old_epoch);
    assert!(matches!(
        directory.restore_closed_cursor(consumer.transaction(), anchor),
        Err(Rejection::Stale)
    ));
    assert_eq!(
        binding.pinned_cursor_anchor(&lane, consumer.transaction(), &retained, anchor.local_utf8),
        Err(Rejection::Stale)
    );
    let next_source = SourceId::FIRST.checked_next().ok_or(ErrorCode::Fault)?;
    let (replacement, replacement_key) = begin(&sink, changed, next_generation, next_source)?;
    assert_eq!(replacement_key.root.object, key.root.object);
    assert_ne!(replacement_key.root.revision, key.root.revision);
    assert_eq!(
        retained.pinned_cursor_anchor(&replacement, anchor.local_utf8),
        Err(Rejection::Stale)
    );
    drop((replacement, binding, consumer));
    drop((directory, assembly, storage, t));
    assert!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0 > 0);
    drop(retained);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}
