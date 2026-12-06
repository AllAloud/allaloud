//! Isolated Windows ownership fixture against D0-approved W3 3cb47061.
//! Do not install on the ordinary lane or use as production authority.
//! New coverage: real retained IA2 ancestors across accepted page, new
//! credit, pending child, cancellation, and actual COM drain. This is not
//! another full standalone tree test or a complete semantic publication.
//! Independent test module: does not repeat previously accepted probes.

use crate::document_ia2_fixture::{with_owned_structure_origin, OwnedStructureOrigin};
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
};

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

use okur_core::semantic_contract::{
    ContinuationId, DocumentContinuation, DocumentFieldDeclarations, DocumentFieldPresence,
    DocumentNodeEnter, DocumentNodePosition, DocumentPageHeader,
};
use okur_runtime::events::document_publication::{
    DocumentPageRecord, DocumentTraversalAllowance, StructuredAdmission, StructuredStage,
};
use std::cell::Cell;
use xa11y_windows::ia2::{FixtureIa2Frame, FixtureIa2Node, FixtureIa2Record, FixtureIa2Walker};

const DEPTH: usize = 16;
type OwnedWalker<'a> = FixtureIa2Walker<'a, [Option<FixtureIa2Frame>; DEPTH]>;

struct NativeFrames<'a> {
    // Inline frames are included in the traversal reservation. Page
    // scratch separately covers temporary adapter objects; the native
    // server/proxy/allocator's opaque footprint is still unqualified.
    walk: Option<OwnedWalker<'a>>,
    sink: &'a EventSink,
    charge_floor: usize,
    drained: &'a Cell<bool>,
}
impl<'a> NativeFrames<'a> {
    fn walk(&mut self) -> Result<&mut OwnedWalker<'a>, DocumentAdmissionError> {
        self.walk.as_mut().ok_or(DocumentAdmissionError::Stale)
    }
}
impl Drop for NativeFrames<'_> {
    fn drop(&mut self) {
        let charge = || self.sink.document_cache_usage().map(|usage| usage.0);
        assert!(charge().is_some_and(|bytes| bytes >= self.charge_floor));
        // The provider walker synchronously releases pending descendants
        // first and then ancestors on the original COM apartment.
        drop(self.walk.take());
        assert!(charge().is_some_and(|bytes| bytes >= self.charge_floor));
        self.drained.set(true);
    }
}

fn exercise(sink: &EventSink, case: OwnedStructureOrigin<'_>) -> Result<(), String> {
    let (context, key) = fixture_context();
    let generation = sink.publish_live_contexts(0, &[context]).map_err(failure)?;
    sink.register_live_source(generation, key.source)
        .map_err(failure)?;
    let epoch = sink.document_epoch().current();
    let cache = || {
        sink.document_cache_usage()
            .map(|usage| usage.0)
            .ok_or("cache unavailable")
    };
    let ingress = || {
        sink.ingress_bytes()
            .map(|usage| usage.0)
            .ok_or("ingress unavailable")
    };
    let baseline_cache = cache()?;
    let baseline_ingress = ingress()?;
    let mut transaction = begin(sink, generation, epoch, key)?;
    let cancel = transaction.cancellation();
    let allowance = DocumentTraversalAllowance::new(std::mem::size_of::<NativeFrames<'_>>(), DEPTH)
        .map_err(failure)?;
    let before_owner = cache()?;
    // Reserve before opening or retaining the native root.
    let permit = transaction
        .reserve_native_traversal(allowance)
        .map_err(failure)?;
    let charged_owner = cache()?;
    assert!(charged_owner >= before_owner + allowance.bytes());
    assert_eq!(permit.key(), key);
    assert_eq!(
        transaction.reserve_native_traversal(allowance).err(),
        Some(DocumentAdmissionError::WouldBlock)
    );
    let mut coverage = transaction
        .reserve_coverage_storage(DEPTH)
        .map_err(failure)?;
    let mut consumer = coverage.start_linked(&mut transaction).map_err(failure)?;
    let steady_charge = cache()?;
    let page_allowance = DocumentPageAllowance::new(1, 32 * 1024).map_err(failure)?;
    // Bounded known inline temporaries only; no text or BSTR is read in
    // this new structural ownership case. Opaque COM memory is not proven.
    let page_scratch = std::mem::size_of::<FixtureIa2Frame>()
        .checked_add(std::mem::size_of::<FixtureIa2Node>())
        .and_then(|bytes| bytes.checked_add(512))
        .ok_or("page scratch overflow")?;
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
            return Err("original fixture retired".into());
        }
        if sink
            .publish_live_contexts(generation, &[context])
            .map_err(failure)?
            != generation
        {
            return Err("original generation changed".into());
        }
        Ok(())
    };
    renew()?;
    let credit = consumer
        .reserve_page(page_allowance, page_scratch)
        .map_err(failure)?;
    let drained = Cell::new(false);
    let page_current = || credit.validate().is_ok();
    let mut owner = permit
        .bind(&credit, |reserved| {
            assert_eq!(reserved, allowance);
            let root = case
                .open_original(&page_current)
                .map_err(|_| DocumentAdmissionError::Stale)?;
            let walk = OwnedWalker::start_owned(root, &current, &page_current)
                .map_err(|_| DocumentAdmissionError::Stale)?;
            Ok(NativeFrames {
                walk: Some(walk),
                sink,
                charge_floor: charged_owner,
                drained: &drained,
            })
        })
        .map_err(failure)?;
    let request = credit.request();
    let entry = {
        let native = owner.native_mut(&credit).map_err(failure)?;
        let walker = native.walk().map_err(failure)?;
        assert_eq!(walker.retained_frames(), 1);
        let Some(FixtureIa2Record::Enter(entry)) = walker
            .prepare_with_current(&page_current)
            .map_err(failure)?
        else {
            return Err("original root entry missing".into());
        };
        assert_eq!(entry.occurrence, 0);
        assert_eq!(entry.depth, 1);
        assert!(entry.child_count > 0);
        assert_eq!(walker.accepted_nodes(), 0);
        entry
    };
    owner.validate_page(&credit).map_err(failure)?;
    let mut page = credit
        .allocate_bytes(0)
        .map_err(failure)?
        .allocate_records(1)
        .map_err(failure)?;
    let absent = DocumentFieldPresence::Absent;
    page.push(DocumentPageRecord::Enter(DocumentNodeEnter {
        position: DocumentNodePosition {
            object: key.root.object,
            parent: None,
            ordinal: 0,
        },
        occurrence: entry.occurrence,
        parent_occurrence: None,
        known_children: Some(u64::try_from(entry.child_count).map_err(failure)?),
        fields: DocumentFieldDeclarations {
            name: absent,
            value: absent,
            text: absent,
        },
    }))
    .map_err(failure)?;
    let header = DocumentPageHeader {
        key,
        sequence: request.sequence,
        requested: request.continuation,
        next: Some(DocumentContinuation {
            key,
            id: ContinuationId::FIRST,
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
            StructuredStage::Retry(original) => {
                page = original;
                std::thread::yield_now();
            }
            StructuredStage::Rejected(reason) => return Err(failure(reason)),
        }
    }
    if !staged {
        return Err("stage remained busy".into());
    }
    let mut accepted = None;
    for _ in 0..8 {
        match consumer.accept_pending() {
            StructuredAdmission::Accepted(page) => {
                accepted = Some(page);
                break;
            }
            StructuredAdmission::Retry => std::thread::yield_now(),
            StructuredAdmission::Rejected(reason) => return Err(failure(reason)),
        }
    }
    let accepted = accepted.ok_or("root admission remained busy")?;
    assert_eq!(accepted.header(), header);
    drop(accepted);
    assert_eq!(cache()?, steady_charge);
    assert_eq!(ingress()?, baseline_ingress);
    assert!(!drained.get());

    // The proposed API allows this test to settle the prior accepted
    // record under the NEXT actual credit. Full traversal also needs a
    // reviewed post-admission local commit seam for the final page, which
    // has no next credit. Never advance on stage/Retry.
    renew()?;
    let next = consumer
        .reserve_page(page_allowance, page_scratch)
        .map_err(failure)?;
    assert_eq!(next.request().continuation, header.next);
    let next_current = || next.validate().is_ok();
    {
        let native = owner.native_mut(&next).map_err(failure)?;
        let walker = native.walk().map_err(failure)?;
        assert_eq!(walker.retained_frames(), 1);
        assert_eq!(walker.accepted_nodes(), 0);
        walker
            .accept(FixtureIa2Record::Enter(entry))
            .map_err(failure)?;
        let Some(FixtureIa2Record::Enter(child)) = walker
            .prepare_with_current(&next_current)
            .map_err(failure)?
        else {
            return Err("original pending child missing".into());
        };
        assert_eq!(child.parent_native_id, Some(entry.native_id));
        assert_eq!(child.parent_occurrence, Some(entry.occurrence));
        assert_eq!(child.ordinal, 0);
        assert_eq!(walker.retained_frames(), 2);
        assert_eq!(walker.accepted_nodes(), 1);
        assert!(!walker.declared_end());
    }
    owner.validate_page(&next).map_err(failure)?;
    let with_pending = cache()?;
    assert!(cancel.cancel());
    assert_eq!(owner.terminal(), Some(DocumentTerminal::Cancelled));
    assert_eq!(
        owner.native_mut(&next).err(),
        Some(DocumentAdmissionError::Stale)
    );
    assert_eq!(cache()?, with_pending);
    assert!(!drained.get());
    assert_eq!(
        consumer
            .transaction()
            .reserve_native_traversal(allowance)
            .err(),
        Some(DocumentAdmissionError::Stale)
    );
    let _ = case.cancel.cancel();
    drop(next);
    assert_eq!(cache()?, steady_charge);
    drop(consumer);
    assert!(!transaction.terminate(DocumentTerminal::Complete));
    drop(coverage);
    drop(cancel);
    drop(transaction);
    // Old native frames still own the original transfer/cache charge,
    // after both consumer and page worker have actually drained.
    assert!(cache()? >= charged_owner);
    assert!(!drained.get());
    drop(owner);
    assert!(drained.get());
    assert_eq!(cache()?, baseline_cache);
    assert_eq!(ingress()?, baseline_ingress);
    println!("DOC-P01 native traversal charge: reserved={} root accepted, pending child retired, cache drained", allowance.bytes());
    sink.invalidate_live(okur_runtime::events::LiveInvalidation::DocumentRetired);
    assert!(sink.is_closed());
    Ok(())
}

struct NoUi;
impl UiSpawner for NoUi {
    fn spawn(&self, _: &Path) -> Option<UiProcess> {
        None
    }
}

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

struct TraversalSource(Arc<AtomicBool>);
impl EventSource for TraversalSource {
    fn start(&mut self, sink: EventSink) -> Result<(), RuntimeError> {
        with_owned_structure_origin(|case| exercise(&sink, case))
            .map_err(RuntimeError::EventSource)?;
        self.0.store(true, Ordering::Release);
        Ok(())
    }
    fn stop(&mut self) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn is_active(&self) -> bool {
        false
    }
}

#[tokio::test(flavor = "current_thread")]
async fn chromium_ia2_native_traversal_lifetime() -> Result<(), String> {
    use okur_core::settings::{Settings, Synthesizer};
    use okur_core::settings_layers::SettingsLayers;
    use okur_core::{AomNode, Role, VirtualBuffer};
    let mut settings = Settings::default();
    settings.voice.synthesizer = Synthesizer::NoSpeech;
    let complete = Arc::new(AtomicBool::new(false));
    let hook_started = Arc::new(AtomicBool::new(false));
    let platform = Platform {
        keyboard_hook: Box::new(NeverStartHook(hook_started.clone())),
        event_source: Box::new(TraversalSource(complete.clone())),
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
        "native ownership fixture incomplete: {result:?}"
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
