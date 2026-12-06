//! Windows isolated integration for D0-approved W3 259aaee0 accepted-page
//! receipt and native_destination seam. No production authority.
//! Real owned Chromium native projection, not a production permission,
//! arbitrary text/role mapping, full rich AOM, or opaque memory proof.
//! Add as child module of native_traversal_fixture in isolated review ref.
use super::*;
use crate::document_ia2_fixture::STRUCTURAL_FIELDS;
use crate::document_text_probe::{decode_fixture_utf8, MAX_PROBE_UTF16};
use okur_core::semantic_contract::{DocumentTextField, FragmentCoordinate, OffsetUnit};
use okur_runtime::events::document_publication::{
    DocumentAcquisitionRequest, NativeTraversalCommit,
};
use std::time::Instant;

const ORACLE_NODES: usize = 2048;
type Ancestor = (i32, u64, ObjectRef);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Progress {
    nodes: u64,
    fields: usize,
    bytes: u64,
    pages: usize,
    frames: usize,
    end: bool,
}

#[derive(Clone, Copy)]
enum FrameUpdate {
    Enter { depth: usize, ancestor: Ancestor },
    Leave { depth: usize },
}

#[derive(Clone, Copy)]
struct Pending {
    header: DocumentPageHeader,
    record: FixtureIa2Record,
    update: FrameUpdate,
    field_bytes: usize,
    field: bool,
}

struct Projection {
    header: DocumentPageHeader,
    structural: DocumentPageRecord,
    fragment: Option<DocumentPageRecord>,
    bytes: usize,
}

struct ChargedWalk<'a> {
    walker: Option<OwnedWalker<'a>>,
    // Both the active native identity mapping and independent bounded
    // synthetic alias oracle remain charged until this owner drains.
    ancestors: [Option<Ancestor>; DEPTH],
    seen: [i32; ORACLE_NODES],
    token: ObjectToken,
    pending: Option<Pending>,
    progress: &'a Cell<Progress>,
    drained: &'a Cell<bool>,
    sink: &'a EventSink,
    charge_floor: usize,
}

impl Drop for ChargedWalk<'_> {
    fn drop(&mut self) {
        assert!(self
            .sink
            .document_cache_usage()
            .is_some_and(|x| x.0 >= self.charge_floor));
        // No external COM ownership escapes: drop walker and inline
        // pending descendants/ancestors before W3 releases the ledger.
        drop(self.walker.take());
        assert!(self
            .sink
            .document_cache_usage()
            .is_some_and(|x| x.0 >= self.charge_floor));
        self.drained.set(true);
    }
}

impl ChargedWalk<'_> {
    fn acquire(
        &mut self,
        request: DocumentAcquisitionRequest,
        continuation: ContinuationId,
        destination: &mut [u8],
        current: &dyn Fn() -> bool,
        cancel: &okur_core::semantic_contract::CancellationToken,
    ) -> Result<Projection, String> {
        if self.pending.is_some() || !current() {
            return Err("pending or retired original native traversal".into());
        }
        let progress = self.progress.get();
        let walker = self.walker.as_mut().ok_or("native traversal drained")?;
        let record = walker
            .prepare_with_current(current)
            .map_err(failure)?
            .ok_or("unexpected native end")?;
        assert_eq!(walker.accepted_nodes(), progress.nodes);
        let absent = DocumentFieldPresence::Absent;
        let mut fragment = None;
        let mut bytes = 0usize;
        let mut field = false;
        let (structural, update) = match record {
            FixtureIa2Record::Enter(entry) => {
                assert_eq!(entry.occurrence, progress.nodes);
                let depth = entry.depth.checked_sub(1).ok_or("invalid depth")?;
                let parent = if depth == 0 {
                    assert_eq!(entry.parent_occurrence, None);
                    assert_eq!(entry.parent_native_id, None);
                    None
                } else {
                    let (id, occurrence, object) = self
                        .ancestors
                        .get(depth - 1)
                        .and_then(|value| *value)
                        .ok_or("missing original parent")?;
                    assert_eq!(entry.parent_native_id, Some(id));
                    assert_eq!(entry.parent_occurrence, Some(occurrence));
                    Some(object)
                };
                let index = usize::try_from(progress.nodes).map_err(failure)?;
                assert!(!self
                    .seen
                    .get(..index)
                    .ok_or("fixture oracle exhausted")?
                    .contains(&entry.native_id));
                assert!(self.seen.get(index).is_some());
                let token = if progress.nodes == 0 {
                    self.token
                } else {
                    self.token.checked_next().ok_or("token exhausted")?
                };
                let object = ObjectRef {
                    token,
                    ..request.key.root.object
                };
                field = entry.role == 0x2a;
                if field {
                    let node = walker.pending_node().ok_or("original field missing")?;
                    // Exact independent ASCII field oracle; native calls
                    // still require the current original page credit.
                    // Independently derive the exact fixture bytes without
                    // allocating an extra String on each acquired page.
                    let mut expected = *b"field-0000";
                    let mut ordinal = progress.fields;
                    for digit in expected.iter_mut().skip(6).rev() {
                        *digit = b'0' + u8::try_from(ordinal % 10).map_err(failure)?;
                        ordinal /= 10;
                    }
                    if ordinal != 0 {
                        return Err("fixture ordinal overflow".into());
                    }
                    let expected = std::str::from_utf8(&expected).map_err(failure)?;
                    let extent = node.text_extent(current).map_err(failure)?;
                    assert_eq!(
                        usize::try_from(extent).map_err(failure)?,
                        expected.encode_utf16().count()
                    );
                    let reply = node.read_utf16_range(0, extent, current).map_err(failure)?;
                    assert!(reply.iter().copied().eq(expected.encode_utf16()));
                    let stats =
                        decode_fixture_utf8(&reply, destination, cancel).map_err(failure)?;
                    bytes = stats.utf8_bytes;
                    assert_eq!(destination.get(..bytes), Some(expected.as_bytes()));
                    // Release provider BSTR before any admission or retry.
                    drop(reply);
                    fragment = Some(DocumentPageRecord::Fragment {
                        object,
                        occurrence: entry.occurrence,
                        field: DocumentTextField::Text,
                        utf8_start: 0,
                        coordinate: FragmentCoordinate::Numeric {
                            unit: OffsetUnit::Utf16,
                            start: 0,
                            end: stats.utf16_units as u64,
                        },
                        page_start: 0,
                        page_end: bytes,
                        last: true,
                        native_continuity_attested: false,
                    });
                }
                (
                    DocumentPageRecord::Enter(DocumentNodeEnter {
                        position: DocumentNodePosition {
                            object,
                            parent,
                            ordinal: u64::try_from(entry.ordinal).map_err(failure)?,
                        },
                        occurrence: entry.occurrence,
                        parent_occurrence: entry.parent_occurrence,
                        known_children: Some(u64::try_from(entry.child_count).map_err(failure)?),
                        fields: DocumentFieldDeclarations {
                            name: absent,
                            value: absent,
                            text: if field {
                                DocumentFieldPresence::Present
                            } else {
                                absent
                            },
                        },
                    }),
                    FrameUpdate::Enter {
                        depth,
                        ancestor: (entry.native_id, entry.occurrence, object),
                    },
                )
            }
            FixtureIa2Record::Leave {
                native_id,
                occurrence,
                depth,
            } => {
                let depth = depth.checked_sub(1).ok_or("invalid leave depth")?;
                let (id, ordinal, object) = self
                    .ancestors
                    .get(depth)
                    .and_then(|x| *x)
                    .ok_or("original ancestor missing")?;
                assert_eq!((id, ordinal), (native_id, occurrence));
                (
                    DocumentPageRecord::Leave { object, occurrence },
                    FrameUpdate::Leave { depth },
                )
            }
        };
        if !current() {
            return Err("original page retired after native acquisition".into());
        }
        let final_page = matches!(record, FixtureIa2Record::Leave { depth: 1, .. });
        let header = DocumentPageHeader {
            key: request.key,
            sequence: request.sequence,
            requested: request.continuation,
            next: (!final_page).then_some(DocumentContinuation {
                key: request.key,
                id: continuation,
                native_range: None,
            }),
        };
        self.pending = Some(Pending {
            header,
            record,
            update,
            field_bytes: bytes,
            field,
        });
        Ok(Projection {
            header,
            structural,
            fragment,
            bytes,
        })
    }
}

impl NativeTraversalCommit for ChargedWalk<'_> {
    fn commit_accepted(
        &mut self,
        header: &DocumentPageHeader,
    ) -> Result<(), DocumentAdmissionError> {
        let pending = self.pending.ok_or(DocumentAdmissionError::Stale)?;
        if pending.header != *header {
            return Err(DocumentAdmissionError::Stale);
        }
        let mut progress = self.progress.get();
        let walker = self.walker.as_mut().ok_or(DocumentAdmissionError::Stale)?;
        // The walker's original current callback is local lifecycle/lease
        // validation ONLY. No native query/reacquisition here. Release
        // on Leave is synchronous and stays charged.
        walker
            .accept(pending.record)
            .map_err(|_| DocumentAdmissionError::Stale)?;
        match pending.update {
            FrameUpdate::Enter { depth, ancestor } => {
                let slot = self
                    .ancestors
                    .get_mut(depth)
                    .ok_or(DocumentAdmissionError::InvalidChunk)?;
                if slot.is_some() {
                    return Err(DocumentAdmissionError::InvalidChunk);
                }
                *slot = Some(ancestor);
                let index = usize::try_from(progress.nodes)
                    .map_err(|_| DocumentAdmissionError::InvalidChunk)?;
                *self
                    .seen
                    .get_mut(index)
                    .ok_or(DocumentAdmissionError::InvalidChunk)? = ancestor.0;
                self.token = ancestor.2.token;
                progress.nodes = progress
                    .nodes
                    .checked_add(1)
                    .ok_or(DocumentAdmissionError::InvalidChunk)?;
            }
            FrameUpdate::Leave { depth } => {
                if self
                    .ancestors
                    .get_mut(depth)
                    .and_then(Option::take)
                    .is_none()
                {
                    return Err(DocumentAdmissionError::InvalidChunk);
                }
            }
        }
        progress.fields = progress
            .fields
            .checked_add(usize::from(pending.field))
            .ok_or(DocumentAdmissionError::InvalidChunk)?;
        progress.bytes = progress
            .bytes
            .checked_add(pending.field_bytes as u64)
            .ok_or(DocumentAdmissionError::InvalidChunk)?;
        progress.pages = progress
            .pages
            .checked_add(1)
            .ok_or(DocumentAdmissionError::InvalidChunk)?;
        progress.frames = walker.retained_frames();
        progress.end = walker.declared_end();
        if progress.nodes != walker.accepted_nodes()
            || progress.end != header.next.is_none()
            || (progress.end
                && (progress.frames != 0 || self.ancestors.iter().any(Option::is_some)))
        {
            return Err(DocumentAdmissionError::InvalidChunk);
        }
        self.pending = None;
        self.progress.set(progress);
        Ok(())
    }
}

fn acknowledged_walk(
    sink: &EventSink,
    case: OwnedStructureOrigin<'_>,
    cancel_staged: bool,
) -> Result<(), String> {
    let (context, key) = fixture_context();
    let generation = sink.publish_live_contexts(0, &[context]).map_err(failure)?;
    sink.register_live_source(generation, key.source)
        .map_err(failure)?;
    let epoch = sink.document_epoch().current();
    let cache = || {
        sink.document_cache_usage()
            .map(|x| x.0)
            .ok_or("cache unavailable")
    };
    let ingress = || {
        sink.ingress_bytes()
            .map(|x| x.0)
            .ok_or("ingress unavailable")
    };
    let baseline_cache = cache()?;
    let baseline_ingress = ingress()?;
    let mut transaction = begin(sink, generation, epoch, key)?;
    let cancel = transaction.cancellation();
    let original_local = || {
        !case.cancel.is_cancelled()
            && sink.document_epoch().current() == epoch
            && sink
                .live_lease(ProviderInstanceId::FIRST)
                .is_some_and(|lease| lease.generation == generation && lease.context == context)
    };
    let renew = || -> Result<(), String> {
        if !(case.current)() || !original_local() {
            return Err("original fixture lost".into());
        }
        if sink
            .publish_live_contexts(generation, &[context])
            .map_err(failure)?
            != generation
        {
            return Err("fixture generation changed".into());
        }
        Ok(())
    };
    let progress = Cell::new(Progress::default());
    let drained = Cell::new(false);
    let before_owner = cache()?;
    let native_bytes = std::mem::size_of::<ChargedWalk<'_>>()
        .checked_add(std::mem::size_of_val(&progress))
        .and_then(|n| n.checked_add(std::mem::size_of_val(&drained)))
        .ok_or("native ownership charge overflow")?;
    let allowance = DocumentTraversalAllowance::new(native_bytes, DEPTH).map_err(failure)?;
    let permit = transaction
        .reserve_native_traversal(allowance)
        .map_err(failure)?;
    let owner_charge = cache()?;
    assert!(owner_charge >= before_owner + native_bytes);
    let mut coverage = transaction
        .reserve_coverage_storage(DEPTH)
        .map_err(failure)?;
    let mut consumer = coverage.start_linked(&mut transaction).map_err(failure)?;
    let steady = cache()?;
    let page_allowance = DocumentPageAllowance::new(1, 32 * 1024).map_err(failure)?;
    let page_scratch = (MAX_PROBE_UTF16 * 2)
        .checked_add(std::mem::size_of::<FixtureIa2Frame>())
        .and_then(|n| n.checked_add(std::mem::size_of::<FixtureIa2Node>()))
        .and_then(|n| n.checked_add(std::mem::size_of::<Projection>() + 512))
        .ok_or("page scratch overflow")?;
    renew()?;
    let credit = consumer
        .reserve_page(page_allowance, page_scratch)
        .map_err(failure)?;
    let opening = || original_local() && (case.current)() && credit.validate().is_ok();
    let mut owner = permit
        .bind(&credit, |reserved| {
            assert_eq!(reserved, allowance);
            let root = case
                .open_original(&opening)
                .map_err(|_| DocumentAdmissionError::Stale)?;
            let walk = OwnedWalker::start_owned(root, &original_local, &opening)
                .map_err(|_| DocumentAdmissionError::Stale)?;
            Ok(ChargedWalk {
                walker: Some(walk),
                ancestors: [None; DEPTH],
                seen: [0; ORACLE_NODES],
                token: key.root.object.token,
                pending: None,
                progress: &progress,
                drained: &drained,
                sink,
                charge_floor: owner_charge,
            })
        })
        .map_err(failure)?;
    let mut credit = credit;
    let mut continuation = ContinuationId::FIRST;
    let start = Instant::now();
    let mut peak = cache()?;
    loop {
        let before = progress.get();
        // Allocate the actual reserved destination first. No second
        // native worker or detached buffer; direct borrowed page credit.
        let mut acquired = credit
            .allocate_bytes(MAX_PROBE_UTF16 * 3)
            .map_err(failure)?;
        let projection = {
            let (original_credit, destination) = acquired.native_destination().map_err(failure)?;
            let current =
                || original_local() && (case.current)() && original_credit.validate().is_ok();
            let request = original_credit.request();
            let native = owner.native_mut(original_credit).map_err(failure)?;
            native.acquire(request, continuation, destination, &current, case.cancel)?
        };
        acquired.set_reply_len(projection.bytes).map_err(failure)?;
        let mut page = acquired
            .allocate_records(if projection.fragment.is_some() { 2 } else { 1 })
            .map_err(failure)?;
        page.push(projection.structural).map_err(failure)?;
        if let Some(fragment) = projection.fragment {
            page.push(fragment).map_err(failure)?;
        }
        let mut staged = false;
        let mut unstaged = Some(page);
        for _ in 0..8 {
            let original = unstaged.take().ok_or("original staged page missing")?;
            match consumer.stage(projection.header, original) {
                StructuredStage::Ready => {
                    staged = true;
                    break;
                }
                StructuredStage::Retry(original) => {
                    unstaged = Some(original);
                    std::thread::yield_now();
                }
                StructuredStage::Rejected(reason) => return Err(failure(reason)),
            }
        }
        if !staged {
            return Err("native linked stage remained busy".into());
        }
        peak = peak.max(cache()?);
        assert_eq!(progress.get(), before);
        assert_eq!(
            consumer.accepted_coverage().err(),
            Some(DocumentAdmissionError::InvalidChunk)
        );
        if cancel_staged && projection.fragment.is_some() {
            let held = cache()?;
            assert!(cancel.cancel());
            assert_eq!(cache()?, held);
            assert_eq!(owner.terminal(), Some(DocumentTerminal::Cancelled));
            let _ = case.cancel.cancel();
            assert!(matches!(
                consumer.accept_pending(),
                StructuredAdmission::Rejected(DocumentAdmissionError::Stale)
            ));
            assert_eq!(progress.get(), before);
            assert!(!progress.get().end);
            assert!(!drained.get());
            break;
        }
        let mut accepted = None;
        for _ in 0..8 {
            match consumer.accept_pending() {
                StructuredAdmission::Accepted(page) => {
                    accepted = Some(page);
                    break;
                }
                StructuredAdmission::Retry => {
                    assert_eq!(progress.get(), before);
                    std::thread::yield_now();
                }
                StructuredAdmission::Rejected(reason) => return Err(failure(reason)),
            }
        }
        let retained = accepted.ok_or("native linked acceptance remained busy")?;
        assert_eq!(retained.header(), projection.header);
        assert_eq!(retained.bytes().len(), projection.bytes);
        let receipt = retained
            .traversal_receipt()
            .ok_or("actual admitted receipt missing")?;
        // Native evidence must remain original; do not create a newer
        // root/ticket merely because the page was accepted.
        if !(case.current)() {
            return Err("fixture changed before acknowledgement".into());
        }
        let mut acknowledged = false;
        for _ in 0..8 {
            match owner.acknowledge_accepted(receipt) {
                Ok(()) => {
                    acknowledged = true;
                    break;
                }
                Err(DocumentAdmissionError::WouldBlock) => std::thread::yield_now(),
                Err(reason) => return Err(failure(reason)),
            }
        }
        if !acknowledged {
            return Err("native acknowledgement remained busy".into());
        }
        assert_eq!(
            owner.acknowledge_accepted(receipt),
            Err(DocumentAdmissionError::Stale)
        );
        drop(retained);
        assert_eq!(ingress()?, baseline_ingress);
        assert_eq!(cache()?, steady);
        assert!(!drained.get());
        if projection.header.next.is_none() {
            let final_state = progress.get();
            assert!(final_state.end);
            assert_eq!(final_state.frames, 0);
            assert_eq!(final_state.fields, STRUCTURAL_FIELDS);
            assert_eq!(
                final_state.bytes,
                (STRUCTURAL_FIELDS * "field-0000".len()) as u64
            );
            let accepted_coverage = consumer.accepted_coverage().map_err(failure)?;
            assert_eq!(
                accepted_coverage.final_sequence(),
                projection.header.sequence
            );
            let proof = accepted_coverage.proof();
            assert_eq!(proof.key(), key);
            assert_eq!(proof.nodes(), final_state.nodes);
            assert_eq!(proof.utf8_bytes(), final_state.bytes);
            println!("DOC-P01 acknowledged native projection nodes={} fields={} bytes={} pages={} native_reserved={} peak_cache={} elapsed_us={}",
                final_state.nodes, final_state.fields, final_state.bytes, final_state.pages, native_bytes, peak, start.elapsed().as_micros());
            break;
        }
        continuation = continuation
            .checked_next()
            .ok_or("continuation exhausted")?;
        renew()?;
        credit = consumer
            .reserve_page(page_allowance, page_scratch)
            .map_err(failure)?;
    }
    drop(consumer);
    assert!(!transaction.terminate(DocumentTerminal::Complete));
    drop(coverage);
    drop(cancel);
    drop(transaction);
    assert!(cache()? >= owner_charge);
    assert!(!drained.get());
    drop(owner);
    assert!(drained.get());
    assert_eq!(cache()?, baseline_cache);
    assert_eq!(ingress()?, baseline_ingress);
    sink.invalidate_live(okur_runtime::events::LiveInvalidation::DocumentRetired);
    assert!(sink.is_closed());
    Ok(())
}

struct AcknowledgedSource {
    complete: Arc<AtomicBool>,
    cancel_staged: bool,
}
impl EventSource for AcknowledgedSource {
    fn start(&mut self, sink: EventSink) -> Result<(), RuntimeError> {
        with_owned_structure_origin(|case| acknowledged_walk(&sink, case, self.cancel_staged))
            .map_err(RuntimeError::EventSource)?;
        self.complete.store(true, Ordering::Release);
        Ok(())
    }
    fn stop(&mut self) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn is_active(&self) -> bool {
        false
    }
}
async fn run_acknowledged(cancel_staged: bool) -> Result<(), String> {
    use okur_core::settings::{Settings, Synthesizer};
    use okur_core::settings_layers::SettingsLayers;
    use okur_core::{AomNode, Role, VirtualBuffer};
    let mut settings = Settings::default();
    settings.voice.synthesizer = Synthesizer::NoSpeech;
    let complete = Arc::new(AtomicBool::new(false));
    let hook_started = Arc::new(AtomicBool::new(false));
    let platform = Platform {
        keyboard_hook: Box::new(NeverStartHook(hook_started.clone())),
        event_source: Box::new(AcknowledgedSource {
            complete: complete.clone(),
            cancel_staged,
        }),
        synthesizers: Arc::new(SilentSynthesizers),
        ui_spawner: Box::new(NoUi),
        actions: None,
        clock: None,
        sounds: None,
        start_options: None,
    };
    let config = Config {
        layers: SettingsLayers::with_global(&settings),
        settings,
        settings_folder: None,
        first_start: false,
        speech_log: None,
        buffer: VirtualBuffer::from_aom(&AomNode::new(0, Role::Document)),
        is_fixture: false,
        console: false,
    };
    let result = okur_runtime::host::run(platform, config, Exits::new()).await;
    assert!(
        complete.load(Ordering::Acquire),
        "acknowledged native fixture incomplete: {result:?}"
    );
    assert!(!hook_started.load(Ordering::Acquire));
    match result {
        Err(RuntimeError::EventSource(message))
            if message == "Accessibility ingress faulted during startup" =>
        {
            Ok(())
        }
        other => Err(format!("expected exact isolated retirement: {other:?}")),
    }
}
#[tokio::test(flavor = "current_thread")]
async fn chromium_ia2_charged_final_acknowledgement() -> Result<(), String> {
    run_acknowledged(false).await
}
#[tokio::test(flavor = "current_thread")]
async fn chromium_ia2_charged_staged_child_cancellation() -> Result<(), String> {
    run_acknowledged(true).await
}
