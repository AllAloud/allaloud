//! Actual host driver and C1 original command; controlled native facts
//! only. Reuses W3 linked publication and W2 original builder/renderer.
use super::*;
use crate::host::committed_reading::PlainReadingService;
use crate::speech::output_port::NativeBackingReservation;

#[derive(Default)]
struct Evidence {
    demands: usize,
    acquisitions: usize,
    installs: usize,
    invocations: usize,
    backing_busy: usize,
    retired_backing_busy: usize,
    cancelled: usize,
    completions: Vec<PlainGlobalUnit>,
    ended: bool,
    drained: bool,
}

#[derive(Clone, Copy)]
enum Recovery {
    Announced(PlainPieceDescriptor),
    Acquire(PlainRefetchRequest),
    Length(PlainRefetchRequest),
    Prepare(PlainRefetchRequest),
    Finish(PlainRefetchRequest),
    Install(PlainRefetchRequest),
}

struct Owner {
    sink: EventSink,
    tx: DocumentTransaction,
    binding: Arc<DocumentReadingBinding>,
    builder: Option<DocumentPlainFieldBuilder>,
    end: PublishedPlainEndReceipt,
    source: String,
    context: ScopeState,
    manager: TtsManager,
    calls: Calls,
    recovery: Option<Recovery>,
    native: Option<NativeDispatch>,
    backing: Option<(NativeBackingReservation, Arc<Vec<u8>>)>,
    terminal: Option<ReleasedNativeDispatch>,
    evidence: Arc<Mutex<Evidence>>,
}

const ROUTE: Route = Route {
    backend_revision: 1,
    settings_revision: 1,
};
const STAGE: usize = 96;
const BACKING_BYTES: usize = 512;

impl SharedReadingOwner for Owner {
    fn attach(&mut self, _: &EventSink, _: &OutputPort) -> Result<(), crate::RuntimeError> {
        Ok(())
    }
    fn ready_binding(&mut self) -> Result<Option<Arc<DocumentReadingBinding>>, ErrorCode> {
        Ok(Some(self.binding.clone()))
    }
    fn native_drained(&mut self, reading: Option<&HostReading>) -> Result<bool, ErrorCode> {
        let drained = self.recovery.is_none()
            && self.native.is_none()
            && self.backing.is_none()
            && self.terminal.is_none()
            && self.builder.is_some();
        if drained && reading.is_some() {
            self.evidence.lock().map_err(|_| ErrorCode::Fault)?.drained = true;
        }
        Ok(drained)
    }
    fn poll(&mut self, reading: Option<&mut HostReading>) -> Result<(), ErrorCode> {
        let Some(r) = reading else {
            return Ok(());
        };
        let port = r.port().clone();
        // Preserve the exact invoked operation for another driver poll.
        // Emergency stop can win while that operation and its separately
        // charged backing are still owned, before any terminal receipt.
        if let Some(native) = self.native.as_mut() {
            let retired = r.retired();
            if retired {
                self.manager.cancel_fenced_speech(&port, ROUTE, native)?;
                self.evidence
                    .lock()
                    .map_err(|_| ErrorCode::Fault)?
                    .cancelled += 1;
            }
            let native = self.native.take().ok_or(ErrorCode::Fault)?;
            self.terminal = Some(native.release(if retired {
                NativeTerminal::Cancelled
            } else {
                NativeTerminal::Completed
            }));
            return Ok(());
        }
        if let Some(terminal) = self.terminal.as_mut() {
            let tag = terminal.tag();
            if self.backing.is_some() {
                assert_eq!(r.pending_tag(), Some(tag));
                assert_eq!(port.accounting()?.native_backing_bytes, BACKING_BYTES);
                assert_eq!(
                    r.acknowledge_terminal(&self.tx, terminal),
                    Err(ErrorCode::Busy)
                );
                assert_eq!(r.pending_tag(), Some(tag));
                assert_eq!(
                    r.completed_plain_unit(&self.tx, tag),
                    if r.retired() {
                        Err(ErrorCode::Stale)
                    } else {
                        Ok(None)
                    }
                );
                assert!(!r.drained());
                // Keep the exact token while the controlled backing is
                // still alive, then prove its actual last owner dropped.
                let (mut backing, bytes) = self.backing.take().ok_or(ErrorCode::Fault)?;
                let weak = Arc::downgrade(&bytes);
                assert!(weak.upgrade().is_some());
                drop(bytes);
                assert!(weak.upgrade().is_none());
                let identity = backing.identity();
                assert_eq!(identity.tag(), tag);
                backing.release_after_drain(identity)?;
                assert_eq!(port.accounting()?.native_backing_bytes, 0);
                let mut e = self.evidence.lock().map_err(|_| ErrorCode::Fault)?;
                assert!(!e.drained);
                e.backing_busy += 1;
                if r.retired() {
                    e.retired_backing_busy += 1;
                }
                // Retry the very same terminal on a later service poll.
                return Ok(());
            }
            // Genuine writer fence after actual controlled native release.
            if !r.retired() {
                assert_eq!(
                    self.sink
                        .with_live_write_held(|| r.acknowledge_terminal(&self.tx, terminal))?,
                    Err(ErrorCode::Busy)
                );
            }
            let disposition = r.acknowledge_terminal(&self.tx, terminal)?;
            assert_eq!(
                disposition,
                if r.retired() {
                    CallbackDisposition::StaleRetired
                } else {
                    CallbackDisposition::Current
                }
            );
            self.terminal = None;
            return Ok(());
        }
        if r.retired() {
            r.withdraw_plain(&self.tx, &mut self.builder)?;
            self.recovery = None;
            return Ok(());
        }
        if let Some(stage) = self.recovery {
            self.recovery = match stage {
                Recovery::Announced(desc) => {
                    assert!(matches!(
                        self.sink.with_live_write_held(|| r.reserve_plain_refetch(
                            &self.tx,
                            &mut self.builder,
                            desc,
                            page_allowance()?,
                            64 * 1024
                        ))?,
                        Err(ErrorCode::Busy)
                    ));
                    let (request, reused) = r.reserve_plain_refetch(
                        &self.tx,
                        &mut self.builder,
                        desc,
                        page_allowance()?,
                        64 * 1024,
                    )?;
                    assert!(self.builder.is_none());
                    assert_eq!(request.descriptor(), desc);
                    assert!(matches!(
                        r.reserve_plain_refetch(
                            &self.tx,
                            &mut self.builder,
                            desc,
                            page_allowance()?,
                            64 * 1024
                        ),
                        Err(ErrorCode::Stale)
                    ));
                    Some(if reused {
                        Recovery::Finish(request)
                    } else {
                        Recovery::Acquire(request)
                    })
                }
                Recovery::Acquire(request) => {
                    let (_, bytes) = r.plain_native_destination(&self.tx, request)?;
                    if bytes.len() != self.source.len() {
                        return Err(ErrorCode::Fault);
                    }
                    bytes.copy_from_slice(self.source.as_bytes());
                    assert!(matches!(
                        r.plain_native_destination(&self.tx, request),
                        Err(ErrorCode::Stale)
                    ));
                    self.evidence
                        .lock()
                        .map_err(|_| ErrorCode::Fault)?
                        .acquisitions += 1;
                    Some(Recovery::Length(request))
                }
                Recovery::Length(request) => {
                    assert_eq!(
                        self.sink.with_live_write_held(|| r.plain_reply_len(
                            &self.tx,
                            request,
                            self.source.len()
                        ))?,
                        Err(ErrorCode::Busy)
                    );
                    assert_eq!(
                        r.plain_reply_len(&self.tx, request, self.source.len() + 1),
                        Err(ErrorCode::Stale)
                    );
                    r.plain_reply_len(&self.tx, request, self.source.len())?;
                    Some(Recovery::Prepare(request))
                }
                Recovery::Prepare(request) => {
                    r.prepare_plain_refetch(
                        &self.tx,
                        request,
                        &PlainRefetchObservation {
                            source: self.binding.key().source,
                            before: self.context,
                            after: self.context,
                            permission: Permission::Granted,
                            sensitivity: Sensitivity::Ordinary,
                            extent: request.fragment(),
                        },
                    )?;
                    Some(Recovery::Finish(request))
                }
                Recovery::Finish(request) => {
                    r.finish_plain_refetch(&self.tx, request)?;
                    Some(Recovery::Install(request))
                }
                Recovery::Install(request) => {
                    assert_eq!(
                        self.sink.with_live_write_held(|| r.install_plain_refetch(
                            &self.tx,
                            request,
                            &mut self.builder
                        ))?,
                        Err(ErrorCode::Busy)
                    );
                    r.install_plain_refetch(&self.tx, request, &mut self.builder)?;
                    assert!(self.builder.is_some());
                    self.evidence.lock().map_err(|_| ErrorCode::Fault)?.installs += 1;
                    None
                }
            };
            return Ok(());
        }
        match r.service_plain(
            &self.tx,
            &mut self.builder,
            &self.manager,
            ROUTE,
            STAGE,
            Some(&self.end),
        )? {
            PlainReadingService::Demand(desc) => {
                self.evidence.lock().map_err(|_| ErrorCode::Fault)?.demands += 1;
                self.recovery = Some(Recovery::Announced(desc));
            }
            PlainReadingService::Queued(tag) => {
                let prepared = port.take_dispatch()?.ok_or(ErrorCode::Fault)?;
                assert_eq!(prepared.tag(), tag);
                let mut native = port.begin_native_call(&prepared)?;
                // Reserve in the existing W2 ledger before allocating
                // the controlled adapter-owned backing.
                let backing = self.manager.reserve_fenced_native_backing(
                    &port,
                    ROUTE,
                    &native,
                    BACKING_BYTES,
                )?;
                let bytes = Arc::new(vec![0_u8; BACKING_BYTES]);
                assert_eq!(bytes.capacity(), backing.reserved_bytes());
                assert_eq!(backing.identity().tag(), tag);

                self.manager
                    .invoke_fenced_speech(&port, ROUTE, &mut native)?;
                let (said, mark) = self
                    .calls
                    .lock()
                    .map_err(|_| ErrorCode::Fault)?
                    .take()
                    .ok_or(ErrorCode::Fault)?;
                assert!(!said.is_empty());
                let mut started = native.retain_progress(NativeProgress::Started)?;
                assert_eq!(started.acknowledge(&port)?, CallbackDisposition::Current);
                let expected = native
                    .logical_start_mark(tag.id())
                    .ok_or(ErrorCode::Fault)?;
                assert_eq!(mark, tag.id());
                let mut progress = native.retain_progress(NativeProgress::Mark(expected))?;
                assert_eq!(
                    r.acknowledge_mark(&self.tx, &mut progress)?,
                    CallbackDisposition::Current
                );
                assert_eq!(r.completed_plain_unit(&self.tx, tag)?, None);
                self.backing = Some((backing, bytes));
                self.native = Some(native);
                self.evidence
                    .lock()
                    .map_err(|_| ErrorCode::Fault)?
                    .invocations += 1;
            }
            PlainReadingService::Completed(unit) => {
                self.evidence
                    .lock()
                    .map_err(|_| ErrorCode::Fault)?
                    .completions
                    .push(unit);
            }
            PlainReadingService::End => {
                self.evidence.lock().map_err(|_| ErrorCode::Fault)?.ended = true
            }
            PlainReadingService::Working
            | PlainReadingService::WaitingForDemand
            | PlainReadingService::WaitingForOutput(_) => {}
            PlainReadingService::Unknown => return Err(ErrorCode::Fault),
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Case {
    Complete,
    RetireAcquisition,
    RetireNativeBacking,
}

#[test]
fn actual_host_plain_owns_refetch_and_terminal_across_polls() -> Result<(), String> {
    for case in [
        Case::Complete,
        Case::RetireAcquisition,
        Case::RetireNativeBacking,
    ] {
        exercise_plain(case)?;
    }
    Ok(())
}

fn exercise_plain(case: Case) -> Result<(), String> {
    let error = |e: ErrorCode| format!("{e:?}");
    let reject = |e: Rejection| format!("{e:?}");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let _entered = runtime.enter();
    let (mut f, focus, connection, native) = typed_reading_fixture()?;
    let port = connection.port().ok_or("registered W2 port")?;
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
            f.eligibility.document_epoch,
        )
        .map_err(reject)?;
    let mut storage = transaction.reserve_coverage_storage(4).map_err(reject)?;
    let mut linked = storage.start_linked(&mut transaction).map_err(reject)?;
    let source = format!(
        "{}{}{}more words ensure wrapping occurs. A short final line.",
        "skip ".repeat(8),
        "alpha café beta שלום gamma delta 12345 epsilon zeta ",
        "skip ".repeat(8)
    );
    let reference = okur_core::VirtualBuffer::from_aom_owned(
        AomNode::new(0, Role::Document)
            .with_children(vec![AomNode::new(1, Role::Paragraph).with_text(&source)]),
    );
    assert_eq!(reference.lines.len(), 2);
    let credit = linked
        .reserve_page(page_allowance().map_err(error)?, 64 * 1024)
        .map_err(reject)?;
    let request = credit.request();
    let mut bytes = credit.allocate_bytes(source.len()).map_err(reject)?;
    bytes.bytes_mut().copy_from_slice(source.as_bytes());
    let mut page = bytes.allocate_records(5).map_err(reject)?;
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
        .map_err(reject)?;
    }
    page.reserve_aom_headers(2).map_err(reject)?;
    for (occurrence, object, role) in [
        (0, root.object, Role::Document),
        (1, child, Role::Paragraph),
    ] {
        page.push_aom_header(DocumentAomHeader {
            occurrence,
            object,
            node: AomNode::new(occurrence as usize, role),
        })
        .map_err(reject)?;
    }
    page.push(DocumentPageRecord::Fragment {
        object: child,
        occurrence: 1,
        field: DocumentTextField::Text,
        utf8_start: 0,
        coordinate: FragmentCoordinate::Numeric {
            unit: OffsetUnit::Utf16,
            start: 0,
            end: document_fragment_units(&source, OffsetUnit::Utf16).map_err(error)?,
        },
        page_start: 0,
        page_end: source.len(),
        last: true,
        native_continuity_attested: false,
    })
    .map_err(reject)?;
    for (object, occurrence) in [(child, 1), (root.object, 0)] {
        page.push(DocumentPageRecord::Leave { object, occurrence })
            .map_err(reject)?;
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
        _ => return Err("original plain page not admitted".into()),
    };
    let mut builder = linked
        .reserve_published_plain_field_with_replay_history(&page, 1, 7, 64, 64)
        .map_err(reject)?;
    loop {
        let piece = builder.publish_next_piece(&page, 2).map_err(reject)?;
        if piece.descriptor().field_done {
            break;
        }
    }
    drop(page);
    let published = builder.published_coverage(&linked).map_err(reject)?;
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
                observed_utf8_bytes: source.len() as u64,
                root_exhausted: true,
            },
        )
        .map_err(reject)?;
    assert!(builder.evict_published_piece(0).is_some());
    let admission = f.sink.command_admission().ok_or("actual C1")?;
    let binding = Arc::new(
        linked
            .transaction()
            .bind_reading(
                &admission,
                DocumentReadingOrigin {
                    root,
                    scope,
                    generation,
                    document_epoch: f.eligibility.document_epoch,
                },
            )
            .map_err(reject)?,
    );
    drop(linked);
    let calls = Arc::new(Mutex::new(None));
    let mut manager = recording_manager(calls.clone());
    okur_core::speech::SpeechOutput::set_dictionary(
        &mut manager,
        &[okur_core::dictionary::DictionaryEntry::new("skip", "")],
    );
    let evidence = Arc::new(Mutex::new(Evidence::default()));
    let owner = Owner {
        sink: f.sink.clone(),
        tx: transaction,
        binding,
        builder: Some(builder),
        end,
        source,
        context: f.context.resolved,
        manager,
        calls,
        recovery: None,
        native: None,
        backing: None,
        terminal: None,
        evidence: evidence.clone(),
    };
    let mut driver =
        FocusRouteDriver::new_reading_fixture(Box::new(focus), connection, Box::new(owner));
    let engine = Mutex::new(okur_core::ScreenReaderEngine::new(
        okur_core::VirtualCursor::new(okur_core::VirtualBuffer::from_aom(&root_header())),
        Box::new(TtsManager::silent()),
    ));
    assert!(driver.reading_ready(&admission, generation, Some(f.eligibility.document_epoch)));
    admission.publish_fixture_readiness(generation, true);
    rearm(&mut f)?;
    let id = queue_reading(&mut f)?;
    let mut records = Vec::new();
    let mut stopped = false;
    for _ in 0..1024 {
        driver.service(
            &mut f.reducer,
            &f.sink,
            &engine,
            Some(generation),
            |record| records.push(record),
        );
        let (acquired, invoked, drained) = {
            let e = evidence.lock().map_err(|_| "evidence")?;
            (e.acquisitions > 0, e.invocations > 0, e.drained)
        };
        let should_stop = match case {
            Case::Complete => false,
            Case::RetireAcquisition => acquired,
            Case::RetireNativeBacking => invoked,
        };
        if should_stop && !stopped {
            if case == Case::RetireNativeBacking {
                assert_eq!(
                    port.accounting().map_err(error)?.native_backing_bytes,
                    BACKING_BYTES
                );
                assert!(!drained);
            }
            admission.emergency_stop();
            stopped = true;
        }
        if drained {
            break;
        }
        assert!(!f.sink.is_closed(), "actual host fault");
    }
    {
        let e = evidence.lock().map_err(|_| "evidence")?;
        assert!(e.drained && e.acquisitions > 0);
        assert_eq!(e.ended, case == Case::Complete);
        assert_eq!(e.invocations, e.backing_busy);
        match case {
            Case::RetireAcquisition => {
                assert_eq!(e.installs, 0);
                assert_eq!(e.invocations, 0);
                assert!(e.completions.is_empty());
            }
            Case::RetireNativeBacking => {
                assert_eq!(e.invocations, 1);
                assert_eq!(e.cancelled, 1);
                assert_eq!(e.retired_backing_busy, 1);
                assert!(e.completions.is_empty());
            }
            Case::Complete => {
                assert!(e.invocations > 0);
                assert_eq!(e.cancelled, 0);
                assert_eq!(e.retired_backing_busy, 0);
                assert_eq!(e.demands, e.installs);
                assert_eq!(e.completions.len(), reference.lines.len());
                for (unit, line) in e.completions.iter().zip(&reference.lines) {
                    assert_eq!(unit.key, key);
                    assert_eq!(unit.object, child);
                    assert_eq!(
                        (unit.start, unit.end),
                        (line.start_offset as u64, line.end_offset as u64)
                    );
                }
            }
        }
    }
    assert_eq!(records.len(), 1);
    assert!(records
        .iter()
        .any(|r| r.id == id && r.outcome == TerminalOutcome::Completed));
    assert!(admission.accounting().balanced());
    assert_eq!(port.accounting().map_err(error)?.native_backing_bytes, 0);
    assert_eq!(port.accounting().map_err(error)?.charged_bytes, 0);
    drop((driver, port, native, storage));
    assert_eq!(f.sink.document_cache_usage().ok_or("charge")?.0, 0);
    Ok(())
}
