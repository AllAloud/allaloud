//! New registration/retirement integration qualification, not another
//! acquisition, document traversal or scratch experiment. Runs on the
//! existing bounded host, with explicit PID-bound synthetic authority.
//! The production registration module itself contains no fixture policy.
#[cfg(target_os = "macos")]
#[path = "../macos_production_review/document_port.rs"]
pub mod document_port;
#[cfg(target_os = "macos")]
#[path = "../macos_production_review/focus_scope.rs"]
pub mod focus_scope;
#[cfg(target_os = "macos")]
#[path = "../macos_production_review/provider_registration.rs"]
pub mod provider_registration;

#[cfg(target_os = "macos")]
#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}
#[cfg(target_os = "macos")]
pub(crate) fn secure_input_active() -> bool {
    unsafe { IsSecureEventInputEnabled() != 0 }
}

#[cfg(target_os = "macos")]
mod scenario {
    use super::provider_registration::ProviderRegistration;
    use okur_core::semantic_contract::*;
    use okur_core::settings::{Settings, Synthesizer};
    use okur_core::settings_layers::SettingsLayers;
    use okur_core::{AomNode, Role, VirtualBuffer};
    use okur_runtime::events::{LiveContext, ProviderHealth};
    use okur_runtime::host::{Config, ExitReason, ExitSender, Exits, Platform};
    use okur_runtime::ui_host::{UiProcess, UiSpawner};
    use okur_runtime::{EventSink, EventSource, RuntimeError};
    use std::io::Read;
    use std::sync::{
        atomic::{AtomicBool, AtomicU8, Ordering},
        Arc,
    };
    use std::time::{Duration, Instant};
    use xa11y_macos::ReaderSession;

    fn journal(path: &std::path::Path, expected: &[u8]) -> bool {
        let Ok(mut file) = std::fs::File::open(path) else {
            return false;
        };
        let mut bytes = [0u8; 64];
        let Some(slice) = bytes.get_mut(..expected.len()) else {
            return false;
        };
        file.read_exact(slice).is_ok()
            && slice == expected
            && file.read(&mut [0u8; 1]).is_ok_and(|n| n == 0)
    }

    // New adapter consumer tests through the real host budget/transaction.
    // Source records are explicitly synthetic: no repeated native acquisition,
    // fake native end proof, cursor mutation or speech qualification.
    fn window_install(sink: &EventSink, exit: &ExitSender, abandon: bool) -> Result<u8, ErrorCode> {
        use super::document_port::{AdmittedWindowInstall, WindowProgress};
        use okur_runtime::events::document_publication::*;
        fn rejected(error: DocumentAdmissionError) -> ErrorCode {
            eprintln!("Original window adapter review: {error:?}");
            match error {
                DocumentAdmissionError::WouldBlock => ErrorCode::Busy,
                DocumentAdmissionError::Stale => ErrorCode::Stale,
                DocumentAdmissionError::Protected => ErrorCode::Protected,
                DocumentAdmissionError::Unsupported => ErrorCode::Unsupported,
                DocumentAdmissionError::InvalidChunk => ErrorCode::InvalidBoundary,
            }
        }
        fn enter(
            object: ObjectRef,
            parent: Option<ObjectRef>,
            occurrence: u64,
            ordinal: u64,
            children: u64,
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
                    text: if parent.is_some() {
                        DocumentFieldPresence::Present
                    } else {
                        DocumentFieldPresence::Absent
                    },
                    value: DocumentFieldPresence::Absent,
                },
            })
        }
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
        let context = LiveContext {
            resolved: ScopeState {
                scope,
                object: Some(root),
                revision: Some(revision),
                text_revision: None,
            },
            permission: Permission::Granted,
            sensitivity: Sensitivity::Ordinary,
            editable: Fact::Known(false),
            health: ProviderHealth::Healthy,
        };
        let generation = sink
            .publish_live_contexts(sink.live_generation().ok_or(ErrorCode::Stale)?, &[context])?;
        let source = SourceRef {
            session: scope.session,
            provider: scope.provider,
            source: SourceId::FIRST,
        };
        sink.register_live_source(generation, source)?;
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
                    known_nodes: Some(3),
                },
                None,
                generation,
                sink.document_epoch().current(),
            )
            .map_err(rejected)?;
        let mut directory = t.reserve_directory(3).map_err(rejected)?;
        let mut assembly = directory.reserve_closed_assembly(&t).map_err(rejected)?;
        let mut storage = t.reserve_coverage_storage(3).map_err(rejected)?;
        let mut consumer = storage.start_linked(&mut t).map_err(rejected)?;
        let allowance = DocumentPageAllowance::new(3, 16 * 1024)?;
        let credit = consumer
            .reserve_page(allowance, 16 * 1024)
            .map_err(rejected)?;
        let request = credit.request();
        let header = DocumentPageHeader {
            key,
            sequence: request.sequence,
            requested: request.continuation,
            next: None,
        };
        let mut bytes = credit.allocate_bytes(8).map_err(rejected)?;
        bytes.bytes_mut().copy_from_slice(b"One.Two.");
        bytes.set_reply_len(8).map_err(rejected)?;
        let mut page = bytes.allocate_records(8).map_err(rejected)?;
        page.reserve_aom_headers(3).map_err(rejected)?;
        page.push(enter(root, None, 0, 0, 2)).map_err(rejected)?;
        page.push_aom_header(DocumentAomHeader {
            occurrence: 0,
            object: root,
            node: AomNode::new(0, Role::Document),
        })
        .map_err(rejected)?;
        let mut token = root.token;
        for (index, start) in [0usize, 4].into_iter().enumerate() {
            token = token.checked_next().ok_or(ErrorCode::Fault)?;
            let object = ObjectRef { token, ..root };
            let occurrence = u64::try_from(index + 1).map_err(|_| ErrorCode::Fault)?;
            page.push(enter(object, Some(root), occurrence, index as u64, 0))
                .map_err(rejected)?;
            page.push(DocumentPageRecord::Fragment {
                object,
                occurrence,
                field: DocumentTextField::Text,
                utf8_start: 0,
                coordinate: FragmentCoordinate::Numeric {
                    unit: OffsetUnit::Utf16,
                    start: 0,
                    end: 4,
                },
                page_start: start,
                page_end: start + 4,
                last: true,
                native_continuity_attested: false,
            })
            .map_err(rejected)?;
            page.push_aom_header(DocumentAomHeader {
                occurrence,
                object,
                node: AomNode::new(index + 1, Role::Paragraph),
            })
            .map_err(rejected)?;
            page.push(DocumentPageRecord::Leave { object, occurrence })
                .map_err(rejected)?;
        }
        page.push(DocumentPageRecord::Leave {
            object: root,
            occurrence: 0,
        })
        .map_err(rejected)?;
        if !matches!(consumer.stage(header, page), StructuredStage::Ready) {
            return Err(ErrorCode::Fault);
        }
        let page = match consumer.accept_pending() {
            StructuredAdmission::Accepted(page) => page,
            _ => return Err(ErrorCode::Fault),
        };
        // Occupy the actual four shared build slots with existing credit
        // objects, not a second ledger or simulated Busy result.
        let tx = consumer.transaction();
        let build = [
            tx.reserve_segment_build(1024, 0).map_err(rejected)?,
            tx.reserve_segment_build(1024, 0).map_err(rejected)?,
            tx.reserve_segment_build(1024, 0).map_err(rejected)?,
            tx.reserve_segment_build(1024, 0).map_err(rejected)?,
        ];
        let mut install = AdmittedWindowInstall::new(tx, &mut assembly, &mut directory, page);
        if install.step() != WindowProgress::Progress
            || install.step() != WindowProgress::Busy
            || install.step() != WindowProgress::Busy
            || tx.terminal().is_some()
        {
            return Err(ErrorCode::Fault);
        }
        drop(build);
        if abandon {
            drop(install);
            if tx.terminal() != Some(DocumentTerminal::Cancelled) {
                return Err(ErrorCode::Fault);
            }
        } else {
            let mut drained = false;
            for _ in 0..8 {
                match install.step() {
                    WindowProgress::Progress => {}
                    WindowProgress::PageDrained => {
                        drained = true;
                        break;
                    }
                    _ => return Err(ErrorCode::Fault),
                }
            }
            if !drained || install.step() != WindowProgress::Rejected(DocumentAdmissionError::Stale)
            {
                return Err(ErrorCode::Fault);
            }
            drop(install);
            // Extra step on a drained page must not cancel this original
            // transfer. Both shared semantic windows remain resident.
            if tx.terminal().is_some() {
                return Err(ErrorCode::Fault);
            }
            for (ordinal, expected) in [(0, "One."), (2, "Two.")] {
                match directory.lookup(tx, ordinal).map_err(rejected)? {
                    DocumentWindowLookup::Resident(pin) if pin.buffer().text.contains(expected) => {
                    }
                    _ => return Err(ErrorCode::Fault),
                }
            }
            let coverage = assembly
                .coverage(tx, consumer.accepted_coverage().map_err(rejected)?)
                .map_err(rejected)?;
            if coverage.nodes() != 3 || coverage.source_utf8_bytes() != 8 {
                return Err(ErrorCode::Fault);
            }
        }
        drop(consumer);
        drop(storage);
        drop(assembly);
        drop(directory);
        if abandon {
            if t.terminal() != Some(DocumentTerminal::Cancelled)
                || t.terminate(DocumentTerminal::Cancelled)
            {
                return Err(ErrorCode::Fault);
            }
        } else if t.terminate(DocumentTerminal::Complete)
            || !t.terminate(DocumentTerminal::Cancelled)
        {
            return Err(ErrorCode::Fault);
        }
        drop(t);
        if !sink.document_cache_usage().is_some_and(|u| u.0 == 0)
            || !sink.ingress_bytes().is_some_and(|u| u.0 == 0)
        {
            return Err(ErrorCode::Fault);
        }
        println!(
            r#"{{"event":"macos_production_window_install","status":"PASS","abandon":{abandon},"actual_build_pressure":true,"same_admitted_page":true,"cache_drained":true,"ingress_drained":true,"complete":false,"live_cursor":false,"native_acquired":false}}"#
        );
        exit.send(ExitReason::Interrupted);
        Ok(1)
    }

    fn run(sink: &EventSink, active: &AtomicBool, exit: &ExitSender) -> Result<u8, ErrorCode> {
        match std::env::var("ALLALOUD_MAC_PRODUCTION_REVIEW_MODE").as_deref() {
            Ok("window-install") => return window_install(sink, exit, false),
            Ok("window-abandon") => return window_install(sink, exit, true),
            _ => {}
        }

        let pid = std::env::var("ALLALOUD_DOC_P01_FIXTURE_PID")
            .ok()
            .and_then(|v| v.parse::<i32>().ok())
            .filter(|v| *v > 0)
            .ok_or(ErrorCode::Stale)?;
        let dir = std::env::var_os("ALLALOUD_DOC_P01_FIXTURE_DIRECTORY")
            .map(std::path::PathBuf::from)
            .ok_or(ErrorCode::Stale)?;
        let witness = format!("{pid}:linked-rich:1");
        let path = dir.join("rich-revision");
        if !xa11y_macos::reader_accessibility_trusted() {
            println!(r#"{{"event":"macos_production_registration","status":"BLOCKED"}}"#);
            exit.send(ExitReason::Interrupted);
            return Ok(1);
        }
        // Independent TEST-ONLY provider authority. No arbitrary AX app,
        // field content, speech or input is examined by this qualification.
        let allowed = || {
            active.load(Ordering::Acquire)
                && !sink.is_closed()
                && xa11y_macos::reader_accessibility_trusted()
                && !super::secure_input_active()
                && xa11y_macos::reader_frontmost_pid() == Some(pid)
                && xa11y_macos::reader_application_matches(pid, &["org.allaloud.validation"])
                && journal(&path, witness.as_bytes())
        };
        let started = Instant::now();
        while !allowed() {
            if started.elapsed() >= Duration::from_secs(3) {
                return Err(ErrorCode::Deadline);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut reader = ReaderSession::new().map_err(|_| ErrorCode::NativeFailure)?;
        let provider = ProviderInstanceId::FIRST;
        let mut registration =
            ProviderRegistration::prepare(&mut reader, sink, SessionId::FIRST, provider, allowed)?;
        let structural = registration.structural_scope();
        if structural.object.is_some()
            || structural.revision.is_some()
            || structural.text_revision.is_some()
            || registration.owner().is_some()
            || sink.live_lease(provider).is_some()
            || registration.original_authority().is_ok()
        {
            return Err(ErrorCode::Fault);
        }
        // Test-only publication by the existing host boundary. The general
        // registration module does not create this ordinary grant.
        let context = LiveContext {
            resolved: structural,
            permission: Permission::Granted,
            sensitivity: Sensitivity::Ordinary,
            editable: Fact::Unknown,
            health: ProviderHealth::Healthy,
        };
        let capture = registration.capture_generation();
        let generation = sink.publish_live_contexts(capture, &[context])?;
        let epoch = sink.document_epoch().current();
        let mut foreign = context;
        foreign.resolved.scope.provider = provider.checked_next();
        if registration.register_published(generation, foreign, epoch, allowed)
            != Err(ErrorCode::Stale)
            || registration.owner().is_some()
        {
            return Err(ErrorCode::Fault);
        }
        let mut unknown = context;
        unknown.sensitivity = Sensitivity::Unknown;
        if registration.register_published(generation, unknown, epoch, allowed)
            != Err(ErrorCode::Protected)
            || registration.owner().is_some()
        {
            return Err(ErrorCode::Fault);
        }
        registration.register_published(generation, context, epoch, allowed)?;
        registration.validate_original(allowed)?;
        if registration.original_authority()? != (generation, context, epoch)
            || registration
                .owner()
                .ok_or(ErrorCode::Fault)?
                .pending_command_request()?
                .is_some()
        {
            return Err(ErrorCode::Fault);
        }
        let retired = Instant::now();
        // Denial of the ORIGINAL owner policy (not a new native observation).
        // Actual C1 owner destruction must revoke the original provider.
        if registration.validate_original(|| false) != Err(ErrorCode::PermissionDenied)
            || registration.owner().is_some()
            || registration.original_reader().is_ok()
            || registration.original_authority().is_ok()
            || sink.live_lease(provider).is_some()
            || !sink.is_closed()
            || registration.validate_original(|| true) != Err(ErrorCode::Stale)
        {
            return Err(ErrorCode::Fault);
        }
        if registration.register_published(generation, context, epoch, || true)
            != Err(ErrorCode::Stale)
        {
            return Err(ErrorCode::Fault);
        }
        println!(
            r#"{{"event":"macos_production_registration","status":"PASS","general_structure":true,"no_initial_grant":true,"foreign_rejected":true,"unknown_rejected":true,"actual_c1_owner":true,"original_revoked":true,"no_reattach":true,"content_acquired":false,"retirement_us":{}}}"#,
            retired.elapsed().as_micros()
        );
        Ok(3)
    }

    struct Source {
        exit: ExitSender,
        active: Arc<AtomicBool>,
        status: Arc<AtomicU8>,
        joined: Arc<AtomicBool>,
        worker: Option<std::thread::JoinHandle<()>>,
    }
    impl EventSource for Source {
        fn start(&mut self, sink: EventSink) -> Result<(), RuntimeError> {
            self.stop()?;
            self.active.store(true, Ordering::Release);
            let active = self.active.clone();
            let exit = self.exit.clone();
            let status = self.status.clone();
            self.worker = Some(std::thread::spawn(move || {
                match run(&sink, &active, &exit) {
                    Ok(code) => status.store(code, Ordering::Release),
                    Err(error) => {
                        eprintln!("Production registration review failed: {error:?}");
                        status.store(2, Ordering::Release);
                        exit.send(ExitReason::RuntimeFault);
                    }
                }
            }));
            Ok(())
        }
        fn stop(&mut self) -> Result<(), RuntimeError> {
            self.active.store(false, Ordering::Release);
            let deadline = Instant::now() + Duration::from_secs(2);
            while self.worker.as_ref().is_some_and(|w| !w.is_finished()) {
                if Instant::now() >= deadline {
                    return Err(RuntimeError::EventSource(
                        "Original native review owner did not drain".into(),
                    ));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            if let Some(worker) = self.worker.take() {
                worker.join().map_err(|_| {
                    RuntimeError::EventSource("Original native review owner failed".into())
                })?;
                self.joined.store(true, Ordering::Release);
                println!(r#"{{"event":"macos_production_registration_owner_join","joined":true}}"#);
            }
            Ok(())
        }
        fn is_active(&self) -> bool {
            self.active.load(Ordering::Acquire)
        }
    }
    struct NoUi;
    impl UiSpawner for NoUi {
        fn spawn(&self, _: &std::path::Path) -> Option<UiProcess> {
            None
        }
    }
    pub async fn main() -> std::process::ExitCode {
        let status = Arc::new(AtomicU8::new(0));
        let joined = Arc::new(AtomicBool::new(false));
        let exits = Exits::new();
        let platform = Platform {
            keyboard_hook: Box::new(okur_runtime::MockKeyboardHook::new()),
            event_source: Box::new(Source {
                exit: exits.sender(),
                active: Arc::new(AtomicBool::new(false)),
                status: status.clone(),
                joined: joined.clone(),
                worker: None,
            }),
            synthesizers: Arc::new(okur_runtime::SilentSynthesizers),
            ui_spawner: Box::new(NoUi),
            actions: None,
            clock: None,
            sounds: None,
            start_options: None,
        };
        let mut settings = Settings::default();
        settings.voice.synthesizer = Synthesizer::NoSpeech;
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
        let outcome = tokio::time::timeout(
            Duration::from_secs(15),
            okur_runtime::host::run(platform, config, exits),
        )
        .await;
        let completion = status.load(Ordering::Acquire);
        if joined.load(Ordering::Acquire)
            && ((matches!(outcome, Ok(Ok(ExitReason::RuntimeFault))) && completion == 3)
                || (matches!(outcome, Ok(Ok(ExitReason::Interrupted))) && completion == 1))
        {
            std::process::ExitCode::SUCCESS
        } else {
            eprintln!(
                "Original registration host outcome: {outcome:?}; joined={}",
                joined.load(Ordering::Acquire)
            );
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(target_os = "macos")]
#[tokio::main]
async fn main() -> std::process::ExitCode {
    scenario::main().await
}

#[cfg(not(target_os = "macos"))]
fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(77)
}
