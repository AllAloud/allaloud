//! Hosted-only adapter using D0-approved 259aaee0 linked publication.
//! Original AX handles, actual provider fields, existing shared coverage,
//! native traversal acknowledgment, bounded directory and fresh refetch.
//! No live reader installation, generic sensitivity, input or speech.
use super::*;
use okur_core::{AomNode, Role};
use okur_runtime::events::document_publication::*;
use xa11y_macos::{FixtureRichRoot, ReaderTextError};

const PAGE_BYTES: usize = 16 * 1024;
// Conservative known local stack/frame/metadata allowance, not a bound
// on the provider or opaque AX/CF allocations. Direct scratch is used
// for structured headers; never spend a converted subordinate pool too.
const SCRATCH_BYTES: usize = 16 * 1024;
const OWNER_BYTES: usize = 1024;
// Distinct raw-page fixture only: this owned allocation carries the
// original subordinate lease in its final backing owner. No direct scratch
// header accounting is used with this converted pool.
struct NativeUtf16Backing {
    units: [u16; 128],
    _lease: Arc<DocumentScratchLease>,
}

fn native_scratch_backing(
    sink: &EventSink,
    t: &mut DocumentTransaction,
    key: DocumentTransferKey,
    reader: &ReaderSession,
    receipt: &ReaderObservationReceipt,
    original: &dyn Fn() -> bool,
    cancel_before_admission: bool,
) -> Result<(), ErrorCode> {
    let allowance = DocumentPageAllowance::new(0, PAGE_BYTES)?;
    let mut credit = t
        .reserve_page_with_scratch(allowance, SCRATCH_BYTES)
        .map_err(native_error)?;
    let pool = credit.scratch_pool().map_err(native_error)?;
    let (_, usable) = pool.usage();
    if pool.try_reserve(usable).err() != Some(DocumentAdmissionError::WouldBlock) {
        return Err(ErrorCode::Fault);
    }
    // Actual caller-owned UTF-16 allocation plus conservative Arc metadata.
    // The shared API charges lease metadata separately. Local metadata and
    // temporary native handle slots use their own child of the SAME pool.
    let backing_bytes =
        std::mem::size_of::<NativeUtf16Backing>() + 2 * std::mem::size_of::<usize>() + 32;
    let lease = pool.try_reserve(backing_bytes).map_err(native_error)?;
    let mut backing = Arc::new(NativeUtf16Backing {
        units: [0; 128],
        _lease: lease,
    });
    let temporary = pool.try_reserve(8192).map_err(native_error)?;
    let header = DocumentPageHeader {
        key,
        sequence: credit.request().sequence,
        requested: credit.request().continuation,
        next: Some(DocumentContinuation {
            key,
            id: ContinuationId::FIRST,
            native_range: None,
        }),
    };
    let mut acquired = credit.allocate_bytes(384).map_err(native_error)?;
    let (written, units) = {
        let (credit, destination) = acquired.native_destination().map_err(native_error)?;
        let guard = || original() && credit.validate().is_ok() && temporary.validate().is_ok();
        let root = reader
            .fixture_bind_rich_root(receipt, guard)
            .map_err(native)
            .map_err(native_error)?;
        let backing = Arc::get_mut(&mut backing).ok_or(ErrorCode::Fault)?;
        let result = root
            .paragraph_into_with_scratch(1, destination, &mut backing.units, guard)
            .map_err(native)
            .map_err(native_error)?;
        drop(root);
        if !guard() {
            return Err(ErrorCode::Stale);
        }
        result
    };
    drop(temporary);
    acquired.set_reply_len(written).map_err(native_error)?;
    let original_text = acquired.text().map_err(native_error)?;
    if original_text != EXPECTED[1]
        || original_text.encode_utf16().count() != units
        || !backing
            .units
            .get(..units)
            .is_some_and(|slice| slice.iter().copied().eq(original_text.encode_utf16()))
    {
        return Err(ErrorCode::Fault);
    }
    // Retain the actual storage, not a synthetic lease or a copy of its
    // native units. All clones of this backing share the exact same lease.
    let retained_backing = backing.clone();
    if !Arc::ptr_eq(&backing, &retained_backing) {
        return Err(ErrorCode::Fault);
    }
    drop(backing);
    let retained_page = if cancel_before_admission {
        if !t.cancellation().cancel() {
            return Err(ErrorCode::Fault);
        }
        match t.accept_bytes(&header, 0, acquired) {
            PageAcceptance::Rejected(DocumentAdmissionError::Stale) => None,
            _ => return Err(ErrorCode::Fault),
        }
    } else {
        match t.accept_bytes(&header, 0, acquired) {
            PageAcceptance::Accepted(page) => Some(page),
            _ => return Err(ErrorCode::Fault),
        }
    };
    if pool.validate() != Err(DocumentAdmissionError::Stale)
        || pool.try_reserve(1).err() != Some(DocumentAdmissionError::Stale)
    {
        return Err(ErrorCode::Fault);
    }
    let expected_rejection = if cancel_before_admission {
        DocumentAdmissionError::Stale
    } else {
        DocumentAdmissionError::WouldBlock
    };
    if t.reserve_page(allowance).err() != Some(expected_rejection) {
        return Err(ErrorCode::Fault);
    }
    let held = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    drop(pool);
    if sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0 != held {
        return Err(ErrorCode::Fault);
    }
    // The actual allocation remains readable locally while the parent
    // is retired, but cannot authorize another acquisition or publication.
    if !retained_backing
        .units
        .get(..units)
        .is_some_and(|slice| slice.iter().copied().eq(EXPECTED[1].encode_utf16()))
    {
        return Err(ErrorCode::Fault);
    }
    drop(retained_backing);
    let drained = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    if held.checked_sub(drained) != Some(SCRATCH_BYTES) {
        return Err(ErrorCode::Fault);
    }
    if cancel_before_admission {
        if t.terminal() != Some(DocumentTerminal::Cancelled)
            || t.reserve_page(allowance).err() != Some(DocumentAdmissionError::Stale)
        {
            return Err(ErrorCode::Fault);
        }
    } else {
        if !original() {
            return Err(ErrorCode::Stale);
        }
        let next = t.reserve_page(allowance).map_err(native_error)?;
        if next.request().sequence != Sequence::FIRST.checked_next().ok_or(ErrorCode::Fault)?
            || next.request().continuation != header.next
        {
            return Err(ErrorCode::Fault);
        }
        drop(next);
    }
    drop(retained_page);
    println!(
        r#"{{"event":"doc_p01_ax_scratch_backing","cancelled":{cancel_before_admission},"actual_utf16_units":{units},"actual_backing_bytes":{backing_bytes},"scratch_released":{},"last_backing_drained":true,"original_worker_exclusion":true,"closed_pool_rejects":true}}"#,
        held - drained
    );
    Ok(())
}

const EXPECTED: [&str; 3] = ["First paragraph.", "A😀e\u{301} אב", "Last paragraph."];

fn native(error: ReaderTextError) -> DocumentAdmissionError {
    eprintln!("Linked rich native acquisition: {error:?}");
    match error {
        ReaderTextError::PermissionDenied | ReaderTextError::Protected => {
            DocumentAdmissionError::Protected
        }
        ReaderTextError::Stale | ReaderTextError::Unavailable | ReaderTextError::Missing => {
            DocumentAdmissionError::Stale
        }
        ReaderTextError::Unsupported => DocumentAdmissionError::Unsupported,
        _ => DocumentAdmissionError::InvalidChunk,
    }
}

struct NativeCursor<'a> {
    root: Option<FixtureRichRoot<'a>>,
    next: usize,
    pending: Option<DocumentPageHeader>,
    sink: &'a EventSink,
    dropped: &'a std::cell::Cell<bool>,
    charged_drop: &'a std::cell::Cell<Option<usize>>,
}

impl NativeTraversalCommit for NativeCursor<'_> {
    fn commit_accepted(
        &mut self,
        header: &DocumentPageHeader,
    ) -> Result<(), DocumentAdmissionError> {
        // Local cursor update only. Never issue a native query from commit.
        if self.pending != Some(*header)
            || self
                .root
                .as_ref()
                .is_none_or(|root| self.next >= root.extent())
        {
            return Err(DocumentAdmissionError::Stale);
        }
        self.next += 1;
        self.pending = None;
        Ok(())
    }
}

impl Drop for NativeCursor<'_> {
    fn drop(&mut self) {
        // Release the actual retained native root while the original
        // traversal wrapper still owns its cache reservation. Measure
        // after native release, not merely at the start of Drop.
        drop(self.root.take());
        self.charged_drop
            .set(self.sink.document_cache_usage().map(|usage| usage.0));
        self.dropped.set(true);
    }
}

fn enter(
    object: ObjectRef,
    parent: Option<ObjectRef>,
    ordinal: u64,
    occurrence: u64,
    children: u64,
    text: bool,
) -> DocumentPageRecord {
    DocumentPageRecord::Enter(DocumentNodeEnter {
        position: DocumentNodePosition {
            object,
            parent,
            ordinal,
        },
        occurrence,
        parent_occurrence: parent.map(|_| 0),
        known_children: Some(children),
        fields: DocumentFieldDeclarations {
            name: DocumentFieldPresence::Absent,
            text: if text {
                DocumentFieldPresence::Present
            } else {
                DocumentFieldPresence::Absent
            },
            value: DocumentFieldPresence::Absent,
        },
    })
}

pub(super) fn run(
    sink: &EventSink,
    active: &AtomicBool,
    exit: &ExitSender,
) -> Result<FixtureCompletion, ErrorCode> {
    let pid = std::env::var("ALLALOUD_DOC_P01_FIXTURE_PID")
        .ok()
        .and_then(|v| v.parse::<i32>().ok())
        .filter(|v| *v > 0)
        .ok_or(ErrorCode::Stale)?;
    let directory = std::env::var_os("ALLALOUD_DOC_P01_FIXTURE_DIRECTORY")
        .map(std::path::PathBuf::from)
        .ok_or(ErrorCode::Stale)?;
    if !xa11y_macos::reader_accessibility_trusted() {
        println!(
            r#"{{"event":"doc_p01_ax_linked_rich","status":"BLOCKED","permission":"accessibility"}}"#
        );
        exit.send(ExitReason::Interrupted);
        return Ok(FixtureCompletion::Interrupted);
    }
    let revision_control =
        std::env::var("ALLALOUD_DOC_P01_FIXTURE_MODE").as_deref() == Ok("linked-revision");
    let journal = directory.join("rich-revision");
    let witness = format!("{pid}:linked-rich:1");
    let started = Instant::now();
    let policy = || {
        active.load(Ordering::Acquire)
            && !sink.is_closed()
            && started.elapsed() < Duration::from_secs(18)
            && xa11y_macos::reader_accessibility_trusted()
            && !secure_input()
            && xa11y_macos::reader_application_matches(pid, &["org.allaloud.validation"])
            && xa11y_macos::reader_frontmost_pid() == Some(pid)
            && fixture_journal_matches(&journal, witness.as_bytes())
            && !secure_input()
    };
    let mut reader = ReaderSession::new().map_err(|_| ErrorCode::NativeFailure)?;
    let receipt = loop {
        if started.elapsed() >= Duration::from_secs(5) {
            return Err(ErrorCode::Deadline);
        }
        if policy() {
            match reader.structure_observation_for_pid_guarded(pid, policy) {
                Ok(receipt) => break receipt,
                Err(ReaderTextError::Unsupported) => return Err(ErrorCode::Unsupported),
                Err(_) => {}
            }
        }
        reader.wait(Duration::from_millis(25));
    };
    let original = || policy() && reader.observation_unrevoked(&receipt);
    if !reader.revalidate_observation(&receipt, original) {
        return Err(ErrorCode::Stale);
    }
    // Only this controlled provider's original independently authored
    // fixture revision and native structural receipt authorize this map.
    // The first actual native root acquisition must validate the document
    // role, identifier, parent and extent before any page is admitted.
    let scope = Scope {
        session: SessionId::FIRST,
        provider: Some(ProviderInstanceId::FIRST),
        process: Some(ProcessIncarnation::FIRST),
        window: Some(WindowIncarnation::FIRST),
        root: Some(RootIncarnation::FIRST),
        document: Some(DocumentGeneration::FIRST),
        focus: Some(FocusGeneration::FIRST),
    };
    let root = ObjectRef {
        scope: ObjectScope {
            session: scope.session,
            provider: ProviderInstanceId::FIRST,
            process: ProcessIncarnation::FIRST,
            window: WindowIncarnation::FIRST,
            root: scope.root,
            generation: ObjectGeneration::FIRST,
        },
        token: ObjectToken::FIRST,
    };
    let revision = RevisionRef {
        object: root,
        revision: Revision::FIRST,
    };
    let resolved = ScopeState {
        scope,
        object: Some(root),
        revision: Some(revision),
        text_revision: None,
    };
    let context = LiveContext {
        resolved,
        permission: Permission::Granted,
        sensitivity: Sensitivity::Ordinary,
        editable: Fact::Known(false),
        health: ProviderHealth::Healthy,
    };
    let generation =
        sink.publish_live_contexts(sink.live_generation().ok_or(ErrorCode::Stale)?, &[context])?;
    let epoch = sink.document_epoch().current();
    let source = SourceRef {
        session: scope.session,
        provider: scope.provider,
        source: SourceId::FIRST,
    };
    sink.register_live_source(generation, source)?;
    let _owner = sink
        .native_broker()
        .register_owner(ProviderInstanceId::FIRST)?;
    let key = DocumentTransferKey {
        source,
        scope,
        root: revision,
        transfer: RequestId::FIRST,
        source_sequence: SourceSequence::FIRST,
    };
    let mut t = sink
        .begin_document_transfer(
            DocumentBegin {
                key,
                snapshot: DocumentSnapshot::Full,
                known_nodes: None,
            },
            None,
            generation,
            epoch,
        )
        .map_err(native_error)?;
    let scratch_mode = std::env::var("ALLALOUD_DOC_P01_FIXTURE_MODE").ok();
    if matches!(
        scratch_mode.as_deref(),
        Some("linked-scratch" | "linked-scratch-cancel")
    ) {
        let cancelled = scratch_mode.as_deref() == Some("linked-scratch-cancel");
        let result =
            native_scratch_backing(sink, &mut t, key, &reader, &receipt, &original, cancelled);
        if result.is_err() {
            reader.retire_observation(&receipt);
            t.terminate(DocumentTerminal::Failed(ErrorCode::Fault));
            sink.invalidate_live(LiveInvalidation::DocumentRetired);
        } else if !cancelled && !t.terminate(DocumentTerminal::Cancelled) {
            return Err(ErrorCode::Fault);
        }
        let terminal_once = t
            .terminal()
            .is_some_and(|terminal| terminal != DocumentTerminal::Complete)
            && !t.terminate(DocumentTerminal::Cancelled);
        drop(t);
        if !terminal_once
            || !sink
                .document_cache_usage()
                .is_some_and(|usage| usage.0 == 0)
            || !sink.ingress_bytes().is_some_and(|usage| usage.0 == 0)
        {
            return Err(ErrorCode::Fault);
        }
        result?;
        println!(
            r#"{{"event":"doc_p01_ax_scratch_backing","status":"PASS","cancelled":{cancelled},"terminal_once":true,"cache_drained":true,"ingress_drained":true,"live_install":false}}"#
        );
        exit.send(ExitReason::Interrupted);
        return Ok(FixtureCompletion::Interrupted);
    }
    let result = (|| {
        let allowance = DocumentPageAllowance::new(2, PAGE_BYTES)?;
        let mut dir = t.reserve_directory(3).map_err(native_error)?;
        let mut assembly = dir.reserve_closed_assembly(&t).map_err(native_error)?;
        let mut storage = t.reserve_coverage_storage(4).map_err(native_error)?;
        let owner_allowance =
            DocumentTraversalAllowance::new(OWNER_BYTES, 1).map_err(native_error)?;
        let permit = t
            .reserve_native_traversal(owner_allowance)
            .map_err(native_error)?;
        let dropped = std::cell::Cell::new(false);
        let charged_drop = std::cell::Cell::new(None);
        let mut consumer = storage.start_linked(&mut t).map_err(native_error)?;
        let mut permit = Some(permit);
        let mut traversal = None;
        let mut next_token = root.token;
        let mut source_bytes = 0u64;
        let mut final_sequence = Sequence::FIRST;
        let mut observed_extent = 0usize;
        let mut continuation = ContinuationId::FIRST;
        for (ordinal, expected) in EXPECTED.iter().enumerate() {
            if !original() || !reader.revalidate_observation(&receipt, original) {
                return Err(ErrorCode::Stale);
            }
            // Same generation heartbeat only from the original verified
            // provider. The shared API rejects expired or replaced authority.
            if sink.publish_live_contexts(generation, &[context])? != generation {
                return Err(ErrorCode::Stale);
            }
            let credit = consumer
                .reserve_page(allowance, SCRATCH_BYTES)
                .map_err(native_error)?;
            if let Some(permit) = permit.take() {
                let owner = permit
                    .bind(&credit, |_| {
                        Ok(NativeCursor {
                            root: Some(
                                reader
                                    .fixture_bind_rich_root(&receipt, || {
                                        original() && credit.validate().is_ok()
                                    })
                                    .map_err(native)?,
                            ),
                            next: 0,
                            pending: None,
                            sink,
                            dropped: &dropped,
                            charged_drop: &charged_drop,
                        })
                    })
                    .map_err(native_error)?;
                traversal = Some(owner);
            }
            let traversal = traversal.as_mut().ok_or(ErrorCode::Fault)?;
            let request = credit.request();
            let last = ordinal + 1 == EXPECTED.len();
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
            let mut acquired = credit.allocate_bytes(384).map_err(native_error)?;
            let (written, units) = {
                let (credit, destination) = acquired.native_destination().map_err(native_error)?;
                let guard = || original() && credit.validate().is_ok();
                let cursor = traversal.native_mut(credit).map_err(native_error)?;
                if cursor.next != ordinal || cursor.pending.is_some() {
                    return Err(ErrorCode::Fault);
                }
                let root = cursor.root.as_ref().ok_or(ErrorCode::Fault)?;
                observed_extent = root.extent();
                let result = root
                    .paragraph_into(ordinal, destination, guard)
                    .map_err(native)
                    .map_err(native_error)?;
                if !guard() {
                    return Err(ErrorCode::Stale);
                }
                cursor.pending = Some(header);
                traversal.validate_page(credit).map_err(native_error)?;
                result
            };
            acquired.set_reply_len(written).map_err(native_error)?;
            if acquired.text().map_err(native_error)? != *expected {
                return Err(ErrorCode::Fault);
            }
            source_bytes += u64::try_from(written).map_err(|_| ErrorCode::Fault)?;
            next_token = next_token.checked_next().ok_or(ErrorCode::Fault)?;
            let object = ObjectRef {
                token: next_token,
                ..root
            };
            let occurrence = u64::try_from(ordinal + 1).map_err(|_| ErrorCode::Fault)?;
            let mut page = acquired.allocate_records(5).map_err(native_error)?;
            page.reserve_aom_headers(if ordinal == 0 { 2 } else { 1 })
                .map_err(native_error)?;
            if ordinal == 0 {
                page.push(enter(root, None, 0, 0, observed_extent as u64, false))
                    .map_err(native_error)?;
                page.push_aom_header(DocumentAomHeader {
                    occurrence: 0,
                    object: root,
                    node: AomNode::new(0, Role::Document),
                })
                .map_err(native_error)?;
            }
            page.push(enter(
                object,
                Some(root),
                ordinal as u64,
                occurrence,
                0,
                true,
            ))
            .map_err(native_error)?;
            page.push(DocumentPageRecord::Fragment {
                object,
                occurrence,
                field: DocumentTextField::Text,
                utf8_start: 0,
                coordinate: FragmentCoordinate::Numeric {
                    unit: OffsetUnit::Utf16,
                    start: 0,
                    end: units as u64,
                },
                page_start: 0,
                page_end: written,
                last: true,
                native_continuity_attested: false,
            })
            .map_err(native_error)?;
            page.push_aom_header(DocumentAomHeader {
                occurrence,
                object,
                node: AomNode::new(ordinal + 1, Role::Paragraph),
            })
            .map_err(native_error)?;
            page.push(DocumentPageRecord::Leave { object, occurrence })
                .map_err(native_error)?;
            if last {
                page.push(DocumentPageRecord::Leave {
                    object: root,
                    occurrence: 0,
                })
                .map_err(native_error)?;
            }
            if !original() {
                return Err(ErrorCode::Stale);
            }
            match consumer.stage(header, page) {
                StructuredStage::Ready => {}
                StructuredStage::Rejected(error) => return Err(native_error(error)),
                StructuredStage::Retry(_) => return Err(ErrorCode::Busy),
            }
            let page = match consumer.accept_pending() {
                StructuredAdmission::Accepted(page) => page,
                StructuredAdmission::Rejected(error) => return Err(native_error(error)),
                StructuredAdmission::Retry => return Err(ErrorCode::Busy),
            };
            let ack = page.traversal_receipt().ok_or(ErrorCode::Fault)?;
            if ack.header() != header {
                return Err(ErrorCode::Fault);
            }
            traversal.acknowledge_accepted(ack).map_err(native_error)?;
            if traversal.acknowledge_accepted(ack) != Err(DocumentAdmissionError::Stale) {
                return Err(ErrorCode::Fault);
            }
            assembly
                .prepare(consumer.transaction(), &mut dir, &page)
                .map_err(native_error)?;
            drop(page);
            match assembly.install(consumer.transaction(), &mut dir) {
                ClosedBlockInstallation::Installed { retired } => drop(retired),
                _ => return Err(ErrorCode::Fault),
            }
            let offset = if ordinal == 0 { 0 } else { occurrence };
            let pin = match dir
                .lookup(consumer.transaction(), offset)
                .map_err(native_error)?
            {
                DocumentWindowLookup::Resident(pin) => pin,
                _ => return Err(ErrorCode::Fault),
            };
            if !pin.buffer().text.contains(expected) {
                return Err(ErrorCode::Fault);
            }
            final_sequence = header.sequence;
            continuation = continuation.checked_next().ok_or(ErrorCode::Fault)?;
            println!(
                r#"{{"event":"doc_p01_ax_linked_page","ordinal":{ordinal},"native_utf16":{units},"bytes":{written},"admitted":true,"acknowledged":true,"resident":true}}"#
            );
        }
        let structural = consumer.accepted_coverage().map_err(native_error)?;
        let coverage = assembly
            .coverage(consumer.transaction(), structural)
            .map_err(native_error)?;
        if coverage.nodes() != 4
            || coverage.source_utf8_bytes() != source_bytes
            || observed_extent != 3
            || dropped.get()
        {
            return Err(ErrorCode::Fault);
        }
        let cache_before_drop = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
        drop(traversal);
        let cache_after_drop = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
        let charged_after_native_release = charged_drop.get().ok_or(ErrorCode::Fault)?;
        if !dropped.get()
            || charged_after_native_release != cache_before_drop
            || cache_before_drop
                .checked_sub(cache_after_drop)
                .is_none_or(|bytes| bytes < OWNER_BYTES)
        {
            return Err(ErrorCode::Fault);
        }
        println!(
            r#"{{"event":"doc_p01_ax_linked_owner_drain","cache_before":{cache_before_drop},"cache_after_native_release":{charged_after_native_release},"cache_after_owner_drop":{cache_after_drop},"native_drop_before_charge":true}}"#
        );
        // End only after actual final native query observed original extent,
        // exact accepted final acknowledgment, and owner root release.
        if !reader.revalidate_observation(&receipt, original) {
            return Err(ErrorCode::Stale);
        }
        let end = assembly
            .confirm_provider_end(
                consumer.transaction(),
                structural,
                ClosedProviderEndObservation {
                    source,
                    before: resolved,
                    after: resolved,
                    permission: Permission::Granted,
                    sensitivity: Sensitivity::Ordinary,
                    final_sequence,
                    observed_nodes: (observed_extent + 1) as u64,
                    observed_utf8_bytes: source_bytes,
                    root_exhausted: true,
                },
            )
            .map_err(native_error)?;
        if !matches!(
            dir.closed_coverage_status(consumer.transaction(), &end)
                .map_err(native_error)?,
            ClosedCoverageStatus::AllResident
        ) {
            return Err(ErrorCode::Fault);
        }
        // Directory demand is an exact committed descriptor, not a stored
        // native continuation. Refetch a fresh bounded native query on the
        // same registered owner/revision after the traversal has drained.
        let descriptor = dir
            .closed_descriptor(consumer.transaction(), 2)
            .map_err(native_error)?
            .ok_or(ErrorCode::Fault)?;
        let old = dir.evict(descriptor.anchor.range).ok_or(ErrorCode::Fault)?;
        match dir
            .closed_coverage_status(consumer.transaction(), &end)
            .map_err(native_error)?
        {
            ClosedCoverageStatus::Demand(actual) if actual == descriptor => {}
            _ => return Err(ErrorCode::Fault),
        }
        match dir
            .lookup(consumer.transaction(), 2)
            .map_err(native_error)?
        {
            DocumentWindowLookup::Refetch(anchor) if anchor == descriptor.anchor => {}
            _ => return Err(ErrorCode::Fault),
        }
        let request = dir
            .request_closed_refetch(consumer.transaction(), descriptor)
            .map_err(native_error)?;
        let credit = dir
            .reserve_closed_refetch(consumer.transaction(), request, allowance, SCRATCH_BYTES)
            .map_err(native_error)?;
        let guard = || original() && credit.validate().is_ok();
        if !reader.revalidate_observation(&receipt, guard) {
            return Err(ErrorCode::Stale);
        }
        let before = resolved; // same owner-local mapped scope, independently checked above
        let mut bytes = [0u8; 384];
        let native_root = reader
            .fixture_bind_rich_root(&receipt, guard)
            .map_err(native)
            .map_err(native_error)?;
        let ordinal = usize::try_from(
            descriptor
                .anchor
                .range
                .logical_start
                .checked_sub(1)
                .ok_or(ErrorCode::Fault)?,
        )
        .map_err(|_| ErrorCode::Fault)?;
        let (len, _) = native_root
            .paragraph_into(ordinal, &mut bytes, guard)
            .map_err(native)
            .map_err(native_error)?;
        drop(native_root);
        if !reader.revalidate_observation(&receipt, guard) {
            return Err(ErrorCode::Stale);
        }
        let text = std::str::from_utf8(bytes.get(..len).ok_or(ErrorCode::Fault)?)
            .map_err(|_| ErrorCode::Fault)?;
        let fresh_root = AomNode::new(0, Role::Document).with_children(vec![AomNode::new(
            ordinal + 1,
            Role::Paragraph,
        )
        .with_text(text)]);
        let pending = credit
            .finish(
                ClosedRefetchObservation {
                    source,
                    before,
                    after: resolved,
                    range: descriptor.anchor.range,
                    sensitivity: Sensitivity::Ordinary,
                },
                fresh_root,
            )
            .map_err(native_error)?;
        if !original() {
            return Err(ErrorCode::Stale);
        }
        if revision_control {
            // Hold the actual original refetch result and evicted resident
            // pin while the independent provider retires its witness.
            // No fresh provider content, no substitute page or rebind.
            let held = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
            if held == 0 {
                return Err(ErrorCode::Fault);
            }
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(directory.join("rich-revise"))
                .map_err(|_| ErrorCode::Fault)?;
            let transition = Instant::now();
            while fixture_journal_matches(&journal, witness.as_bytes()) {
                if transition.elapsed() >= Duration::from_millis(500)
                    || !active.load(Ordering::Acquire)
                    || !xa11y_macos::reader_accessibility_trusted()
                    || secure_input()
                    || xa11y_macos::reader_frontmost_pid() != Some(pid)
                {
                    return Err(ErrorCode::Stale);
                }
                reader.wait(Duration::from_millis(5));
            }
            let retirement = Instant::now();
            reader.retire_observation(&receipt);
            sink.invalidate_live(LiveInvalidation::DocumentRetired);
            if reader.observation_unrevoked(&receipt)
                || !sink.is_closed()
                || sink.live_lease(ProviderInstanceId::FIRST).is_some()
            {
                return Err(ErrorCode::Fault);
            }
            // Old pin remains charged through retirement; acceptance of
            // the prepared original refetch is prohibited after revocation.
            let retained = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
            if retained < old.retained_estimate() || retained == 0 {
                return Err(ErrorCode::Fault);
            }
            match dir.install_closed_refetch(consumer.transaction(), pending) {
                ClosedRefetchInstallation::Rejected(
                    DocumentAdmissionError::Stale | DocumentAdmissionError::Protected,
                ) => {}
                _ => return Err(ErrorCode::Fault),
            }
            if dir.lookup(consumer.transaction(), 2).is_ok() {
                return Err(ErrorCode::Fault);
            }
            let retirement_us = retirement.elapsed().as_micros();
            let revised = format!("{pid}:linked-rich:2");
            let pid_text = pid.to_string();
            while !fixture_journal_matches(&journal, revised.as_bytes())
                || !fixture_journal_matches(&directory.join("rich-revised"), pid_text.as_bytes())
            {
                if transition.elapsed() >= Duration::from_millis(500) {
                    return Err(ErrorCode::Deadline);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            drop((old, end));
            drop(consumer);
            drop(storage);
            drop(assembly);
            drop(dir);
            println!(
                r#"{{"event":"doc_p01_ax_linked_revision","same_length_revision":true,"old_refetch_rejected":true,"original_observation_retired":true,"retained_cache":{retained},"retirement_us":{retirement_us},"published":false}}"#
            );
            return Ok::<_, ErrorCode>(source_bytes);
        }
        if !matches!(
            dir.install_closed_refetch(consumer.transaction(), pending),
            ClosedRefetchInstallation::Installed
        ) {
            return Err(ErrorCode::Fault);
        }
        let restored = match dir
            .lookup(consumer.transaction(), 2)
            .map_err(native_error)?
        {
            DocumentWindowLookup::Resident(pin) => pin,
            _ => return Err(ErrorCode::Fault),
        };
        if restored.buffer().text != old.buffer().text
            || restored.range() != old.range()
            || restored.closed_position() != old.closed_position()
            || restored.buffer().lines != old.buffer().lines
            || restored.buffer().words != old.buffer().words
            || restored.buffer().paragraphs != old.buffer().paragraphs
            || restored.buffer().spans != old.buffer().spans
        {
            return Err(ErrorCode::Fault);
        }
        if !matches!(
            dir.closed_coverage_status(consumer.transaction(), &end)
                .map_err(native_error)?,
            ClosedCoverageStatus::AllResident
        ) {
            return Err(ErrorCode::Fault);
        }
        println!(
            r#"{{"event":"doc_p01_ax_linked_refetch","exact_descriptor":true,"evicted_demand":true,"text_and_coordinates_equal":true,"all_resident":true}}"#
        );
        drop((old, restored, end));
        drop(consumer);
        drop(storage);
        drop(assembly);
        drop(dir);
        Ok::<_, ErrorCode>(source_bytes)
    })();
    let bytes = match result {
        Ok(bytes) => bytes,
        Err(error) => {
            reader.retire_observation(&receipt);
            let failed = t.terminate(DocumentTerminal::Failed(error));
            let terminal = t.terminal();
            let terminal_once = terminal
                .is_some_and(|outcome| outcome != DocumentTerminal::Complete)
                && !t.terminate(DocumentTerminal::Cancelled);
            drop(t);
            sink.invalidate_live(LiveInvalidation::DocumentRetired);
            let cache_drained = sink.document_cache_usage().is_some_and(|v| v.0 == 0);
            let ingress_drained = sink.ingress_bytes().is_some_and(|v| v.0 == 0);
            let original_retired = !reader.observation_unrevoked(&receipt)
                && sink.is_closed()
                && sink.live_lease(ProviderInstanceId::FIRST).is_none();
            println!(
                r#"{{"event":"doc_p01_ax_linked_failure_cleanup","failed_terminal_set":{failed},"terminal_once":{terminal_once},"cache_drained":{cache_drained},"ingress_drained":{ingress_drained},"original_retired":{original_retired},"complete":false}}"#
            );
            if !terminal_once || !cache_drained || !ingress_drained || !original_retired {
                return Err(ErrorCode::Fault);
            }
            return Err(error);
        }
    };
    if revision_control {
        // Invalidation retires live authority but need not itself set
        // the transaction terminal at this pin. Cancel once if necessary,
        // preserve any prior non-complete terminal, reject duplicates.
        if t.terminal().is_none() && !t.terminate(DocumentTerminal::Cancelled) {
            return Err(ErrorCode::Fault);
        }
        if t.terminal()
            .is_none_or(|terminal| terminal == DocumentTerminal::Complete)
            || t.terminate(DocumentTerminal::Complete)
            || t.terminate(DocumentTerminal::Cancelled)
        {
            return Err(ErrorCode::Fault);
        }
    } else if t.terminate(DocumentTerminal::Complete) || !t.terminate(DocumentTerminal::Cancelled) {
        return Err(ErrorCode::Fault);
    }
    drop(t);
    if !sink.document_cache_usage().is_some_and(|v| v.0 == 0)
        || !sink.ingress_bytes().is_some_and(|v| v.0 == 0)
    {
        return Err(ErrorCode::Fault);
    }
    if revision_control {
        println!(
            r#"{{"event":"doc_p01_ax_linked_revision","status":"PASS","terminal_once":true,"cache_drained":true,"ingress_drained":true,"old_refetch_rejected":true,"live_install":false}}"#
        );
        return Ok(FixtureCompletion::ExpectedRevisionRetirement);
    }
    println!(
        r#"{{"event":"doc_p01_ax_linked_rich","status":"PASS","nodes":4,"pages":3,"source_bytes":{bytes},"exact_ack":true,"native_owner_drained":true,"directory_refetch":true,"cache_drained":true,"complete":false,"live_install":false}}"#
    );
    exit.send(ExitReason::Interrupted);
    Ok(FixtureCompletion::Interrupted)
}
