//! Focused portable qualification of the W2 reader's actual original
//! W3 input and manager invocation. No native-device timing claim.
use super::*;
use crate::command_admission::tests::{commit_reading, reading_fixture};
use crate::events::document_publication::*;
use crate::speech::SilentSynthesizers;
use crate::synthesizer::{NativeOperationIdentity, TtsEngine, TtsError, VoiceInfo};
use okur_core::semantic_contract::*;
use okur_core::settings::{NumberProcessing, Punctuation, Synthesizer, TextProcessing};
use okur_core::{AomNode, Role};

#[derive(Default)]
struct Captured {
    call: Option<(NativeOperationIdentity, String)>,
}

struct Engine(Arc<Mutex<Captured>>);

impl TtsEngine for Engine {
    fn name(&self) -> &str {
        "Plain unit qualification"
    }
    fn speak(&mut self, _: &str, _: bool) -> Result<(), TtsError> {
        Err(TtsError::Unsupported("only tagged test owner".into()))
    }
    fn speak_tagged(
        &mut self,
        identity: NativeOperationIdentity,
        text: &str,
        mark: Option<u64>,
        _: i32,
    ) -> Result<(), TtsError> {
        assert_eq!(mark, Some(identity.tag().id()));
        self.0
            .lock()
            .map_err(|_| TtsError::InitFailed("test owner".into()))?
            .call = Some((identity, text.to_owned()));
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

fn error(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    Complete,
    NumberWords,
    BoundedHistory,
    ReusedHistory,
    RetireReused,
    Sequential,
    AbandonAcquisition,
    RetireRefetch,
    RetireTerminal,
    Forgotten,
}

#[test]
fn closed_plain_line_commits_only_on_native_terminal() -> Result<(), String> {
    run_case(Case::Complete)?;
    run_case(Case::NumberWords)
}

#[test]
fn closed_plain_line_recovers_evicted_closure_and_full_replay_history() -> Result<(), String> {
    run_case(Case::BoundedHistory)?;
    run_case(Case::ReusedHistory)
}

#[test]
fn closed_plain_line_continues_exact_sequential_lines_until_verified_end() -> Result<(), String> {
    run_case(Case::Sequential)
}

#[test]
fn closed_plain_line_retirement_and_unknown_do_not_commit() -> Result<(), String> {
    for case in [
        Case::RetireRefetch,
        Case::RetireTerminal,
        Case::Forgotten,
        Case::AbandonAcquisition,
        Case::RetireReused,
    ] {
        run_case(case)?;
    }
    Ok(())
}

fn run_case(case: Case) -> Result<(), String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(error)?;
    let _entered = rt.enter();
    let (mut f, port) = reading_fixture()?;
    let generation = f.eligibility.lease.generation;
    let scope = f.context.resolved.scope;
    let root = f.context.resolved.revision.ok_or("root")?;
    let key = DocumentTransferKey {
        source: SourceRef {
            session: scope.session,
            provider: scope.provider,
            source: SourceId::FIRST.checked_next().ok_or("source")?,
        },
        scope,
        root,
        transfer: RequestId::FIRST,
        source_sequence: SourceSequence::FIRST,
    };
    f.sink
        .register_live_source(generation, key.source)
        .map_err(error)?;
    let mut transaction = f
        .sink
        .begin_document_transfer(
            DocumentBegin {
                key,
                snapshot: DocumentSnapshot::Full,
                known_nodes: Some(2),
            },
            None,
            generation,
            f.sink.document_epoch().current(),
        )
        .map_err(error)?;
    let mut coverage = transaction.reserve_coverage_storage(4).map_err(error)?;
    let mut linked = coverage.start_linked(&mut transaction).map_err(error)?;
    let mut text = format!(
        "{}{}{}",
        "skip ".repeat(8),
        "alpha café beta שלום gamma delta 12345 epsilon zeta ",
        "skip ".repeat(8)
    );
    if case == Case::Sequential {
        text.push_str("more words ensure wrapping occurs. A short final line.");
    }
    let reference = okur_core::VirtualBuffer::from_aom_owned(
        AomNode::new(0, Role::Document)
            .with_children(vec![AomNode::new(1, Role::Paragraph).with_text(&text)]),
    );
    let first_line = reference.lines.first().ok_or("original first line")?;
    if case == Case::Sequential {
        assert_eq!(reference.lines.len(), 2);
        assert!(first_line.text.len() > 96);
        assert!(reference
            .lines
            .last()
            .is_some_and(|line| line.text.len() <= 96));
    }
    let allowance = DocumentPageAllowance::new(1000, DOCUMENT_PAGE_BYTES).map_err(error)?;
    let credit = linked.reserve_page(allowance, 64 * 1024).map_err(error)?;
    let request = credit.request();
    let mut bytes = credit.allocate_bytes(text.len()).map_err(error)?;
    bytes.bytes_mut().copy_from_slice(text.as_bytes());
    let mut page = bytes.allocate_records(5).map_err(error)?;
    let child = ObjectRef {
        token: root.object.token.checked_next().ok_or("child")?,
        ..root.object
    };
    let absent = DocumentFieldDeclarations {
        name: DocumentFieldPresence::Absent,
        value: DocumentFieldPresence::Absent,
        text: DocumentFieldPresence::Absent,
    };
    for (object, parent, occurrence, known_children, fields) in [
        (root.object, None, 0, 1, absent),
        (
            child,
            Some(root.object),
            1,
            0,
            DocumentFieldDeclarations {
                text: DocumentFieldPresence::Present,
                ..absent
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
            known_children: Some(known_children),
            fields,
        }))
        .map_err(error)?;
    }
    page.reserve_aom_headers(2).map_err(error)?;
    for (occurrence, object, role) in [
        (0, root.object, Role::Document),
        (1, child, Role::Paragraph),
    ] {
        page.push_aom_header(DocumentAomHeader {
            occurrence,
            object,
            node: AomNode::new(occurrence as usize, role),
        })
        .map_err(error)?;
    }
    page.push(DocumentPageRecord::Fragment {
        object: child,
        occurrence: 1,
        field: DocumentTextField::Text,
        utf8_start: 0,
        coordinate: FragmentCoordinate::Numeric {
            unit: OffsetUnit::Utf16,
            start: 0,
            end: document_fragment_units(&text, OffsetUnit::Utf16).map_err(error)?,
        },
        page_start: 0,
        page_end: text.len(),
        last: true,
        native_continuity_attested: false,
    })
    .map_err(error)?;
    for (object, occurrence) in [(child, 1), (root.object, 0)] {
        page.push(DocumentPageRecord::Leave { object, occurrence })
            .map_err(error)?;
    }
    assert!(matches!(
        linked.stage(
            DocumentPageHeader {
                key,
                sequence: request.sequence,
                requested: request.continuation,
                next: None,
            },
            page
        ),
        StructuredStage::Ready
    ));
    let page = match linked.accept_pending() {
        StructuredAdmission::Accepted(page) => page,
        _ => return Err("actual page not admitted".into()),
    };
    let reuse = matches!(case, Case::ReusedHistory | Case::RetireReused);
    let bounded = case == Case::BoundedHistory || reuse;
    let resident_limit = if bounded { 4 } else { 64 };
    let mut builder = linked
        .reserve_published_plain_field_with_replay_history(&page, 1, 7, resident_limit, 64)
        .map_err(error)?;
    let mut residents = std::collections::VecDeque::new();
    let closure = loop {
        if residents.len() == resident_limit {
            let old = residents.pop_front().ok_or("old resident")?;
            assert!(builder.evict_published_piece(old).is_some());
        }
        let piece = builder.publish_next_piece(&page, 2).map_err(error)?;
        let desc = piece.descriptor();
        residents.push_back(desc.ordinal);
        if desc.field_done {
            break desc;
        }
    };
    drop(page);
    let published = builder.published_coverage(&linked).map_err(error)?;
    let end = builder
        .confirm_published_provider_end(
            &linked,
            ClosedProviderEndObservation {
                source: key.source,
                before: f.context.resolved,
                after: f.context.resolved,
                permission: Permission::Granted,
                sensitivity: Sensitivity::Ordinary,
                final_sequence: published.final_sequence(),
                observed_nodes: 2,
                observed_utf8_bytes: text.len() as u64,
                root_exhausted: true,
            },
        )
        .map_err(error)?;
    let work = commit_reading(&mut f)?;
    let session = port
        .start_reading(&work.output_origin(), root, root.object)
        .map_err(error)?;
    let tx = linked.transaction();
    let mut bound = port.bind_document_reading(&session, tx).map_err(error)?;
    let mut builder = Some(builder);
    macro_rules! ctx {
        () => {
            PlainReadingContext::new(&mut bound, &session, &port, tx)
        };
    }
    work.finish(crate::command_admission::TerminalOutcome::Completed)
        .map_err(error)?;
    let captured = Arc::new(Mutex::new(Captured::default()));
    let mut manager = TtsManager::with_engine(
        Arc::new(SilentSynthesizers),
        Box::new(Engine(captured.clone())),
        Synthesizer::Auto,
    );
    if case == Case::NumberWords {
        manager.text.numbers = NumberProcessing::ByJaws;
    }
    let dictionary = [okur_core::dictionary::DictionaryEntry::new("skip", "")];
    okur_core::speech::SpeechOutput::set_dictionary(&mut manager, &dictionary);
    let route = Route {
        backend_revision: 1,
        settings_revision: 1,
    };
    if bounded {
        assert!(residents.len() == resident_limit);
        assert!(builder
            .as_mut()
            .ok_or("builder not returned")?
            .evict_published_piece(closure.ordinal)
            .is_some());
        assert_eq!(residents.pop_back(), Some(closure.ordinal));
        assert!(
            matches!(bound.open_plain_line(&port, &session, tx, builder.as_ref().ok_or("builder not returned")?, 0, &manager, route, 96).map_err(error)?,
            PlainReadingOpen::Demand(desc) if desc == closure)
        );
        // Withdraw an unused request without cancelling the original.
        let mut unused = BoundDocumentReading::reserve_plain_line_refetch(
            &mut ctx!(),
            &mut builder,
            0,
            closure,
            allowance,
            64 * 1024,
        )
        .map_err(error)?;
        assert!(builder.is_none());
        assert!(matches!(
            BoundDocumentReading::reserve_plain_line_refetch(
                &mut ctx!(),
                &mut builder,
                0,
                closure,
                allowance,
                64 * 1024
            ),
            Err(ErrorCode::Busy)
        ));
        unused.withdraw(&mut ctx!(), &mut builder).map_err(error)?;
        drop(unused);
        assert_eq!(port.reading_session_current(&session), Ok(true));
        let mut recovery = BoundDocumentReading::reserve_plain_line_refetch(
            &mut ctx!(),
            &mut builder,
            0,
            closure,
            allowance,
            64 * 1024,
        )
        .map_err(error)?;
        let observation = PlainRefetchObservation {
            source: key.source,
            before: f.context.resolved,
            after: f.context.resolved,
            permission: Permission::Granted,
            sensitivity: Sensitivity::Ordinary,
            extent: recovery.request().fragment(),
        };
        recovery
            .native_destination(&ctx!())
            .map_err(error)?
            .1
            .copy_from_slice(text.as_bytes());
        recovery.set_reply_len(&ctx!(), text.len()).map_err(error)?;
        recovery.prepare(&ctx!(), &observation).map_err(error)?;
        recovery.finish(&ctx!()).map_err(error)?;
        recovery
            .install(&mut ctx!(), &mut builder, None)
            .map_err(error)?;
        drop(recovery);
        residents.push_back(closure.ordinal);
        assert_eq!(port.accounting().map_err(error)?.charged_bytes, 0);
    }
    assert!(!bound
        .at_verified_plain_end(&port, &session, tx, &end)
        .map_err(error)?);
    let mut reading = match bound
        .open_plain_line(
            &port,
            &session,
            tx,
            builder.as_ref().ok_or("builder not returned")?,
            0,
            &manager,
            route,
            96,
        )
        .map_err(error)?
    {
        PlainReadingOpen::Ready(reading) => reading,
        _ => return Err("no closed line".into()),
    };
    let extent = reading.extent();
    assert!(matches!(
        bound.open_plain_line(
            &port,
            &session,
            tx,
            builder.as_ref().ok_or("builder not returned")?,
            0,
            &manager,
            route,
            96
        ),
        Err(ErrorCode::Busy)
    ));
    assert_eq!(reading.completed_global_unit(&ctx!()), Ok(None));
    assert_eq!(extent.end - extent.start, first_line.text.len() as u64);
    let expected = okur_core::pronounce::spoken_in(
        &first_line.speech,
        Punctuation::default(),
        TextProcessing {
            numbers: manager.text.numbers,
            ..TextProcessing::default()
        },
        &dictionary,
    );
    let mut spoken = Vec::new();
    let mut final_seen = false;
    let mut retained_busy = 0;
    let mut demands = 0;
    let mut acquisitions = 0;
    let mut reused = 0;
    let mut rewind_eviction = false;
    let start = Instant::now();
    let mut first_publication = None;
    let mut largest_step = Duration::ZERO;
    let mut retired = false;
    let mut last_mark = 0;
    let mut last_tag = None;
    if !bounded {
        assert!(builder
            .as_mut()
            .ok_or("builder not returned")?
            .evict_published_piece(0)
            .is_some());
    }
    if case == Case::Forgotten {
        assert!(builder
            .as_mut()
            .ok_or("builder not returned")?
            .forget_published_piece(0));
    }
    for _ in 0..512 {
        if !bounded && reading.phase == Phase::Rendering && !rewind_eviction {
            // The original first pass has completed and rewound. The
            // second pass must recover an original, not a new unit.
            assert!(builder
                .as_mut()
                .ok_or("builder not returned")?
                .evict_published_piece(1)
                .is_some());
            rewind_eviction = true;
        }
        let prior = reading.completed_through();
        if prior != extent.end {
            assert_eq!(reading.completed_global_unit(&ctx!()), Ok(None));
        }
        if reading.prepared.is_some() {
            let before = port.accounting().map_err(error)?;
            let original = builder.as_ref().ok_or("builder not returned")?;
            f.sink
                .with_live_write_held(|| {
                    assert_eq!(
                        reading.advance(&mut ctx!(), original, &manager),
                        Err(ErrorCode::Busy)
                    );
                })
                .map_err(error)?;
            assert_eq!(port.accounting().map_err(error)?, before);
            assert_eq!(reading.completed_through(), prior);
            retained_busy += 1;
        }
        let step_started = Instant::now();
        let step = reading
            .advance(
                &mut ctx!(),
                builder.as_ref().ok_or("builder not returned")?,
                &manager,
            )
            .map_err(error)?;
        largest_step = largest_step.max(step_started.elapsed());
        match step {
            PlainReadingStep::Working => assert_eq!(reading.completed_through(), prior),
            PlainReadingStep::Demand(descriptor) => {
                demands += 1;
                let foreign = PlainPieceDescriptor {
                    ordinal: descriptor.ordinal + 1000,
                    ..descriptor
                };
                assert!(matches!(
                    reading.reserve_refetch(
                        &mut ctx!(),
                        &mut builder,
                        foreign,
                        allowance,
                        64 * 1024
                    ),
                    Err(ErrorCode::Stale)
                ));
                let before = port.accounting().map_err(error)?;
                let mut recovery = if reuse {
                    // Contention before retarget must retain any exact
                    // original raw credit and cannot mint another query.
                    let cache_before = f.sink.document_cache_usage();
                    f.sink
                        .with_live_write_held(|| {
                            assert!(matches!(
                                reading.reserve_refetch_reusing_fragment(
                                    &mut ctx!(),
                                    &mut builder,
                                    descriptor,
                                    allowance,
                                    64 * 1024
                                ),
                                Err(ErrorCode::Busy)
                            ));
                        })
                        .map_err(error)?;
                    assert_eq!(f.sink.document_cache_usage(), cache_before);
                    reading
                        .reserve_refetch_reusing_fragment(
                            &mut ctx!(),
                            &mut builder,
                            descriptor,
                            allowance,
                            64 * 1024,
                        )
                        .map_err(error)?
                } else {
                    reading
                        .reserve_refetch(
                            &mut ctx!(),
                            &mut builder,
                            descriptor,
                            allowance,
                            64 * 1024,
                        )
                        .map_err(error)?
                };
                assert!(builder.is_none());
                assert_eq!(
                    recovery.install(&mut ctx!(), &mut builder, None),
                    Err(ErrorCode::Stale)
                );
                let observation = PlainRefetchObservation {
                    source: key.source,
                    before: f.context.resolved,
                    after: f.context.resolved,
                    permission: Permission::Granted,
                    sensitivity: Sensitivity::Ordinary,
                    extent: recovery.request().fragment(),
                };
                assert_eq!(recovery.request().descriptor(), descriptor);
                let replayed = recovery.reuses_original_fragment();
                if replayed {
                    reused += 1;
                    assert!(matches!(
                        recovery.native_destination(&ctx!()),
                        Err(ErrorCode::Stale)
                    ));
                    assert_eq!(
                        recovery.set_reply_len(&ctx!(), text.len()),
                        Err(ErrorCode::Stale)
                    );
                    // The original frozen observation is retained; no
                    // new provider sample or native acquisition.
                } else {
                    acquisitions += 1;
                    {
                        let (_, reply) = recovery.native_destination(&ctx!()).map_err(error)?;
                        reply.copy_from_slice(text.as_bytes());
                    }
                    assert!(matches!(
                        recovery.native_destination(&ctx!()),
                        Err(ErrorCode::Stale)
                    ));
                    f.sink
                        .with_live_write_held(|| {
                            assert_eq!(
                                recovery.set_reply_len(&ctx!(), text.len()),
                                Err(ErrorCode::Busy)
                            );
                        })
                        .map_err(error)?;
                    assert_eq!(
                        recovery.set_reply_len(&ctx!(), text.len() + 1),
                        Err(ErrorCode::Stale)
                    );
                    recovery.set_reply_len(&ctx!(), text.len()).map_err(error)?;
                    recovery.prepare(&ctx!(), &observation).map_err(error)?;
                }
                f.sink
                    .with_live_write_held(|| {
                        assert_eq!(recovery.finish(&ctx!()), Err(ErrorCode::Busy));
                    })
                    .map_err(error)?;
                recovery.finish(&ctx!()).map_err(error)?;
                if case == Case::AbandonAcquisition {
                    recovery
                        .withdraw(&mut ctx!(), &mut builder)
                        .map_err(error)?;
                    drop(recovery);
                    assert_eq!(port.reading_session_current(&session), Ok(false));
                    assert_eq!(
                        reading.advance(
                            &mut ctx!(),
                            builder.as_ref().ok_or("builder not returned")?,
                            &manager
                        ),
                        Err(ErrorCode::Stale)
                    );
                    assert_eq!(reading.completed_through(), extent.start);
                    retired = true;
                    break;
                }
                if case == Case::RetireRefetch || (case == Case::RetireReused && replayed) {
                    assert!(session.revocation().cancel());
                    assert_eq!(
                        recovery.install(&mut ctx!(), &mut builder, Some(&mut reading)),
                        Err(ErrorCode::Stale)
                    );
                    recovery
                        .withdraw(&mut ctx!(), &mut builder)
                        .map_err(error)?;
                    drop(recovery);
                    assert_eq!(
                        reading.advance(
                            &mut ctx!(),
                            builder.as_ref().ok_or("builder not returned")?,
                            &manager
                        ),
                        Err(ErrorCode::Stale)
                    );
                    assert_eq!(reading.completed_through(), extent.start);
                    assert_eq!(port.accounting().map_err(error)?.charged_bytes, 0);
                    retired = true;
                    break;
                }
                f.sink
                    .with_live_write_held(|| {
                        assert_eq!(
                            recovery.install(&mut ctx!(), &mut builder, Some(&mut reading)),
                            Err(ErrorCode::Busy)
                        );
                    })
                    .map_err(error)?;
                if bounded {
                    // The resident directory is actually full, not an
                    // injected error. The original pending piece survives.
                    assert_eq!(
                        recovery.install(&mut ctx!(), &mut builder, Some(&mut reading)),
                        Err(ErrorCode::Busy)
                    );
                    assert_eq!(
                        recovery.evict_resident_piece(&ctx!(), descriptor.ordinal),
                        Err(ErrorCode::Stale)
                    );
                    let old = residents.pop_front().ok_or("resident capacity")?;
                    assert!(recovery.evict_resident_piece(&ctx!(), old).map_err(error)?);
                    residents.push_back(descriptor.ordinal);
                }
                recovery
                    .install(&mut ctx!(), &mut builder, Some(&mut reading))
                    .map_err(error)?;
                drop(recovery);
                assert_eq!(port.accounting().map_err(error)?, before);
                assert_eq!(reading.completed_through(), prior);
                if reuse && !descriptor.fragment_done {
                    assert!(reading.retained_fragment.is_some());
                }
            }
            PlainReadingStep::Unknown { offset } => {
                assert_eq!(case, Case::Forgotten);
                assert_eq!(offset, extent.start);
                assert_eq!(reading.completed_through(), extent.start);
                assert!(port.take_dispatch().map_err(error)?.is_none());
                break;
            }
            PlainReadingStep::Published(tag) => {
                assert!(reading.retained_fragment.is_none());
                first_publication.get_or_insert_with(|| start.elapsed());
                assert_eq!(reading.completed_through(), prior);
                let ready = port.take_dispatch().map_err(error)?.ok_or("prepared")?;
                assert_eq!(ready.tag(), tag);
                let mut native = port.begin_native_call(&ready).map_err(error)?;
                // Controlled adapter-owned backing, constructed only after charging.
                let mut backing = manager
                    .reserve_fenced_native_backing(&port, route, &native, 512)
                    .map_err(error)?;
                let reserved_identity = backing.identity();
                let retained = Arc::new(vec![0u8; 512]);
                let weak = Arc::downgrade(&retained);
                let delayed = retained.clone();
                manager
                    .invoke_fenced_speech(&port, route, &mut native)
                    .map_err(error)?;
                let (identity, text) = captured
                    .lock()
                    .map_err(error)?
                    .call
                    .take()
                    .ok_or("tagged call")?;
                assert_eq!(identity, reserved_identity);
                assert_eq!(identity.tag(), tag);
                assert!(!text.is_empty());
                spoken.push(text);
                let mut started = native
                    .retain_progress(NativeProgress::Started)
                    .map_err(error)?;
                assert_eq!(started.acknowledge(&port), Ok(CallbackDisposition::Current));
                let id = native.logical_start_mark(tag.id()).ok_or("start mark")?;
                assert!(id > last_mark);
                last_mark = id;
                let mut mark = native
                    .retain_progress(NativeProgress::Mark(id))
                    .map_err(error)?;
                assert_eq!(mark.acknowledge(&port), Ok(CallbackDisposition::Current));
                assert_eq!(reading.completed_through(), prior);
                assert_eq!(reading.completed_global_unit(&ctx!()), Ok(None));
                if case == Case::RetireTerminal {
                    assert!(session.revocation().cancel());
                    manager
                        .cancel_fenced_speech(&port, route, &mut native)
                        .map_err(error)?;
                    let mut receipt = native.release(NativeTerminal::Cancelled);
                    drop(retained);
                    assert!(weak.upgrade().is_some());
                    assert_eq!(
                        receipt.acknowledge_plain_completion(&mut ctx!(), &mut reading),
                        Err(ErrorCode::Busy)
                    );
                    assert_eq!(port.accounting().map_err(error)?.native_backing_bytes, 512);
                    drop(delayed);
                    assert!(weak.upgrade().is_none());
                    backing.release_after_drain(identity).map_err(error)?;
                    assert_eq!(
                        receipt.acknowledge_plain_completion(&mut ctx!(), &mut reading),
                        Ok(CallbackDisposition::StaleRetired)
                    );
                    assert_eq!(reading.completed_through(), prior);
                    assert_eq!(
                        reading.completed_global_unit(&ctx!()),
                        Err(ErrorCode::Stale)
                    );
                    assert_eq!(port.accounting().map_err(error)?.charged_bytes, 0);
                    retired = true;
                    break;
                }
                let mut receipt = native.release(NativeTerminal::Completed);
                drop(retained);
                assert!(weak.upgrade().is_some());
                assert_eq!(
                    receipt.acknowledge_plain_completion(&mut ctx!(), &mut reading),
                    Err(ErrorCode::Busy)
                );
                assert_eq!(port.accounting().map_err(error)?.native_backing_bytes, 512);
                assert_eq!(reading.completed_through(), prior);
                drop(delayed);
                assert!(weak.upgrade().is_none());
                backing.release_after_drain(identity).map_err(error)?;
                assert_eq!(receipt.acknowledge(&port), Err(ErrorCode::Unsupported));
                f.sink
                    .with_live_write_held(|| {
                        assert_eq!(
                            receipt.acknowledge_plain_completion(&mut ctx!(), &mut reading),
                            Err(ErrorCode::Busy)
                        );
                    })
                    .map_err(error)?;
                assert_eq!(reading.completed_through(), prior);
                assert_eq!(
                    receipt.acknowledge_plain_completion(&mut ctx!(), &mut reading),
                    Ok(CallbackDisposition::Current)
                );
                assert!(reading.completed_through() > prior);
                last_tag = Some(tag);
                assert_eq!(port.accounting().map_err(error)?.charged_bytes, 0);
            }
            PlainReadingStep::Completed(done) => {
                assert_eq!(done, extent);
                assert_eq!(reading.completed_through(), extent.end);
                let global = reading
                    .completed_global_unit(&ctx!())
                    .map_err(error)?
                    .ok_or("exact completed global unit")?;
                assert_eq!(global.key, key);
                assert_eq!(
                    (global.object, global.occurrence, global.unit, global.line),
                    (child, 1, PlainLogicalUnit::Line(0), 0)
                );
                let original = first_line;
                assert_eq!(
                    (global.start, global.end),
                    (original.start_offset as u64, original.end_offset as u64)
                );
                final_seen = true;
                break;
            }
            other => return Err(format!("unexpected step {other:?}")),
        }
    }
    if matches!(
        case,
        Case::Complete
            | Case::NumberWords
            | Case::BoundedHistory
            | Case::ReusedHistory
            | Case::Sequential
    ) {
        assert!(final_seen);
        assert!(spoken.len() > 1);
        assert_eq!(retained_busy, spoken.len());
        assert_eq!(spoken.join(" "), expected);
        if bounded {
            assert!(demands > resident_limit);
        } else {
            assert_eq!(demands, 2);
        }
        assert_eq!(demands, acquisitions + reused);
        if reuse {
            assert!(reused > 0);
            assert!(acquisitions < demands);
        } else {
            assert_eq!(reused, 0);
        }
        assert!(reading.retained_fragment.is_none());
        eprintln!("portable plain-line: {} source bytes, {} fragments, {} demands ({} original queries, {} reused), first publication {:?}, max advance {:?}, total {:?}",
            text.len(), spoken.len(), demands, acquisitions, reused, first_publication, largest_step, start.elapsed());
    } else if case == Case::Forgotten {
        assert!(!final_seen);
        assert!(spoken.is_empty());
        assert_eq!(demands, 0);
    } else {
        assert!(retired);
        assert!(!final_seen);
        if case == Case::RetireReused {
            assert!(reused > 0);
            assert!(reading.retained_fragment.is_none());
            assert_eq!(port.accounting().map_err(error)?.charged_bytes, 0);
        }
    }
    drop(reading);
    if case == Case::Sequential {
        let tag = last_tag.ok_or("final first line tag")?;
        let global = bound
            .completed_plain_unit(&port, &session, tx, tag)
            .map_err(error)?
            .ok_or("first completed unit")?;
        assert_eq!(global.line, 0);
        assert!(!bound
            .at_verified_plain_end(&port, &session, tx, &end)
            .map_err(error)?);
        for invalid in [0, 2] {
            assert!(matches!(
                bound.open_plain_line(
                    &port,
                    &session,
                    tx,
                    builder.as_ref().ok_or("builder not returned")?,
                    invalid,
                    &manager,
                    route,
                    96
                ),
                Err(ErrorCode::Stale)
            ));
        }
        assert!(matches!(
            bound.open_plain_line(
                &port,
                &session,
                tx,
                builder.as_ref().ok_or("builder not returned")?,
                1,
                &manager,
                route,
                128
            ),
            Err(ErrorCode::Stale)
        ));
        let original = reference.lines.get(1).ok_or("second original line")?;
        let expected = okur_core::pronounce::spoken_in(
            &original.speech,
            Punctuation::default(),
            TextProcessing::default(),
            &dictionary,
        );
        let mut next = match bound
            .open_plain_line(
                &port,
                &session,
                tx,
                builder.as_ref().ok_or("builder not returned")?,
                1,
                &manager,
                route,
                96,
            )
            .map_err(error)?
        {
            PlainReadingOpen::Ready(reading) => reading,
            _ => return Err("second closed line".into()),
        };
        assert!(next.barrier.is_none());
        let mut final_tag = None;
        let mut completed = false;
        for _ in 0..128 {
            match next
                .advance(
                    &mut ctx!(),
                    builder.as_ref().ok_or("builder not returned")?,
                    &manager,
                )
                .map_err(error)?
            {
                PlainReadingStep::Working => {
                    assert_eq!(next.completed_global_unit(&ctx!()), Ok(None))
                }
                PlainReadingStep::Published(tag) => {
                    assert!(final_tag.is_none(), "stage-fit line must be one utterance");
                    let ready = port.take_dispatch().map_err(error)?.ok_or("dispatch")?;
                    let mut native = port.begin_native_call(&ready).map_err(error)?;
                    manager
                        .invoke_fenced_speech(&port, route, &mut native)
                        .map_err(error)?;
                    let (identity, actual) = captured
                        .lock()
                        .map_err(error)?
                        .call
                        .take()
                        .ok_or("native")?;
                    assert_eq!(identity.tag(), tag);
                    assert_eq!(actual, expected);
                    let mut started = native
                        .retain_progress(NativeProgress::Started)
                        .map_err(error)?;
                    assert_eq!(started.acknowledge(&port), Ok(CallbackDisposition::Current));
                    let id = native.logical_start_mark(tag.id()).ok_or("start mark")?;
                    assert!(id > last_mark);
                    let mut mark = native
                        .retain_progress(NativeProgress::Mark(id))
                        .map_err(error)?;
                    assert_eq!(mark.acknowledge(&port), Ok(CallbackDisposition::Current));
                    assert_eq!(next.completed_global_unit(&ctx!()), Ok(None));
                    let mut terminal = native.release(NativeTerminal::Completed);
                    assert_eq!(
                        terminal.acknowledge_plain_completion(&mut ctx!(), &mut next),
                        Ok(CallbackDisposition::Current)
                    );
                    final_tag = Some(tag);
                }
                PlainReadingStep::Completed(_) => {
                    let unit = next
                        .completed_global_unit(&ctx!())
                        .map_err(error)?
                        .ok_or("global unit")?;
                    assert_eq!(
                        (unit.key, unit.object, unit.occurrence, unit.line),
                        (key, child, 1, 1)
                    );
                    assert_eq!(
                        (unit.start, unit.end),
                        (original.start_offset as u64, original.end_offset as u64)
                    );
                    completed = true;
                    break;
                }
                other => return Err(format!("second line: {other:?}")),
            }
        }
        assert!(completed);
        drop(next);
        let tag = final_tag.ok_or("last tag")?;
        assert!(bound
            .completed_plain_unit(&port, &session, tx, tag)
            .map_err(error)?
            .is_some());
        assert_eq!(
            bound.completed_plain_unit(&port, &session, tx, last_tag.ok_or("first tag")?),
            Ok(None)
        );
        assert!(bound
            .at_verified_plain_end(&port, &session, tx, &end)
            .map_err(error)?);
    }
    drop(bound);
    drop(linked);
    drop((end, builder, coverage, transaction));
    assert_eq!(port.accounting().map_err(error)?.charged_bytes, 0);
    let (current, high) = f.sink.document_cache_usage().ok_or("document cache")?;
    assert_eq!(current, 0);
    assert!(high <= DOCUMENT_CACHE_BYTES);
    Ok(())
}
