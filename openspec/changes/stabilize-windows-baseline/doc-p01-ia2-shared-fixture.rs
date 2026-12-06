//! Isolated integration test for the D0-approved 0321f2cc fixture pin.
//! Place under okur-windows/src as a cfg(test) module on the review ref.
//! No production runtime changes or authorization. The real host supplies
//! its bounded EventSink, but never starts a native keyboard hook or speech
//! engine: the test source requests exit before hook startup.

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
use okur_runtime::host::{Config, ExitReason, ExitSender, Exits, Platform};
use okur_runtime::ui_host::{UiProcess, UiSpawner};
use okur_runtime::{EventSink, EventSource, MockKeyboardHook, RuntimeError, SilentSynthesizers};
use std::{path::Path, sync::Arc, time::Instant};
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

    // Also revoke the original fixture journal after a native reply,
    // independently of shared terminal cancellation.
    assert_eq!(
        case.field
            .read_utf16_range_observed(0, 1, case.current, || case.journal.set(case.original + 1))
            .err(),
        Some(Ia2RangeError::Stale)
    );
    Ok(())
}

struct NoUi;
impl UiSpawner for NoUi {
    fn spawn(&self, _: &Path) -> Option<UiProcess> {
        None
    }
}

struct FixtureSource {
    exit: ExitSender,
    active: bool,
}
impl EventSource for FixtureSource {
    fn start(&mut self, sink: EventSink) -> Result<(), RuntimeError> {
        self.active = true;
        with_owned_field(|case| exercise_shared(&sink, case)).map_err(RuntimeError::EventSource)?;
        self.exit.send(ExitReason::Interrupted);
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

// Enabled only in the isolated review ref, not the ordinary Windows lane.
#[tokio::test(flavor = "current_thread")]
async fn chromium_ia2_real_shared_credit_fixture() -> Result<(), String> {
    use okur_core::settings::{Settings, Synthesizer};
    use okur_core::settings_layers::SettingsLayers;
    use okur_core::{AomNode, Role, VirtualBuffer};
    let mut settings = Settings::default();
    settings.voice.synthesizer = Synthesizer::NoSpeech;
    let exits = Exits::new();
    let source = FixtureSource {
        exit: exits.sender(),
        active: false,
    };
    let platform = Platform {
        keyboard_hook: Box::new(MockKeyboardHook::new()),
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
    let reason = okur_runtime::host::run(platform, config, exits)
        .await
        .map_err(failure)?;
    assert_eq!(reason, ExitReason::Interrupted);
    Ok(())
}
