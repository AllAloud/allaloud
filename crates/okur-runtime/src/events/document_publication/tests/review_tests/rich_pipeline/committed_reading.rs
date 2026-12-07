//! New focused common integration test, to include as a child of
//! document_publication/tests/review_tests/rich_pipeline.rs.
//! Uses existing sole reducer and controlled command commitment, actual
//! shared directory and binding, actual live writer contention. No
//! physical input, native acquisition or acoustic claim. Controlled speech
//! callbacks use the actual selected W2 manager and retained receipts.
use super::*;
use crate::command_admission::tests::{
    commit_reading, queue_reading, reading_fixture, rearm, typed_reading_fixture,
};
use crate::command_admission::TerminalOutcome;
use crate::events::qualification::with_live_writer;
use crate::host::committed_reading::{
    AttachProgress, AttachedReading, CommittedReading, HostReading, ReadingService, ReadingStart,
};
use crate::host::{FocusRouteDriver, SharedReadingOwner};
use crate::speech::output_port::{
    CallbackDisposition, NativeDispatch, NativeProgress, NativeProgressReceipt, NativeTerminal,
    OutputPort, OutputTag, PreparedDispatch, ReleasedNativeDispatch, Route,
};
use crate::speech::{SilentSynthesizers, TtsManager};
use crate::synthesizer::{TtsEngine, TtsError, VoiceInfo};
use okur_core::settings::{SayAllUnit, Synthesizer};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

// Positive Busy is a lock-contention oracle, not a race against the
// independent 250ms health expiry. Hold the real exclusive live lock
// directly, as in the owned plain host regression. The separate
// cross-thread writer probes below still cover independent replacement
// and retirement while a writer is held.
fn with_original_writer<T>(sink: &EventSink, probe: impl FnOnce() -> T) -> Result<T, String> {
    sink.with_live_write_held(probe)
        .map_err(|error| format!("original writer acquisition: {error:?}"))
}

#[test]
fn committed_host_reading_retains_exact_demand_under_writer_contention() -> Result<(), String> {
    let map = |e: ErrorCode| format!("semantic: {e:?}");
    let reject = |e: Rejection| format!("document: {e:?}");
    for mode in [
        "install",
        "withdraw",
        "revision",
        "resident",
        "refuse",
        "host",
        "host-prepared",
        "host-replacement",
    ] {
        let (mut f, port, typed) = if matches!(mode, "host" | "host-prepared" | "host-replacement")
        {
            let (f, focus, connection, native) = typed_reading_fixture()?;
            let port = connection.port().ok_or("attached W2 port")?;
            (f, port, Some((focus, connection, native)))
        } else {
            let (f, port) = reading_fixture()?;
            (f, port, None)
        };
        let generation = f.eligibility.lease.generation;
        let source = SourceId::FIRST.checked_next().ok_or("source")?;
        let (mut transaction, key) = begin(&f.sink, f.context, generation, source).map_err(map)?;
        let mut directory = transaction.reserve_directory(2).map_err(reject)?;
        let mut assembly = directory
            .reserve_closed_assembly(&transaction)
            .map_err(reject)?;
        let mut storage = transaction.reserve_coverage_storage(16).map_err(reject)?;
        let mut consumer = storage.start_linked(&mut transaction).map_err(reject)?;
        let reference = root_header().with_children(vec![
            AomNode::new(1, Role::Paragraph).with_text("First paragraph."),
            AomNode::new(2, Role::Paragraph).with_text("Other resident paragraph."),
        ]);
        let mut bytes = Vec::new();
        payload_tree(&reference, &mut bytes);
        let credit = consumer
            .reserve_page(page_allowance().map_err(map)?, 64 * 1024)
            .map_err(reject)?;
        let request = credit.request();
        let mut acquired = credit.allocate_bytes(bytes.len()).map_err(reject)?;
        acquired.bytes_mut().copy_from_slice(&bytes);
        let mut page = acquired.allocate_records(16).map_err(reject)?;
        page.reserve_aom_headers(3).map_err(reject)?;
        let root = key.root.object;
        let mut producer = FixtureProducer {
            root,
            next_occurrence: 1,
            token: root.token,
            byte_offset: 0,
        };
        let children = producer
            .enter(
                &mut page,
                reference.clone(),
                DocumentNodePosition {
                    object: root,
                    parent: None,
                    ordinal: 0,
                },
                0,
                None,
                2,
            )
            .map_err(map)?;
        for (ordinal, child) in children.into_iter().enumerate() {
            producer
                .subtree(&mut page, child, root, 0, ordinal as u64)
                .map_err(map)?;
        }
        page.push(DocumentPageRecord::Leave {
            object: root,
            occurrence: 0,
        })
        .map_err(reject)?;
        let header = DocumentPageHeader {
            key,
            sequence: request.sequence,
            requested: request.continuation,
            next: None,
        };
        assert!(matches!(
            consumer.stage(header, page),
            StructuredStage::Ready
        ));
        let page = match consumer.accept_pending() {
            StructuredAdmission::Accepted(page) => page,
            _ => return Err("original admitted page".into()),
        };
        for _ in 0..2 {
            assert_eq!(
                assembly.ingest_page(consumer.transaction(), &page),
                Ok(ClosedPageProgress::UnitReady)
            );
            assembly
                .prepare_staged(consumer.transaction(), &mut directory)
                .map_err(reject)?;
            assert!(matches!(
                assembly.install(consumer.transaction(), &mut directory),
                ClosedBlockInstallation::Installed { .. }
            ));
        }
        drop(page);
        let tx = consumer.transaction();
        let descriptor = directory
            .closed_descriptor(tx, 0)
            .map_err(reject)?
            .ok_or("first window")?;
        let other = directory
            .closed_descriptor(tx, descriptor.anchor.range.logical_end)
            .map_err(reject)?
            .ok_or("other window")?;
        let original = if matches!(
            mode,
            "resident" | "host" | "host-prepared" | "host-replacement"
        ) {
            match directory.lookup(tx, 0).map_err(reject)? {
                DocumentWindowLookup::Resident(pin) => pin,
                _ => return Err("original resident".into()),
            }
        } else {
            directory
                .evict(descriptor.anchor.range)
                .ok_or("evicted original")?
        };
        let other_pin = match directory
            .lookup(tx, other.anchor.range.logical_start)
            .map_err(reject)?
        {
            DocumentWindowLookup::Resident(pin) => pin,
            _ => return Err("other resident".into()),
        };

        // Real existing command commitment from the existing C1 fixture.
        // No second owner, forged output origin or synthetic terminal.
        let admission = f.sink.command_admission().ok_or("registered lane")?;
        if let Some((focus, connection, native)) = typed {
            let binding = Arc::new(
                tx.bind_reading(
                    &admission,
                    DocumentReadingOrigin {
                        root: key.root,
                        scope: f.context.resolved.scope,
                        generation,
                        document_epoch: f.eligibility.document_epoch,
                    },
                )
                .map_err(reject)?,
            );
            drop(consumer);
            let replacement_tx = if mode == "host-replacement" {
                Some(
                    begin(
                        &f.sink,
                        f.context,
                        generation,
                        source.checked_next().ok_or("replacement source")?,
                    )
                    .map_err(map)?
                    .0,
                )
            } else {
                None
            };
            let replacement = replacement_tx
                .as_ref()
                .map(|replacement| {
                    replacement
                        .bind_reading(&admission, binding.origin())
                        .map(Arc::new)
                })
                .transpose()
                .map_err(reject)?;
            if let Some(next) = &replacement {
                assert_eq!(next.origin(), binding.origin());
                assert_ne!(next.key(), binding.key());
            }
            let use_replacement = Arc::new(AtomicBool::new(false));
            let calls = Arc::new(Mutex::new(None));
            let invoked = Arc::new(AtomicUsize::new(0));
            let stopped = Arc::new(AtomicUsize::new(0));
            let selected = Arc::new(AtomicUsize::new(0));
            let drained = Arc::new(AtomicUsize::new(0));
            let prepared_only = mode == "host-prepared";
            let owner = ControlledHostOwner {
                binding,
                replacement,
                use_replacement: use_replacement.clone(),
                transaction,
                directory,
                manager: recording_manager(calls.clone()),
                calls,
                invoked: invoked.clone(),
                stopped: stopped.clone(),
                selected: selected.clone(),
                drained: drained.clone(),
                prepared_only,
                prepared: None,
                native: None,
                progress: None,
                terminal: None,
                completed: None,
            };
            let mut driver =
                FocusRouteDriver::new_reading_fixture(Box::new(focus), connection, Box::new(owner));
            let engine = Mutex::new(okur_core::ScreenReaderEngine::new(
                okur_core::VirtualCursor::new(okur_core::VirtualBuffer::from_aom(&root_header())),
                Box::new(TtsManager::silent()),
            ));
            assert!(driver.reading_ready(
                &admission,
                generation,
                Some(f.eligibility.document_epoch)
            ));
            admission.publish_fixture_readiness(generation, true);
            rearm(&mut f)?;
            let id = queue_reading(&mut f)?;
            let mut records = Vec::new();
            driver.service(&mut f.reducer, &f.sink, &engine, Some(generation), |r| {
                records.push(r)
            });
            assert_eq!(admission.accounting().running, 1);
            with_live_writer(&f.sink, || {
                driver.service(&mut f.reducer, &f.sink, &engine, Some(generation), |r| {
                    records.push(r)
                });
            })?;
            assert_eq!(admission.accounting().running, 1);
            assert_eq!(invoked.load(Ordering::Relaxed), 0);
            for _ in 0..32 {
                driver.service(&mut f.reducer, &f.sink, &engine, Some(generation), |r| {
                    records.push(r)
                });
                if (prepared_only && selected.load(Ordering::Relaxed) == 1)
                    || (!prepared_only && invoked.load(Ordering::Relaxed) == 2)
                {
                    break;
                }
            }
            let expected_invocations = if prepared_only { 0 } else { 2 };
            let expected_completed = if prepared_only { 0 } else { 1 };
            assert_eq!(
                selected.load(Ordering::Relaxed),
                if prepared_only { 1 } else { 2 }
            );
            assert_eq!(invoked.load(Ordering::Relaxed), expected_invocations);
            assert_eq!(records.len(), 1);
            assert!(records
                .iter()
                .any(|r| r.id == id && r.outcome == TerminalOutcome::Completed));
            assert_eq!(
                port.accounting().map_err(map)?.completed,
                expected_completed
            );
            // Stop either the exact prepared tag before any native call,
            // or the second active controlled operation. No new dispatch.
            if mode == "host-replacement" {
                // Independent new transfer with equal original scope,
                // generation and revision must retire the old output,
                // not permit old command/receipt adoption by the new pin.
                use_replacement.store(true, Ordering::Release);
                assert!(driver.reading_ready(
                    &admission,
                    generation,
                    Some(f.eligibility.document_epoch)
                ));
                assert_ne!(
                    admission.activation_state(),
                    crate::command_admission::ActivationState::Armed
                );
            } else {
                admission.emergency_stop();
            }
            for _ in 0..8 {
                driver.service(&mut f.reducer, &f.sink, &engine, None, |r| records.push(r));
            }
            assert_eq!(
                stopped.load(Ordering::Relaxed),
                if prepared_only { 0 } else { 1 }
            );
            assert_eq!(invoked.load(Ordering::Relaxed), expected_invocations);
            assert_eq!(drained.load(Ordering::Relaxed), 1);
            assert_eq!(port.accounting().map_err(map)?.charged_bytes, 0);
            assert_eq!(records.len(), 1);
            assert!(admission.accounting().balanced());
            drop((
                driver,
                port,
                original,
                other_pin,
                native,
                assembly,
                storage,
                replacement_tx,
            ));
            assert_eq!(f.sink.document_cache_usage().ok_or("charge")?.0, 0);
            continue;
        }
        let work = commit_reading(&mut f)?;
        let id = work.id();
        let mut attachment =
            CommittedReading::begin(work, &port, tx, &directory, SayAllUnit::Line).map_err(map)?;
        assert!(matches!(
            attachment.step().map_err(map)?,
            AttachProgress::Pending
        ));
        let before = admission.accounting();
        assert_eq!(before.running, 1);
        let charge = f.sink.document_cache_usage().ok_or("charge")?.0;
        assert!(matches!(
            with_original_writer(&f.sink, || attachment.step())?.map_err(map)?,
            AttachProgress::Busy
        ));
        assert_eq!(admission.accounting(), before);
        assert_eq!(f.sink.document_cache_usage().ok_or("charge")?.0, charge);
        assert!(matches!(
            attachment.step().map_err(map)?,
            AttachProgress::Pending
        ));
        assert!(matches!(
            with_original_writer(&f.sink, || attachment.step())?.map_err(map)?,
            AttachProgress::Busy
        ));
        if mode == "refuse" {
            let outcome = TerminalOutcome::CancelledBeforeExecution;
            match attachment.refuse(outcome).map_err(map)? {
                AttachProgress::Refused(actual) => assert_eq!(actual, outcome),
                _ => return Err("explicit refusal was not terminal".into()),
            }
            assert!(matches!(attachment.step(), Err(ErrorCode::Stale)));
            drop(attachment);
            let terminal = admission.take_terminal().ok_or("refusal terminal")?;
            assert_eq!(terminal.id, id);
            assert_eq!(terminal.outcome, outcome);
            assert!(admission.take_terminal().is_none());
            assert!(admission.accounting().balanced());
            assert_eq!(admission.accounting().running, 0);
            assert_eq!(port.accounting().map_err(map)?.attempted, 0);
            assert!(directory.next_request().is_none());
            drop((port, original, other_pin));
            drop(consumer);
            drop((assembly, directory, storage));
            drop(transaction);
            assert_eq!(f.sink.document_cache_usage().ok_or("charge")?.0, 0);
            assert_eq!(ingress(&f.sink).map_err(map)?.1, 0);
            continue;
        }
        let mut attached = match attachment.step().map_err(map)? {
            AttachProgress::Accepted(attached) => attached,
            _ => return Err("original attachment not accepted".into()),
        };
        assert!(matches!(attachment.step(), Err(ErrorCode::Stale)));
        drop(attachment);
        assert_eq!(admission.accounting().running, 0);
        assert_eq!(admission.accounting().terminal, before.terminal + 1);
        assert!(admission.accounting().balanced());
        let terminal = admission.take_terminal().ok_or("original terminal")?;
        assert_eq!(terminal.id, id);
        assert_eq!(terminal.outcome, TerminalOutcome::Completed);
        assert!(admission.take_terminal().is_none());

        match &attached.start {
            ReadingStart::Resident(cursor) if mode == "resident" => {
                assert_eq!(
                    cursor.offset,
                    original
                        .buffer()
                        .lines
                        .first()
                        .ok_or("resident line")?
                        .start_offset
                );
                assert!(directory.next_request().is_none());
                assert_eq!(port.accounting().map_err(map)?.attempted, 0);
                let calls = Arc::new(Mutex::new(None));
                let mut manager = recording_manager(calls.clone());
                let route = Route {
                    backend_revision: 1,
                    settings_revision: 1,
                };
                // Exercise all resident units before crossing the original
                // next-window boundary. No repeated native acquisition.
                drop(directory.evict(other.anchor.range));
                for _ in descriptor.start.lines..descriptor.end.lines {
                    exercise_host_output(
                        &mut attached,
                        &port,
                        tx,
                        &mut directory,
                        &f.sink,
                        &mut manager,
                        route,
                        &calls,
                    )?;
                }
                let next = match attached
                    .service(&port, tx, &mut directory, &manager, route, 512, None)
                    .map_err(map)?
                {
                    ReadingService::Demand(request) => request,
                    _ => return Err("original next-window demand".into()),
                };
                assert_eq!(next.descriptor(), other);
                assert_eq!(
                    attached
                        .service(&port, tx, &mut directory, &manager, route, 512, None)
                        .map_err(map)?,
                    ReadingService::WaitingForDemand
                );
                assert!(attached.cancel_initial(&mut directory));
                assert!(directory.next_request().is_none());
                assert_eq!(port.accounting().map_err(map)?.charged_bytes, 0);
                drop((attached, port, original, other_pin));
                drop(consumer);
                drop((assembly, directory, storage));
                drop(transaction);
                assert_eq!(f.sink.document_cache_usage().ok_or("charge")?.0, 0);
                assert_eq!(ingress(&f.sink).map_err(map)?.1, 0);
                continue;
            }
            ReadingStart::Demand(d) if mode != "resident" && *d == descriptor => {}
            _ => return Err("wrong original reading start".into()),
        }
        let request = attached
            .request_initial(&port, tx, &mut directory)
            .map_err(map)?
            .ok_or("first exact demand")?;
        attached
            .validate_native_demand(&port, tx, &directory, request)
            .map_err(map)?;
        assert_eq!(
            directory.validate_unclaimed_closed_refetch(tx, request),
            Ok(())
        );
        assert_eq!(
            with_original_writer(&f.sink, || directory
                .validate_unclaimed_closed_refetch(tx, request))?,
            Err(Rejection::WouldBlock)
        );
        assert_eq!(
            with_original_writer(&f.sink, || attached
                .validate_native_demand(&port, tx, &directory, request))?,
            Err(ErrorCode::Busy)
        );
        assert_eq!(
            with_original_writer(&f.sink, || attached.request_initial(
                &port,
                tx,
                &mut directory
            ))?,
            Err(ErrorCode::Busy)
        );
        assert_eq!(
            attached.request_initial(&port, tx, &mut directory),
            Ok(None)
        );
        assert_eq!(
            attached.finish_initial(&port, tx, &directory),
            Err(ErrorCode::Busy)
        );
        let queued = directory.next_request();
        assert!(queued.is_some());
        // A distinct resident descriptor must not be adopted or overwrite
        // the exact queued demand. Busy is also an acceptable refusal.
        assert!(attached
            .reader
            .request_refetch(&port, &attached.session, tx, &mut directory, other)
            .is_err());
        assert_eq!(directory.next_request(), queued);
        let credit = directory
            .reserve_closed_refetch(tx, request, page_allowance().map_err(map)?, 64 * 1024)
            .map_err(reject)?;
        // Advisory W3 validation prevents a second acquisition claim,
        // while the same retained host demand remains valid for stages
        // on the original credit.
        assert_eq!(
            directory.validate_unclaimed_closed_refetch(tx, request),
            Err(Rejection::WouldBlock)
        );
        attached
            .validate_native_demand(&port, tx, &directory, request)
            .map_err(map)?;
        let fresh = root_header().with_children(vec![reference
            .children
            .first()
            .ok_or("first child")?
            .clone()]);
        // Controlled acquisition result; the actual Mac provider remains
        // separately qualified. Do not repeat acquisition after contention.
        let observation = ClosedRefetchObservation {
            source: key.source,
            before: f.context.resolved,
            after: f.context.resolved,
            range: descriptor.anchor.range,
            sensitivity: Sensitivity::Ordinary,
        };
        let mut retained = credit.stage(observation, Permission::Granted, fresh);
        let charge = f.sink.document_cache_usage().ok_or("charge")?.0;
        let ingress_before = ingress(&f.sink).map_err(map)?;
        with_original_writer(&f.sink, || {
            assert!(matches!(
                attached
                    .reader
                    .line(&port, &attached.session, tx, &directory, 0),
                Err(ErrorCode::Busy)
            ));
            assert_eq!(retained.prepare(), Err(Rejection::WouldBlock));
            assert_eq!(retained.request(), Some(request));
        })?;
        assert_eq!(f.sink.document_cache_usage().ok_or("charge")?.0, charge);
        assert_eq!(ingress(&f.sink).map_err(map)?, ingress_before);
        retained.prepare().map_err(reject)?;
        with_original_writer(&f.sink, || {
            assert!(matches!(retained.try_finish(), Err(Rejection::WouldBlock)));
            assert_eq!(retained.request(), Some(request));
        })?;
        assert_eq!(f.sink.document_cache_usage().ok_or("charge")?.0, charge);
        let pending = retained.try_finish().map_err(reject)?;
        assert!(retained.request().is_none());
        drop(retained);
        let pending = match with_original_writer(&f.sink, || {
            directory.install_closed_refetch(tx, pending)
        })? {
            ClosedRefetchInstallation::Retry(pending) => pending,
            _ => return Err("shared install contention did not retain original result".into()),
        };
        assert_eq!(directory.next_request(), queued);
        if mode == "withdraw" {
            // Real original W2 session cancellation while the actual
            // writer is held wins independently of shared contention.
            with_live_writer(&f.sink, || {
                assert!(attached.cancel_initial(&mut directory));
                assert!(matches!(
                    attached
                        .reader
                        .line(&port, &attached.session, tx, &directory, 0),
                    Err(ErrorCode::Stale)
                ));
            })?;
            drop(pending);
            assert!(!attached.cancel_initial(&mut directory));
            assert_eq!(
                attached.validate_native_demand(&port, tx, &directory, request),
                Err(ErrorCode::Stale)
            );
            assert!(tx.terminal().is_none());
            let pin = match directory
                .lookup(tx, other.anchor.range.logical_start)
                .map_err(reject)?
            {
                DocumentWindowLookup::Resident(pin) => pin,
                _ => return Err("withdrawal retired unrelated resident".into()),
            };
            assert!(std::sync::Arc::ptr_eq(&pin, &other_pin));
            assert!(matches!(
                directory.lookup(tx, 0),
                Ok(DocumentWindowLookup::Refetch(_))
            ));
        } else if mode == "revision" {
            let epoch = f.sink.document_epoch().current();
            with_live_writer(&f.sink, || {
                f.sink
                    .document_epoch()
                    .retire_if_current(epoch)
                    .map_err(map)?;
                assert!(matches!(
                    attached
                        .reader
                        .line(&port, &attached.session, tx, &directory, 0),
                    Err(ErrorCode::Stale)
                ));
                Ok::<(), String>(())
            })??;
            assert!(matches!(
                directory.install_closed_refetch(tx, pending),
                ClosedRefetchInstallation::Rejected(Rejection::Stale)
            ));
            assert!(matches!(
                attached
                    .reader
                    .line(&port, &attached.session, tx, &directory, 0),
                Err(ErrorCode::Stale)
            ));
        } else {
            assert!(matches!(
                directory.install_closed_refetch(tx, pending),
                ClosedRefetchInstallation::Installed
            ));
            let restored = match attached
                .reader
                .line(&port, &attached.session, tx, &directory, 0)
                .map_err(map)?
            {
                ClosedLineLookup::Resident { segment, .. } => segment,
                _ => return Err("original bound line not resident".into()),
            };
            assert_eq!(restored.buffer().text, original.buffer().text);
            assert_eq!(restored.closed_position(), original.closed_position());
            // Same original binding initializes the existing shared
            // cursor only after demand installation, not on Busy.
            assert_eq!(
                with_original_writer(&f.sink, || attached.finish_initial(&port, tx, &directory))?,
                Err(ErrorCode::Busy)
            );
            attached
                .finish_initial(&port, tx, &directory)
                .map_err(map)?;
            let ReadingStart::Resident(cursor) = &attached.start else {
                return Err("original host cursor not installed".into());
            };
            assert_eq!(
                cursor.offset,
                restored.buffer().lines.first().ok_or("line")?.start_offset
            );
        }
        assert!(directory.next_request().is_none());
        assert_eq!(port.accounting().map_err(map)?.attempted, 0);
        if mode == "install" {
            let calls = Arc::new(Mutex::new(None));
            let mut manager = recording_manager(calls.clone());
            let route = Route {
                backend_revision: 1,
                settings_revision: 1,
            };
            // Same controlled provider and selected output observation,
            // renewed only while the original authority is still current.
            // The production 250ms leases and original session/epoch are
            // unchanged; a gap fails rather than resurrecting the reader.
            assert!(port
                .reading_session_current(&attached.session)
                .map_err(map)?);
            let before = admission.output_state();
            assert_eq!(
                f.sink
                    .publish_live_contexts(generation, &[f.context])
                    .map_err(map)?,
                generation
            );
            let ticket = port.health_ticket().map_err(map)?;
            let after = port
                .report_health(
                    ticket,
                    crate::speech::output_port::HealthEvidence::SelectedUsable {
                        observed_at: std::time::Instant::now(),
                    },
                )
                .map_err(map)?;
            assert_eq!(after, before, "original output epoch must remain unchanged");
            assert!(port
                .reading_session_current(&attached.session)
                .map_err(map)?);
            exercise_host_output(
                &mut attached,
                &port,
                tx,
                &mut directory,
                &f.sink,
                &mut manager,
                route,
                &calls,
            )?;
            assert_eq!(port.accounting().map_err(map)?.charged_bytes, 0);
        }
        attached.cancel_initial(&mut directory);
        drop((attached, port, original, other_pin));
        drop(consumer);
        drop((assembly, directory, storage));
        // The exact transaction remains owned by the original caller.
        // No Complete is inferred from resident or refetched windows.
        assert!(transaction
            .terminal()
            .is_none_or(|terminal| terminal != DocumentTerminal::Complete));
        drop(transaction);
        assert_eq!(f.sink.document_cache_usage().ok_or("charge")?.0, 0);
        assert_eq!(ingress(&f.sink).map_err(map)?.1, 0);
        drop(f);
    }
    Ok(())
}

// Controlled adapter only. The actual runtime TtsManager still owns
// selection, preparation and invocation; no acoustic claim.
type Calls = Arc<Mutex<Option<(String, u64)>>>;
struct RecordingEngine(Calls);

impl TtsEngine for RecordingEngine {
    fn name(&self) -> &str {
        "Host reading receipt fixture"
    }
    fn speak(&mut self, _: &str, _: bool) -> Result<(), TtsError> {
        Err(TtsError::Unsupported("expected marked speech".into()))
    }
    fn speak_marked(&mut self, text: &str, mark: u64, _: i32, _: bool) -> Result<(), TtsError> {
        *self
            .0
            .lock()
            .map_err(|_| TtsError::InitFailed("fixture".into()))? = Some((text.to_owned(), mark));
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

fn recording_manager(calls: Calls) -> TtsManager {
    TtsManager::with_engine(
        Arc::new(SilentSynthesizers),
        Box::new(RecordingEngine(calls)),
        Synthesizer::Auto,
    )
}

#[allow(clippy::too_many_arguments)]
fn exercise_host_output(
    attached: &mut AttachedReading,
    port: &OutputPort,
    tx: &DocumentTransaction,
    directory: &mut DocumentDirectory,
    sink: &EventSink,
    manager: &mut TtsManager,
    route: Route,
    calls: &Calls,
) -> Result<(), String> {
    let map = |e: ErrorCode| format!("semantic: {e:?}");
    let before = port.accounting().map_err(map)?;
    assert_eq!(
        with_original_writer(sink, || attached
            .service(port, tx, directory, manager, route, 512, None))?,
        Err(ErrorCode::Busy)
    );
    assert_eq!(port.accounting().map_err(map)?.committed, before.committed);
    let tag = match attached
        .service(port, tx, directory, manager, route, 512, None)
        .map_err(map)?
    {
        ReadingService::Queued(tag) => tag,
        _ => return Err("host did not queue original unit".into()),
    };
    assert_eq!(attached.pending_tag(), Some(tag));
    assert_eq!(
        attached
            .service(port, tx, directory, manager, route, 512, None)
            .map_err(map)?,
        ReadingService::WaitingForOutput(tag)
    );
    let ready = port.take_dispatch().map_err(map)?.ok_or("dispatch")?;
    assert_eq!(ready.tag(), tag);
    let mut native = port.begin_native_call(&ready).map_err(map)?;
    manager
        .invoke_fenced_speech(port, route, &mut native)
        .map_err(map)?;
    let (said, mark) = calls
        .lock()
        .map_err(|_| "calls")?
        .take()
        .ok_or("native invocation")?;
    assert!(!said.is_empty());
    assert_eq!(mark, tag.id());
    let mut started = native
        .retain_progress(NativeProgress::Started)
        .map_err(map)?;
    assert_eq!(
        started.acknowledge(port).map_err(map)?,
        CallbackDisposition::Current
    );
    let mark = native.logical_start_mark(tag.id()).ok_or("mark")?;
    let mut progress = native
        .retain_progress(NativeProgress::Mark(mark))
        .map_err(map)?;
    let mut terminal = native.release(NativeTerminal::Completed);
    assert_eq!(
        attached.acknowledge_terminal(port, tx, &mut terminal),
        Err(ErrorCode::Busy)
    );
    assert_eq!(
        with_original_writer(sink, || attached.acknowledge_mark(port, tx, &mut progress))?,
        Err(ErrorCode::Busy)
    );
    assert_eq!(attached.pending_tag(), Some(tag));
    assert_eq!(
        attached
            .acknowledge_mark(port, tx, &mut progress)
            .map_err(map)?,
        CallbackDisposition::Current
    );
    assert_eq!(
        attached
            .completed_window_anchor(port, tx, tag)
            .map_err(map)?,
        None
    );
    assert_eq!(
        with_original_writer(sink, || attached.acknowledge_terminal(
            port,
            tx,
            &mut terminal
        ))?,
        Err(ErrorCode::Busy)
    );
    assert_eq!(attached.pending_tag(), Some(tag));
    assert_eq!(
        attached
            .acknowledge_terminal(port, tx, &mut terminal)
            .map_err(map)?,
        CallbackDisposition::Current
    );
    assert_eq!(attached.pending_tag(), None);
    // If the native lease really expires, Stale wins over Busy. Record
    // the independent precondition instead of treating expiry as a
    // successful contention result.
    let deadline = port.health_deadline().map_err(map)?;
    assert!(
        port.reading_session_current(&attached.session)
            .map_err(map)?,
        "original authority lost before anchor contention; health remaining={:?}",
        deadline.saturating_duration_since(std::time::Instant::now())
    );
    assert_eq!(
        with_original_writer(sink, || attached.completed_window_anchor(port, tx, tag))?,
        Err(ErrorCode::Busy)
    );
    let anchor = attached
        .completed_window_anchor(port, tx, tag)
        .map_err(map)?
        .ok_or("original mapped completion")?;
    let ReadingStart::Resident(cursor) = attached.start() else {
        return Err("missing original cursor".into());
    };
    assert_eq!(anchor.local_utf8, cursor.offset);
    assert_eq!(Some(anchor.original.node_id), cursor.current_node_id);
    let descriptor = directory
        .closed_descriptor(tx, anchor.range.logical_start)
        .map_err(|e| format!("{e:?}"))?
        .ok_or("original window descriptor")?;
    assert_eq!(anchor.range, descriptor.anchor.range);
    assert_eq!(
        anchor.global_utf8,
        descriptor.start.utf8 + anchor.local_utf8 as u64
    );
    let after = port.accounting().map_err(map)?;
    assert_eq!(after.attempted, before.attempted + 1);
    assert_eq!(after.completed, before.completed + 1);
    assert_eq!(after.charged_bytes, 0);
    Ok(())
}

// Drive the actual production host driver with the real registered C1,
// W3 and W2 ports. The native observations are controlled fixture facts;
// no operating-system playback or acquisition qualification is claimed.
struct ControlledHostOwner {
    binding: Arc<DocumentReadingBinding>,
    replacement: Option<Arc<DocumentReadingBinding>>,
    use_replacement: Arc<AtomicBool>,
    transaction: DocumentTransaction,
    directory: DocumentDirectory,
    manager: TtsManager,
    calls: Calls,
    invoked: Arc<AtomicUsize>,
    stopped: Arc<AtomicUsize>,
    selected: Arc<AtomicUsize>,
    drained: Arc<AtomicUsize>,
    prepared_only: bool,
    prepared: Option<PreparedDispatch>,
    native: Option<NativeDispatch>,
    progress: Option<NativeProgressReceipt>,
    terminal: Option<ReleasedNativeDispatch>,
    completed: Option<OutputTag>,
}

impl SharedReadingOwner for ControlledHostOwner {
    fn attach(&mut self, _: &EventSink, _: &OutputPort) -> Result<(), crate::RuntimeError> {
        Ok(())
    }
    fn ready_binding(&mut self) -> Result<Option<Arc<DocumentReadingBinding>>, ErrorCode> {
        if self.use_replacement.load(Ordering::Acquire) {
            Ok(self.replacement.clone())
        } else {
            Ok(Some(self.binding.clone()))
        }
    }
    fn native_drained(&mut self, reading: Option<&HostReading>) -> Result<bool, ErrorCode> {
        let empty = self.prepared.is_none()
            && self.native.is_none()
            && self.progress.is_none()
            && self.terminal.is_none()
            && self.completed.is_none();
        if empty && reading.is_some() {
            self.drained.fetch_add(1, Ordering::Relaxed);
        }
        Ok(empty)
    }
    fn poll(&mut self, reading: Option<&mut HostReading>) -> Result<(), ErrorCode> {
        let Some(reading) = reading else {
            return Ok(());
        };
        let port = reading.port().clone();
        let route = Route {
            backend_revision: 1,
            settings_revision: 1,
        };
        if let Some(receipt) = self.progress.as_mut() {
            let disposition = reading.acknowledge_mark(&self.transaction, receipt)?;
            if disposition == CallbackDisposition::InvalidOrder {
                return Err(ErrorCode::Fault);
            }
            self.progress = None;
        }
        if let Some(receipt) = self.terminal.as_mut() {
            let tag = receipt.tag();
            let disposition = reading.acknowledge_terminal(&self.transaction, receipt)?;
            if disposition == CallbackDisposition::InvalidOrder {
                return Err(ErrorCode::Fault);
            }
            self.terminal = None;
            // This exact terminal-derived observation may be retried on
            // Busy independently of the already consumed native receipt.
            if disposition == CallbackDisposition::Current && !reading.retired() {
                self.completed = Some(tag);
            }
            return Ok(());
        }
        if let Some(tag) = self.completed {
            if !reading.retired() {
                let anchor = reading
                    .completed_window_anchor(&self.transaction, tag)?
                    .ok_or(ErrorCode::Fault)?;
                if anchor.key != self.binding.key() {
                    return Err(ErrorCode::Stale);
                }
            }
            self.completed = None;
            return Ok(());
        }
        if let Some(native) = self.native.as_mut() {
            if reading.retired() {
                self.manager.cancel_fenced_speech(&port, route, native)?;
                self.stopped.fetch_add(1, Ordering::Relaxed);
                let original = self.native.take().ok_or(ErrorCode::Fault)?;
                self.terminal = Some(original.release(NativeTerminal::Cancelled));
            } else {
                let mark = native
                    .logical_start_mark(native.tag().id())
                    .ok_or(ErrorCode::Fault)?;
                self.progress = Some(native.retain_progress(NativeProgress::Mark(mark))?);
                let original = self.native.take().ok_or(ErrorCode::Fault)?;
                self.terminal = Some(original.release(NativeTerminal::Completed));
            }
            return Ok(());
        }
        if reading.retired() {
            drop(self.prepared.take());
            reading.withdraw(&self.transaction, &mut self.directory);
            return Ok(());
        }
        if self.prepared.is_some() {
            return Ok(());
        }
        match reading.service(
            &self.transaction,
            &mut self.directory,
            &self.manager,
            route,
            512,
            None,
        )? {
            ReadingService::Queued(tag) => {
                let ready = port.take_dispatch()?.ok_or(ErrorCode::Fault)?;
                if ready.tag() != tag {
                    return Err(ErrorCode::Fault);
                }
                self.selected.fetch_add(1, Ordering::Relaxed);
                if self.prepared_only {
                    self.prepared = Some(ready);
                    return Ok(());
                }
                let mut native = port.begin_native_call(&ready)?;
                self.manager
                    .invoke_fenced_speech(&port, route, &mut native)?;
                let (_, observed_id) = self
                    .calls
                    .lock()
                    .map_err(|_| ErrorCode::Fault)?
                    .take()
                    .ok_or(ErrorCode::Fault)?;
                if observed_id != tag.id() {
                    return Err(ErrorCode::Fault);
                }
                let mut started = native.retain_progress(NativeProgress::Started)?;
                if started.acknowledge(&port)? != CallbackDisposition::Current {
                    return Err(ErrorCode::Fault);
                }
                self.invoked.fetch_add(1, Ordering::Relaxed);
                self.native = Some(native);
                Ok(())
            }
            ReadingService::WaitingForOutput(_)
            | ReadingService::CursorReady
            | ReadingService::End => Ok(()),
            _ => Err(ErrorCode::Unsupported),
        }
    }
}

mod plain;
