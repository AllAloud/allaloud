//! Isolated W3 cbe8b4e3 linked-consumer proposal, not a new common pin.
//! Projection is explicitly all native structural occurrences plus the
//! controlled textarea text fields. Name/value and other native text are
//! outside this fixture projection; no full semantic document claim.
//! The fixed test stack and identity oracle are not a production retained
//! native handle ledger. Opaque COM storage remains unqualified.

use super::*;
use crate::document_ia2_fixture::{with_owned_structure, OwnedStructure, STRUCTURAL_FIELDS};
use crate::document_text_probe::{decode_fixture_utf8, MAX_PROBE_UTF16};
use okur_core::semantic_contract::{
    ContinuationId, DocumentContinuation, DocumentFieldDeclarations, DocumentFieldPresence,
    DocumentNodeEnter, DocumentNodePosition, DocumentPageHeader, DocumentTextField,
    FragmentCoordinate, OffsetUnit,
};
use okur_runtime::events::document_publication::{
    DocumentPageRecord, StructuredAdmission, StructuredStage,
};
use xa11y_windows::ia2::{FixtureIa2Frame, FixtureIa2Record, FixtureIa2Walker};

const DEPTH: usize = 16;
const MAX_FIXTURE_OCCURRENCES: usize = 2048;

fn linked_walk(
    sink: &EventSink,
    case: OwnedStructure<'_>,
    cancel_staged: bool,
) -> Result<(), String> {
    let (context, key) = fixture_context();
    let generation = sink.publish_live_contexts(0, &[context]).map_err(failure)?;
    sink.register_live_source(generation, key.source)
        .map_err(failure)?;
    let epoch = sink.document_epoch().current();
    let baseline_cache = sink.document_cache_usage().ok_or("cache unavailable")?.0;
    let baseline_ingress = sink.ingress_bytes().ok_or("ingress unavailable")?.0;
    let mut transaction = begin(sink, generation, epoch, key)?;
    let cancellation = transaction.cancellation();
    let mut coverage = transaction
        .reserve_coverage_storage(DEPTH)
        .map_err(failure)?;
    let mut consumer = coverage.start_linked(&mut transaction).map_err(failure)?;
    let allowance = DocumentPageAllowance::new(1, 32 * 1024).map_err(failure)?;

    let mut frames: [Option<FixtureIa2Frame>; DEPTH] = std::array::from_fn(|_| None);
    let mut ancestors: [Option<(i32, u64, ObjectRef)>; DEPTH] = [None; DEPTH];
    // Independent fixture alias oracle, not production object registry.
    let mut seen = [0i32; MAX_FIXTURE_OCCURRENCES];
    let scratch = std::mem::size_of_val(&frames)
        .checked_add(std::mem::size_of_val(&ancestors))
        .and_then(|n| n.checked_add(std::mem::size_of_val(&seen)))
        .and_then(|n| n.checked_add(MAX_PROBE_UTF16 * 2 + 256))
        .ok_or("scratch overflow")?;
    let current = || {
        (case.current)()
            && !case.cancel.is_cancelled()
            && sink.document_epoch().current() == epoch
            && sink
                .live_lease(ProviderInstanceId::FIRST)
                .is_some_and(|lease| lease.generation == generation && lease.context == context)
    };
    let renew = || -> Result<(), String> {
        if !current() {
            return Err("original fixture retired or expired".into());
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

    let mut token = key.root.object.token;
    let mut next_continuation = ContinuationId::FIRST;
    let mut fields = 0usize;
    let mut nodes = 0usize;
    let mut bytes = 0u64;
    let mut pages = 0usize;
    let clock = Instant::now();
    // Native ancestor storage is fixed caller stack in this controlled
    // test. Reserve scratch before every native acquisition; a production
    // owner still requires continuous charging across page boundaries.
    renew()?;
    let mut credit = consumer.reserve_page(allowance, scratch).map_err(failure)?;
    credit.validate().map_err(failure)?;
    let mut walker = FixtureIa2Walker::start(case.root, &mut frames, &current).map_err(failure)?;
    loop {
        let request = credit.request();
        credit.validate().map_err(failure)?;
        let record = walker
            .prepare()
            .map_err(failure)?
            .ok_or("unexpected native end")?;
        let original = walker.accepted_nodes();
        let is_field = matches!(record, FixtureIa2Record::Enter(entry) if entry.role == 0x2a);
        let final_page = matches!(record, FixtureIa2Record::Leave { depth: 1, .. });
        let mut acquired = credit
            .allocate_bytes(if is_field { MAX_PROBE_UTF16 * 3 } else { 0 })
            .map_err(failure)?;
        let mut fragment_len = 0;
        let mut units = 0;
        let mut object_to_enter = None;
        let absent = DocumentFieldPresence::Absent;
        let structural = match record {
            FixtureIa2Record::Enter(entry) => {
                assert_eq!(entry.occurrence, nodes as u64);
                let index = entry.depth.checked_sub(1).ok_or("invalid depth")?;
                let parent = if index == 0 {
                    assert_eq!(entry.parent_occurrence, None);
                    assert_eq!(entry.parent_native_id, None);
                    None
                } else {
                    let (id, occurrence, object) = ancestors
                        .get(index - 1)
                        .and_then(|slot| *slot)
                        .ok_or("missing original parent")?;
                    assert_eq!(entry.parent_native_id, Some(id));
                    assert_eq!(entry.parent_occurrence, Some(occurrence));
                    Some(object)
                };
                // The fixture has no aliases. Reject an unexpected repeat
                // instead of inventing distinct object identities for it.
                assert!(!seen
                    .get(..nodes)
                    .ok_or("fixture oracle exhausted")?
                    .contains(&entry.native_id));
                let slot = seen.get_mut(nodes).ok_or("fixture oracle exhausted")?;
                *slot = entry.native_id;
                if nodes != 0 {
                    token = token.checked_next().ok_or("token exhausted")?;
                }
                let object = ObjectRef {
                    token,
                    ..key.root.object
                };
                object_to_enter = Some((index, entry.native_id, entry.occurrence, object));
                if is_field {
                    let node = walker
                        .pending_node()
                        .ok_or("original pending node missing")?;
                    let current_page = || current() && acquired.validate().is_ok();
                    let expected = format!("field-{fields:04}");
                    let extent = node.text_extent(current_page).map_err(failure)?;
                    assert_eq!(extent as usize, expected.encode_utf16().count());
                    let reply = node
                        .read_utf16_range(0, extent, current_page)
                        .map_err(failure)?;
                    assert!(reply.iter().copied().eq(expected.encode_utf16()));
                    let stats = decode_fixture_utf8(&reply, acquired.bytes_mut(), case.cancel)
                        .map_err(failure)?;
                    fragment_len = stats.utf8_bytes;
                    units = stats.utf16_units as u64;
                    assert_eq!(
                        acquired.bytes_mut().get(..fragment_len),
                        Some(expected.as_bytes())
                    );
                    drop(reply);
                    acquired.set_reply_len(fragment_len).map_err(failure)?;
                }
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
                        text: if is_field {
                            DocumentFieldPresence::Present
                        } else {
                            absent
                        },
                    },
                })
            }
            FixtureIa2Record::Leave {
                native_id,
                occurrence,
                depth,
            } => {
                let (id, ordinal, object) = ancestors
                    .get(depth.checked_sub(1).ok_or("invalid leave depth")?)
                    .and_then(|slot| *slot)
                    .ok_or("unmatched leave")?;
                assert_eq!((id, ordinal), (native_id, occurrence));
                DocumentPageRecord::Leave { object, occurrence }
            }
        };
        acquired.validate().map_err(failure)?;
        let mut page = acquired
            .allocate_records(if is_field { 2 } else { 1 })
            .map_err(failure)?;
        page.push(structural).map_err(failure)?;
        if let Some((_, _, _, object)) = object_to_enter.filter(|_| is_field) {
            page.push(DocumentPageRecord::Fragment {
                object,
                field: DocumentTextField::Text,
                utf8_start: 0,
                coordinate: FragmentCoordinate::Numeric {
                    unit: OffsetUnit::Utf16,
                    start: 0,
                    end: units,
                },
                page_start: 0,
                page_end: fragment_len,
                last: true,
                native_continuity_attested: false,
            })
            .map_err(failure)?;
        }
        let header = DocumentPageHeader {
            key,
            sequence: request.sequence,
            requested: request.continuation,
            next: (!final_page).then_some(DocumentContinuation {
                key,
                id: next_continuation,
                native_range: None,
            }),
        };
        let mut staged = false;
        for _ in 0..8 {
            match consumer.stage(header, page) {
                StructuredStage::Ready => {
                    staged = true;
                    break;
                }
                StructuredStage::Retry(original_page) => {
                    page = original_page;
                    std::thread::yield_now();
                }
                StructuredStage::Rejected(error) => return Err(failure(error)),
            }
        }
        if !staged {
            return Err("linked stage remained busy".into());
        }
        assert_eq!(walker.accepted_nodes(), original);
        assert_eq!(
            consumer.accepted_coverage(),
            Err(DocumentAdmissionError::InvalidChunk)
        );
        if cancel_staged && is_field {
            let held = sink.document_cache_usage().ok_or("cache unavailable")?.0;
            assert!(held > baseline_cache);
            assert!(cancellation.cancel());
            assert_eq!(
                sink.document_cache_usage().ok_or("cache unavailable")?.0,
                held
            );
            let _ = case.cancel.cancel();
            assert!(matches!(
                consumer.accept_pending(),
                StructuredAdmission::Rejected(DocumentAdmissionError::Stale)
            ));
            assert_eq!(walker.accept(record), Err(Ia2RangeError::Stale));
            assert_eq!(walker.accepted_nodes(), original);
            assert!(!walker.declared_end());
            break;
        }
        let mut accepted = None;
        for _ in 0..8 {
            match consumer.accept_pending() {
                StructuredAdmission::Accepted(retained) => {
                    accepted = Some(retained);
                    break;
                }
                StructuredAdmission::Retry => {
                    assert_eq!(walker.accepted_nodes(), original);
                    std::thread::yield_now();
                }
                StructuredAdmission::Rejected(error) => return Err(failure(error)),
            }
        }
        let retained = accepted.ok_or("linked acceptance remained busy")?;
        if is_field {
            assert_eq!(retained.bytes(), format!("field-{fields:04}").as_bytes());
            fields += 1;
        } else {
            assert!(retained.bytes().is_empty());
        }
        bytes = bytes
            .checked_add(retained.bytes().len() as u64)
            .ok_or("bytes overflow")?;
        drop(retained);
        assert_eq!(
            sink.ingress_bytes().ok_or("ingress unavailable")?.0,
            baseline_ingress
        );
        walker.accept(record).map_err(failure)?;
        match record {
            FixtureIa2Record::Enter(_) => {
                let (index, id, occurrence, object) = object_to_enter.ok_or("missing entry")?;
                let slot = ancestors.get_mut(index).ok_or("fixture depth exhausted")?;
                assert!(slot.is_none());
                *slot = Some((id, occurrence, object));
                nodes += 1;
            }
            FixtureIa2Record::Leave { depth, .. } => {
                assert!(ancestors
                    .get_mut(depth - 1)
                    .ok_or("invalid leave")?
                    .take()
                    .is_some());
            }
        }
        pages += 1;
        if final_page {
            assert!(!cancel_staged);
            assert!(walker.declared_end());
            assert_eq!(walker.accepted_nodes(), nodes as u64);
            assert_eq!(fields, STRUCTURAL_FIELDS);
            assert!(ancestors.iter().all(Option::is_none));
            let proof = consumer.accepted_coverage().map_err(failure)?;
            assert_eq!(proof.final_sequence(), request.sequence);
            assert_eq!(proof.proof().key(), key);
            assert_eq!(proof.proof().nodes(), nodes as u64);
            assert_eq!(proof.proof().utf8_bytes(), bytes);
            assert_eq!(bytes, (STRUCTURAL_FIELDS * "field-0000".len()) as u64);
            println!("DOC-P01 linked native IA2 projection: fields={fields} nodes={nodes} bytes={bytes} pages={pages} elapsed_us={}", clock.elapsed().as_micros());
            break;
        }
        next_continuation = next_continuation
            .checked_next()
            .ok_or("continuation exhausted")?;
        renew()?;
        credit = consumer.reserve_page(allowance, scratch).map_err(failure)?;
    }
    drop(walker);
    assert!(frames.iter().all(Option::is_none));
    drop(consumer);
    assert!(!transaction.terminate(DocumentTerminal::Complete));
    drop(coverage);
    drop(cancellation);
    drop(transaction);
    assert_eq!(
        sink.document_cache_usage().ok_or("cache unavailable")?.0,
        baseline_cache
    );
    assert_eq!(
        sink.ingress_bytes().ok_or("ingress unavailable")?.0,
        baseline_ingress
    );
    // Isolated transitional host deliberately stops before any hook.
    sink.invalidate_live(okur_runtime::events::LiveInvalidation::DocumentRetired);
    assert!(sink.is_closed());
    Ok(())
}

struct LinkedSource {
    completed: Arc<AtomicBool>,
    cancel_staged: bool,
    active: bool,
}
impl EventSource for LinkedSource {
    fn start(&mut self, sink: EventSink) -> Result<(), RuntimeError> {
        self.active = true;
        with_owned_structure(|case| linked_walk(&sink, case, self.cancel_staged))
            .map_err(RuntimeError::EventSource)?;
        self.completed.store(true, Ordering::Release);
        Ok(())
    }
    fn stop(&mut self) -> Result<(), RuntimeError> {
        self.active = false;
        Ok(())
    }
    fn is_active(&self) -> bool {
        self.active
    }
}

async fn run_linked(cancel_staged: bool) -> Result<(), String> {
    use okur_core::settings::{Settings, Synthesizer};
    use okur_core::settings_layers::SettingsLayers;
    use okur_core::{AomNode, Role, VirtualBuffer};
    let mut settings = Settings::default();
    settings.voice.synthesizer = Synthesizer::NoSpeech;
    let completed = Arc::new(AtomicBool::new(false));
    let hook_started = Arc::new(AtomicBool::new(false));
    let platform = Platform {
        keyboard_hook: Box::new(NeverStartHook(hook_started.clone())),
        event_source: Box::new(LinkedSource {
            completed: completed.clone(),
            cancel_staged,
            active: false,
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
        completed.load(Ordering::Acquire),
        "linked fixture failed before retirement: {result:?}"
    );
    assert!(!hook_started.load(Ordering::Acquire));
    match result {
        Err(RuntimeError::EventSource(message))
            if message == "Accessibility ingress faulted during startup" =>
        {
            Ok(())
        }
        other => Err(format!("expected transitional retirement: {other:?}")),
    }
}

#[tokio::test(flavor = "current_thread")]
async fn chromium_ia2_linked_structural_projection() -> Result<(), String> {
    run_linked(false).await
}

#[tokio::test(flavor = "current_thread")]
async fn chromium_ia2_linked_cancel_after_stage() -> Result<(), String> {
    run_linked(true).await
}
