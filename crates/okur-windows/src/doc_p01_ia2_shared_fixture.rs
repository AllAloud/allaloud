//! Isolated integration test for the D0-approved 0321f2cc fixture pin.
//! Place under okur-windows/src as a cfg(test) module on the review ref.
//! No production runtime changes or authorization. The real host supplies
//! its bounded EventSink, but never starts a native keyboard hook or speech
//! engine: the deliberate C1 retirement faults the transitional host before hook startup.

use crate::doc_p01_fixture_adapter::{
    accept_fixture_page, acquire_fixture_page, FixtureAcceptance, FixtureCursor, FixtureError,
    FIXTURE_SCRATCH_FLOOR,
};
use crate::document_ia2_fixture::{with_owned_field, OwnedField};
use okur_core::semantic_contract::{
    DocumentAdmissionError, DocumentBegin, DocumentGeneration, DocumentPageAllowance,
    DocumentSnapshot, DocumentTerminal, DocumentTransferKey, Fact, FocusGeneration,
    ObjectGeneration, ObjectRef, ObjectScope, ObjectToken, Permission, ProcessIncarnation,
    ProviderInstanceId, RequestId, Revision, RevisionRef, RootIncarnation, Scope, ScopeState,
    Sensitivity, SessionId, SourceId, SourceRef, SourceSequence, WindowIncarnation,
};
use okur_runtime::events::document_publication::DocumentTransaction;
use okur_runtime::events::{LiveContext, ProviderHealth};
use okur_runtime::host::{Config, Exits, Platform};
use okur_runtime::ui_host::{UiProcess, UiSpawner};
use okur_runtime::{
    EventSink, EventSource, HookCallback, KeyboardHook, RuntimeError, SilentSynthesizers,
};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Instant,
};
use xa11y_windows::ia2::Ia2RangeError;

fn failure(error: impl std::fmt::Debug) -> String {
    format!("{error:?}")
}

// These IDs belong to this isolated synthetic sink only. They are not
// native IDs, are never published by the production adapter, and cannot
// be reused to authorize a real application. The fixture case separately
// pins the exact native object, private browser and mutation witness.
fn fixture_context() -> (LiveContext, DocumentTransferKey) {
    let scope = Scope {
        session: SessionId::FIRST,
        provider: Some(ProviderInstanceId::FIRST),
        process: Some(ProcessIncarnation::FIRST),
        window: Some(WindowIncarnation::FIRST),
        root: Some(RootIncarnation::FIRST),
        document: Some(DocumentGeneration::FIRST),
        focus: Some(FocusGeneration::FIRST),
    };
    let object = ObjectRef {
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
    let root = RevisionRef {
        object,
        revision: Revision::FIRST,
    };
    let context = LiveContext {
        resolved: ScopeState {
            scope,
            object: Some(object),
            revision: Some(root),
            text_revision: None,
        },
        permission: Permission::Granted,
        sensitivity: Sensitivity::Ordinary,
        editable: Fact::Known(true),
        health: ProviderHealth::Healthy,
    };
    let key = DocumentTransferKey {
        source: SourceRef {
            session: scope.session,
            provider: scope.provider,
            source: SourceId::FIRST,
        },
        scope,
        root,
        transfer: RequestId::FIRST,
        source_sequence: SourceSequence::FIRST,
    };
    (context, key)
}

fn begin(
    sink: &EventSink,
    generation: u64,
    epoch: u64,
    key: DocumentTransferKey,
) -> Result<DocumentTransaction, String> {
    sink.begin_document_transfer(
        DocumentBegin {
            key,
            snapshot: DocumentSnapshot::Full,
            known_nodes: None,
        },
        None,
        generation,
        epoch,
    )
    .map_err(failure)
}

fn renew(
    sink: &EventSink,
    generation: u64,
    context: LiveContext,
    case: &OwnedField<'_>,
) -> Result<(), String> {
    if !(case.current)() || case.cancel.is_cancelled() {
        return Err("original owned fixture retired".to_owned());
    }
    // Identical synthetic fixture context only. No replacement generation
    // or expired lease may authorize continuation of this transfer.
    if sink
        .publish_live_contexts(generation, &[context])
        .map_err(failure)?
        != generation
    {
        return Err("fixture generation changed".to_owned());
    }
    Ok(())
}

fn exercise_shared(sink: &EventSink, case: OwnedField<'_>) -> Result<(), String> {
    if !(case.current)() {
        return Err("fixture retired before registration".to_owned());
    }
    let (context, key) = fixture_context();
    let generation = sink.publish_live_contexts(0, &[context]).map_err(failure)?;
    sink.register_live_source(generation, key.source)
        .map_err(failure)?;
    let epoch = sink.document_epoch().current();
    let baseline_cache = sink
        .document_cache_usage()
        .ok_or("bounded cache unavailable")?
        .0;
    let baseline_ingress = sink.ingress_bytes().ok_or("bounded ingress unavailable")?.0;
    let allowance = DocumentPageAllowance::new(1, 32 * 1024).map_err(failure)?;

    let clock = Instant::now();
    let mut transaction = begin(sink, generation, epoch, key)?;
    let mut cursor = FixtureCursor::new(
        key,
        case.field,
        case.expected_units,
        case.cancel,
        case.current,
    );
    let mut pages = 0usize;
    while !cursor.declared_end() {
        renew(sink, generation, context, &case)?;
        let original = cursor.coverage();
        let credit = transaction
            .reserve_page_with_scratch(allowance, FIXTURE_SCRATCH_FLOOR)
            .map_err(failure)?;
        let mut pending = acquire_fixture_page(&cursor, credit).map_err(failure)?;
        assert_eq!(cursor.coverage(), original);
        // Retry retains original native acquisition. No re-read.
        let mut accepted = None;
        for _ in 0..8 {
            match accept_fixture_page(&mut transaction, &mut cursor, pending) {
                FixtureAcceptance::Accepted(bytes) => {
                    accepted = Some(bytes);
                    break;
                }
                FixtureAcceptance::Retry(retry) => {
                    assert_eq!(cursor.coverage(), original);
                    pending = retry;
                    std::thread::yield_now();
                }
                FixtureAcceptance::Rejected(error) => return Err(failure(error)),
            }
        }
        let bytes = accepted.ok_or("fixture credit admission remained busy")?;
        let end = cursor.coverage();
        assert!(end.0 > original.0 && end.1 > original.1);
        assert_eq!(
            case.expected.as_bytes().get(original.1..end.1),
            Some(bytes.bytes())
        );
        assert_eq!(
            sink.ingress_bytes().ok_or("bounded ingress unavailable")?.0,
            baseline_ingress
        );
        // Retained page keeps the cache charge until consumer releases it.
        let retained_cache = sink
            .document_cache_usage()
            .ok_or("bounded cache unavailable")?
            .0;
        drop(bytes);
        assert!(
            sink.document_cache_usage()
                .ok_or("bounded cache unavailable")?
                .0
                < retained_cache
        );
        pages += 1;
    }
    assert!(pages > 1);
    assert_eq!(
        cursor.coverage(),
        (case.expected_units.len(), case.expected.len())
    );
    assert!(transaction.declared_end());
    // Declared end is not semantic publication/complete coverage.
    assert!(!transaction.terminate(DocumentTerminal::Complete));
    assert!(transaction.terminate(DocumentTerminal::Cancelled));
    drop(transaction);
    assert_eq!(
        sink.document_cache_usage()
            .ok_or("bounded cache unavailable")?
            .0,
        baseline_cache
    );
    assert_eq!(
        sink.ingress_bytes().ok_or("bounded ingress unavailable")?.0,
        baseline_ingress
    );
    println!(
        "DOC-P01 shared IA2 fixture coverage: units={} utf8_bytes={} pages={pages} elapsed_us={}",
        case.expected_units.len(),
        case.expected.len(),
        clock.elapsed().as_micros()
    );

    // Independent cancellation after actual acquisition, while a pending
    // shared credit still owns its real reserved ingress and cache storage.
    renew(sink, generation, context, &case)?;
    let second = DocumentTransferKey {
        transfer: key
            .transfer
            .checked_next()
            .ok_or("fixture request overflow")?,
        source_sequence: key
            .source_sequence
            .checked_next()
            .ok_or("fixture sequence overflow")?,
        ..key
    };
    let mut transaction = begin(sink, generation, epoch, second)?;
    let mut cursor = FixtureCursor::new(
        second,
        case.field,
        case.expected_units,
        case.cancel,
        case.current,
    );
    let credit = transaction
        .reserve_page_with_scratch(allowance, FIXTURE_SCRATCH_FLOOR)
        .map_err(failure)?;
    let pending = acquire_fixture_page(&cursor, credit).map_err(failure)?;
    let held_cache = sink
        .document_cache_usage()
        .ok_or("bounded cache unavailable")?
        .0;
    let held_ingress = sink.ingress_bytes().ok_or("bounded ingress unavailable")?.0;
    assert!(held_cache > baseline_cache && held_ingress > baseline_ingress);
    assert!(transaction.terminate(DocumentTerminal::Cancelled));
    assert_eq!(transaction.terminal(), Some(DocumentTerminal::Cancelled));
    assert_eq!(
        sink.document_cache_usage()
            .ok_or("bounded cache unavailable")?
            .0,
        held_cache
    );
    assert_eq!(
        sink.ingress_bytes().ok_or("bounded ingress unavailable")?.0,
        held_ingress
    );
    assert!(matches!(
        accept_fixture_page(&mut transaction, &mut cursor, pending),
        FixtureAcceptance::Rejected(FixtureError::Shared(DocumentAdmissionError::Stale))
    ));
    assert_eq!(cursor.coverage(), (0, 0));
    drop(transaction);
    assert_eq!(
        sink.document_cache_usage()
            .ok_or("bounded cache unavailable")?
            .0,
        baseline_cache
    );
    assert_eq!(
        sink.ingress_bytes().ok_or("bounded ingress unavailable")?.0,
        baseline_ingress
    );

    // Exercise C1's actual NativeBroker/NativeOwner on the same thread,
    // independently of DOC-P01 transport. Keep the owner until retirement.
    let owner = exercise_native_owner(sink, generation, context, key, &case)?;

    // Revoke the original fixture journal immediately after a real native
    // reply, while an actual shared credit still owns all fixture storage.
    renew(sink, generation, context, &case)?;
    let third = DocumentTransferKey {
        transfer: second
            .transfer
            .checked_next()
            .ok_or("fixture request overflow")?,
        source_sequence: second
            .source_sequence
            .checked_next()
            .ok_or("fixture sequence overflow")?,
        ..second
    };
    let mut transaction = begin(sink, generation, epoch, third)?;
    let credit = transaction
        .reserve_page_with_scratch(allowance, FIXTURE_SCRATCH_FLOOR)
        .map_err(failure)?;
    credit.validate().map_err(failure)?;
    assert_eq!(
        case.field
            .read_utf16_range_observed(
                0,
                1,
                || (case.current)() && credit.validate().is_ok(),
                || case.journal.set(case.original + 1)
            )
            .err(),
        Some(Ia2RangeError::Stale)
    );
    sink.invalidate_live(okur_runtime::events::LiveInvalidation::DocumentRetired);
    // The pinned transitional C1 interface deliberately faults the host
    // on terminal retirement. This is an expected safety outcome here.
    assert!(sink.is_closed());
    assert!(credit.validate().is_err());
    assert!(transaction.terminate(DocumentTerminal::Cancelled));
    drop(credit);
    drop(transaction);
    drop(owner);
    assert_eq!(
        sink.document_cache_usage()
            .ok_or("bounded cache unavailable")?
            .0,
        baseline_cache
    );
    Ok(())
}

fn exercise_native_owner(
    sink: &EventSink,
    generation: u64,
    context: LiveContext,
    key: DocumentTransferKey,
    case: &OwnedField<'_>,
) -> Result<okur_runtime::native_requests::NativeOwner, String> {
    use okur_core::semantic_contract::{
        Budget, CancellationToken, Capability, CapabilityState, ErrorCode, QueryResult,
        RequestMeta, RequestTarget, ScopeMatch, Usage,
    };
    use okur_runtime::native_requests::{NativeOperation, RequestTerminal};
    renew(sink, generation, context, case)?;
    let broker = sink.native_broker();
    let provider = key.scope.provider.ok_or("fixture provider missing")?;
    let owner = broker.register_owner(provider).map_err(failure)?;
    assert!(matches!(
        broker.register_owner(provider),
        Err(ErrorCode::Busy)
    ));
    let make_meta = |id| -> Result<RequestMeta, String> {
        Ok(RequestMeta {
            id,
            scope: key.scope,
            target: RequestTarget::Object(key.root.object),
            required_match: ScopeMatch::ObjectRevision,
            revision: Some(key.root),
            text_revision: None,
            deadline: broker
                .deadline_after(std::time::Duration::from_secs(1))
                .ok_or("fixture deadline")?,
            budget: Budget {
                max_items: 1,
                max_bytes: 4,
                max_depth: 1,
            },
            cancellation: CancellationToken::new(),
            capability: Capability::Role,
        })
    };
    let id = RequestId::FIRST;
    broker
        .submit(generation, make_meta(id)?, NativeOperation::Query)
        .map_err(failure)?;
    let result = owner
        .query(id, context, CapabilityState::Supported, |_| {
            let role = case.field.role(case.current);
            let mut after = context;
            if !(case.current)() || case.cancel.is_cancelled() {
                after.permission = Permission::Unknown;
                after.sensitivity = Sensitivity::Unknown;
            }
            let result = match role {
                Ok(role) => QueryResult::Complete {
                    facts: role,
                    revision: Some(key.root),
                },
                Err(_) => QueryResult::Error {
                    code: ErrorCode::NativeFailure,
                },
            };
            (
                after,
                Usage {
                    items: 1,
                    bytes: 4,
                    depth: 1,
                },
                result,
            )
        })
        .map_err(failure)?;
    // The independent HTML textarea oracle is MSAA ROLE_SYSTEM_TEXT.
    assert!(
        matches!(result, QueryResult::Complete { facts: 0x2a, revision: Some(revision) } if revision == key.root)
    );
    assert_eq!(
        broker.take_terminal(provider, id).map_err(failure)?,
        Some(RequestTerminal::QueryComplete)
    );
    assert_eq!(broker.take_terminal(provider, id), Err(ErrorCode::Stale));
    assert_eq!(broker.outstanding(provider).map_err(failure)?, 0);
    assert_eq!(broker.reserved_bytes(provider).map_err(failure)?, 0);

    // Cancellation before dispatch must never invoke the provider callback.
    renew(sink, generation, context, case)?;
    let next = id.checked_next().ok_or("fixture request overflow")?;
    broker
        .submit(generation, make_meta(next)?, NativeOperation::Query)
        .map_err(failure)?;
    broker.cancel(provider, next).map_err(failure)?;
    let invoked = std::cell::Cell::new(false);
    let result = owner.query(next, context, CapabilityState::Supported, |_| {
        invoked.set(true);
        (
            context,
            Usage {
                items: 0,
                bytes: 0,
                depth: 0,
            },
            QueryResult::<i32>::Error {
                code: ErrorCode::Fault,
            },
        )
    });
    assert!(result.is_err() && !invoked.get());
    assert_eq!(
        broker.take_terminal(provider, next).map_err(failure)?,
        Some(RequestTerminal::CancelledBeforeDispatch)
    );
    assert_eq!(broker.reserved_bytes(provider).map_err(failure)?, 0);
    Ok(owner)
}

struct NoUi;
impl UiSpawner for NoUi {
    fn spawn(&self, _: &Path) -> Option<UiProcess> {
        None
    }
}

struct FixtureSource {
    completed: Arc<AtomicBool>,
    active: bool,
}
impl EventSource for FixtureSource {
    fn start(&mut self, sink: EventSink) -> Result<(), RuntimeError> {
        self.active = true;
        with_owned_field(|case| exercise_shared(&sink, case)).map_err(RuntimeError::EventSource)?;
        // Set only after the native oracle, C1 terminal checks and exact
        // cleanup succeeded. A fault at any earlier point is NOT a pass.
        if !sink.is_closed() {
            return Err(RuntimeError::EventSource(
                "fixture retirement did not fault ingress".into(),
            ));
        }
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

/// The host must not reach hook startup after the intentional ingress
/// retirement. No real OS hook is installed, even if the assertion fails.
struct NeverStartHook(Arc<AtomicBool>);
impl KeyboardHook for NeverStartHook {
    fn start(&mut self, _: HookCallback) -> Result<(), RuntimeError> {
        self.0.store(true, Ordering::Release);
        Err(RuntimeError::Hook(
            "isolated fixture reached forbidden hook startup".into(),
        ))
    }
    fn stop(&mut self) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn is_active(&self) -> bool {
        false
    }
}

// Enabled only in the isolated review ref, not the ordinary Windows lane.
#[tokio::test(flavor = "current_thread")]
async fn chromium_ia2_real_shared_credit_fixture() -> Result<(), String> {
    use okur_core::settings::{Settings, Synthesizer};
    use okur_core::settings_layers::SettingsLayers;
    use okur_core::{AomNode, Role, VirtualBuffer};
    let mut settings = Settings::default();
    settings.voice.synthesizer = Synthesizer::NoSpeech;
    let exits = Exits::new();
    let completed = Arc::new(AtomicBool::new(false));
    let hook_started = Arc::new(AtomicBool::new(false));
    let source = FixtureSource {
        completed: completed.clone(),
        active: false,
    };
    let platform = Platform {
        keyboard_hook: Box::new(NeverStartHook(hook_started.clone())),
        event_source: Box::new(source),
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
    let result = okur_runtime::host::run(platform, config, exits).await;
    assert!(
        completed.load(Ordering::Acquire),
        "native fixture failed before intentional retirement: {result:?}"
    );
    assert!(
        !hook_started.load(Ordering::Acquire),
        "hook startup was reached"
    );
    match result {
        Err(RuntimeError::EventSource(message))
            if message == "Accessibility ingress faulted during startup" =>
        {
            Ok(())
        }
        other => Err(format!(
            "expected pinned fail-closed retirement, got {other:?}"
        )),
    }
}

mod linked_fixture;
