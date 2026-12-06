//! Isolated Windows ownership qualification against D0-approved W3 259aaee0.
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

pub(crate) mod acknowledged;
