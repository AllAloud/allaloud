//! Isolated adapter acceptance with synthetic producer and actual W3
//! credits. This is new consumer/backpressure coverage, not another
//! native forward/refetch milestone or production authority.
use super::{begin, failure, fixture_context, NeverStartHook, NoUi};
use crate::bounded_document_consumer::{
    PublicationStep, Submission, WindowsBoundedDocumentConsumer,
};
use crate::retained_refetch::{AcquiredRefetch, RefetchStep};
use okur_core::semantic_contract::*;
use okur_core::{AomNode, Role, VirtualBuffer};
use okur_runtime::events::document_publication::*;
use okur_runtime::host::{Config, Exits, Platform};
use okur_runtime::{EventSink, EventSource, RuntimeError, SilentSynthesizers};
use std::{
    cell::Cell,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

struct Producer<'a> {
    sink: &'a EventSink,
    acknowledged: &'a Cell<usize>,
    drained: &'a Cell<bool>,
    drop_charge: &'a Cell<Option<usize>>,
    floor: usize,
}

impl NativeTraversalCommit for Producer<'_> {
    fn commit_accepted(&mut self, _: &DocumentPageHeader) -> Result<(), DocumentAdmissionError> {
        if !self
            .sink
            .document_cache_usage()
            .is_some_and(|(bytes, _)| bytes >= self.floor)
        {
            return Err(DocumentAdmissionError::InvalidChunk);
        }
        self.acknowledged.set(self.acknowledged.get() + 1);
        Ok(())
    }
}

impl Drop for Producer<'_> {
    fn drop(&mut self) {
        let actual = self.sink.document_cache_usage().map(|(bytes, _)| bytes);
        assert!(
            actual.is_some_and(|bytes| bytes >= self.floor),
            "owner dropped with cache {actual:?} below original persistent floor {}",
            self.floor
        );
        if let Some(expected) = self.drop_charge.get() {
            assert_eq!(
                actual,
                Some(expected),
                "traversal credit was released before native Drop"
            );
        }
        self.drained.set(true);
    }
}

fn page(
    consumer: &mut WindowsBoundedDocumentConsumer<'_, Producer<'_>>,
    credit: DocumentCredit,
    key: DocumentTransferKey,
    first: bool,
) -> Result<DocumentPageHeader, String> {
    let request = credit.request();
    let root = key.root.object;
    let token = root.token.checked_next().ok_or("fixture token")?;
    let token = if first {
        token
    } else {
        token.checked_next().ok_or("fixture token")?
    };
    let object = ObjectRef { token, ..root };
    let header = DocumentPageHeader {
        key,
        sequence: request.sequence,
        requested: request.continuation,
        next: first.then_some(DocumentContinuation {
            key,
            id: ContinuationId::FIRST,
            native_range: None,
        }),
    };
    let source: &[u8] = if first { b"FixtureAlpha" } else { b"Beta" };
    let mut acquired = credit.allocate_bytes(source.len()).map_err(failure)?;
    {
        let (credit, destination) = acquired.native_destination().map_err(failure)?;
        let _ = consumer.native_mut(credit).map_err(failure)?;
        destination.copy_from_slice(source);
    }
    acquired.set_reply_len(source.len()).map_err(failure)?;
    let mut page = acquired.allocate_records(7).map_err(failure)?;
    page.reserve_aom_headers(if first { 2 } else { 1 })
        .map_err(failure)?;
    let absent = DocumentFieldPresence::Absent;
    let present = DocumentFieldPresence::Present;
    if first {
        page.push(DocumentPageRecord::Enter(DocumentNodeEnter {
            position: DocumentNodePosition {
                object: root,
                parent: None,
                ordinal: 0,
            },
            occurrence: 0,
            parent_occurrence: None,
            known_children: Some(2),
            fields: DocumentFieldDeclarations {
                name: present,
                text: absent,
                value: absent,
            },
        }))
        .map_err(failure)?;
        page.push_aom_header(DocumentAomHeader {
            occurrence: 0,
            object: root,
            node: AomNode::new(0, Role::Document),
        })
        .map_err(failure)?;
        page.push(DocumentPageRecord::Fragment {
            object: root,
            occurrence: 0,
            field: DocumentTextField::Name,
            utf8_start: 0,
            coordinate: FragmentCoordinate::Numeric {
                unit: OffsetUnit::Utf16,
                start: 0,
                end: 7,
            },
            page_start: 0,
            page_end: 7,
            last: true,
            native_continuity_attested: false,
        })
        .map_err(failure)?;
    }
    let occurrence = if first { 1 } else { 2 };
    page.push(DocumentPageRecord::Enter(DocumentNodeEnter {
        position: DocumentNodePosition {
            object,
            parent: Some(root),
            ordinal: occurrence - 1,
        },
        occurrence,
        parent_occurrence: Some(0),
        known_children: Some(0),
        fields: DocumentFieldDeclarations {
            name: absent,
            text: present,
            value: absent,
        },
    }))
    .map_err(failure)?;
    page.push_aom_header(DocumentAomHeader {
        occurrence,
        object,
        node: AomNode::new(
            usize::try_from(occurrence).map_err(failure)?,
            Role::Paragraph,
        ),
    })
    .map_err(failure)?;
    let (start, units) = if first { (7usize, 5u64) } else { (0, 4) };
    page.push(DocumentPageRecord::Fragment {
        object,
        occurrence,
        field: DocumentTextField::Text,
        utf8_start: 0,
        coordinate: FragmentCoordinate::Numeric {
            unit: OffsetUnit::Utf16,
            start: 0,
            end: units,
        },
        page_start: start,
        page_end: source.len(),
        last: true,
        native_continuity_attested: false,
    })
    .map_err(failure)?;
    page.push(DocumentPageRecord::Leave { object, occurrence })
        .map_err(failure)?;
    if !first {
        page.push(DocumentPageRecord::Leave {
            object: root,
            occurrence: 0,
        })
        .map_err(failure)?;
    }
    if !matches!(consumer.submit(header, page), Submission::Queued) {
        return Err("original fixture page not queued".into());
    }
    Ok(header)
}

fn run_steps(
    consumer: &mut WindowsBoundedDocumentConsumer<'_, Producer<'_>>,
) -> Result<PublicationStep, String> {
    for _ in 0..16 {
        match consumer.step().map_err(failure)? {
            PublicationStep::Progress => {}
            outcome => return Ok(outcome),
        }
    }
    Err("bounded consumer did not reach a handoff state".into())
}

#[derive(Clone, Copy)]
enum BusyRetirement {
    None,
    HandoffReplacement,
    HandoffNativeRetirement,
    HandoffAbandon,
    HandoffRecovery,
    Shared,
    Native,
}

fn exercise(sink: &EventSink, retirement: BusyRetirement) -> Result<(), String> {
    let (context, key) = fixture_context();
    let generation = sink.publish_live_contexts(0, &[context]).map_err(failure)?;
    sink.register_live_source(generation, key.source)
        .map_err(failure)?;
    let epoch = sink.document_epoch().current();
    let cache = || {
        sink.document_cache_usage()
            .map(|x| x.0)
            .ok_or("missing cache accounting")
    };
    let ingress = || {
        sink.ingress_bytes()
            .map(|x| x.0)
            .ok_or("missing ingress accounting")
    };
    let baseline = cache()?;
    let baseline_ingress = ingress()?;
    let lifetime = crate::native_context::NativeObservationLifetime::new(
        Arc::new(AtomicBool::new(false)),
        sink.clone(),
    );
    assert!(lifetime.mark_ready());
    // Synthetic test registration receipt, not production authority.
    // Obtain the original ticket before any provider acquisition.
    let original = lifetime.ticket().map_err(failure)?;
    let mut transaction = begin(sink, generation, epoch, key)?;
    let cancellation = transaction.cancellation();
    let mut coverage = transaction.reserve_coverage_storage(16).map_err(failure)?;
    let mut directory = transaction.reserve_directory(1).map_err(failure)?;
    let assembly = directory
        .reserve_closed_assembly(&transaction)
        .map_err(failure)?;
    let permit = transaction
        .reserve_native_traversal(DocumentTraversalAllowance::new(4096, 16).map_err(failure)?)
        .map_err(failure)?;
    let floor = cache()?;
    let allowance = DocumentPageAllowance::new(3, 32 * 1024).map_err(failure)?;
    let first = transaction
        .reserve_page_with_scratch(allowance, 16 * 1024)
        .map_err(failure)?;
    let acknowledged = Cell::new(0);
    let drained = Cell::new(false);
    let drop_charge = Cell::new(None);
    let owner = permit
        .bind(&first, |_| {
            Ok(Producer {
                sink,
                acknowledged: &acknowledged,
                drained: &drained,
                drop_charge: &drop_charge,
                floor,
            })
        })
        .map_err(failure)?;
    let linked = coverage.start_linked(&mut transaction).map_err(failure)?;
    let mut consumer =
        WindowsBoundedDocumentConsumer::new(linked, original, owner, directory, assembly);
    page(&mut consumer, first, key, true)?;
    assert_eq!(
        consumer.reserve_next(allowance, 16 * 1024).err(),
        Some(DocumentAdmissionError::WouldBlock)
    );
    assert_eq!(run_steps(&mut consumer)?, PublicationStep::NeedPage);
    assert_eq!(acknowledged.get(), 1);
    let first_pin = {
        let (transaction, directory) = consumer.directory_mut().map_err(failure)?;
        match directory.lookup(transaction, 0).map_err(failure)? {
            DocumentWindowLookup::Resident(pin) => pin,
            _ => return Err("first window absent".into()),
        }
    };
    assert!(first_pin.buffer().text.contains("Alpha"));
    let second = consumer
        .reserve_next(allowance, 16 * 1024)
        .map_err(failure)?;
    let final_header = page(&mut consumer, second, key, false)?;
    // The single-entry directory is full. W3 retains the original prepared
    // block and page. No additional provider query or duplicate ack.
    assert_eq!(run_steps(&mut consumer)?, PublicationStep::Busy);
    assert_eq!(acknowledged.get(), 2);
    assert_eq!(
        consumer.reserve_next(allowance, 16 * 1024).err(),
        Some(DocumentAdmissionError::WouldBlock)
    );
    let held = cache()?;
    assert_eq!(consumer.step().map_err(failure)?, PublicationStep::Busy);
    assert_eq!(cache()?, held);
    if matches!(retirement, BusyRetirement::Shared | BusyRetirement::Native) {
        // Retire the original shared transfer OR the original native
        // receipt independently while installation is blocked.
        match retirement {
            BusyRetirement::Shared => assert!(cancellation.cancel()),
            BusyRetirement::Native => {
                lifetime.transition();
                // A fresh native receipt would succeed, but this consumer
                // must not replace its original ticket or current page.
                assert!(lifetime.ticket().is_ok());
                assert!(!drained.get());
            }
            _ => return Err("unexpected busy retirement case".into()),
        }
        assert_eq!(consumer.step().err(), Some(DocumentAdmissionError::Stale));
        assert!(drained.get());
        assert_eq!(acknowledged.get(), 2);
        assert_eq!(
            consumer.reserve_next(allowance, 16 * 1024).err(),
            Some(DocumentAdmissionError::Stale)
        );
        assert_eq!(
            consumer.directory_mut().err(),
            Some(DocumentAdmissionError::Stale)
        );
        assert_eq!(
            consumer.take_installation().err(),
            Some(DocumentAdmissionError::Stale)
        );
        drop(consumer);
        assert_eq!(transaction.terminal(), Some(DocumentTerminal::Cancelled));
        drop((coverage, transaction, cancellation));
        // The external resident pin retains its own shared lease after
        // provider cancellation and directory teardown.
        assert!(cache()? > baseline);
        drop(first_pin);
        assert_eq!(cache()?, baseline);
        assert_eq!(ingress()?, baseline_ingress);
        sink.invalidate_live(okur_runtime::events::LiveInvalidation::DocumentRetired);
        assert!(sink.is_closed());
        return Ok(());
    }
    drop(cancellation);
    {
        let (_, directory) = consumer.directory_mut().map_err(failure)?;
        let range = first_pin.range();
        let retired = directory.evict(range).ok_or("first eviction absent")?;
        drop(retired);
        assert_eq!(cache()?, held);
        assert!(directory.forget(range));
    }
    drop(first_pin);
    assert!(cache()? < held);
    assert_eq!(run_steps(&mut consumer)?, PublicationStep::ForwardEnd);
    assert_eq!(acknowledged.get(), 2);
    assert!(!drained.get());
    assert_eq!(
        consumer.take_installation().err(),
        Some(DocumentAdmissionError::Stale)
    );
    drop_charge.set(Some(cache()?));
    consumer
        .drain_at_end(ClosedProviderEndObservation {
            source: key.source,
            before: context.resolved,
            after: context.resolved,
            permission: context.permission,
            sensitivity: context.sensitivity,
            final_sequence: final_header.sequence,
            observed_nodes: 3,
            observed_utf8_bytes: 16,
            root_exhausted: true,
        })
        .map_err(failure)?;
    assert!(drained.get());
    if matches!(
        retirement,
        BusyRetirement::HandoffReplacement
            | BusyRetirement::HandoffNativeRetirement
            | BusyRetirement::HandoffAbandon
            | BusyRetirement::HandoffRecovery
    ) {
        let mut handoff = consumer.take_host_installation().map_err(failure)?;
        assert_eq!(consumer.step().err(), Some(DocumentAdmissionError::Stale));
        drop(consumer);
        let charge = cache()?;
        transaction
            .qualify_refetch_writer(|| {
                assert_eq!(
                    handoff.host_parts(&transaction).err(),
                    Some(DocumentAdmissionError::WouldBlock)
                );
            })
            .map_err(failure)?;
        assert_eq!(cache()?, charge);
        assert!(transaction.terminal().is_none());
        let original_demand = {
            let parts = handoff.host_parts(&transaction).map_err(failure)?;
            parts.check_original().map_err(failure)?;
            assert!(std::ptr::eq(parts.transaction, &transaction));
            assert_eq!(parts.end.coverage().nodes(), 3);
            assert!(matches!(
                parts.coverage,
                ClosedCoverageStatus::Unknown { occurrence: 0 }
            ));
            let second = match parts.directory.lookup(&transaction, 2).map_err(failure)? {
                DocumentWindowLookup::Resident(pin) => pin,
                _ => return Err("original host window absent".into()),
            };
            assert!(second.buffer().text.contains("Beta"));
            let range = second.range();
            drop(second);
            drop(parts.directory.evict(range).ok_or("host window eviction")?);
            let descriptor = parts
                .directory
                .closed_descriptor(parts.transaction, 2)
                .map_err(failure)?
                .ok_or("host demand descriptor")?;
            let request = parts
                .directory
                .request_closed_refetch(parts.transaction, descriptor)
                .map_err(failure)?;
            parts.check_original().map_err(failure)?;
            request
        };
        // Exclusive borrow hands the exact request to the existing
        // adapter. A normal withdrawal preserves the original transfer.
        if matches!(retirement, BusyRetirement::HandoffRecovery) {
            handoff
                .start_refetch(&transaction, original_demand)
                .map_err(failure)?;
            assert_eq!(
                handoff.host_parts(&transaction).err(),
                Some(DocumentAdmissionError::WouldBlock)
            );
            assert_eq!(
                handoff.start_refetch(&transaction, original_demand),
                Err(DocumentAdmissionError::WouldBlock)
            );
            let acquisitions = Cell::new(0);
            let blocked = Cell::new(false);
            let verify = |request| {
                assert_eq!(request, original_demand);
                if blocked.get() {
                    Err(DocumentAdmissionError::WouldBlock)
                } else {
                    Ok(())
                }
            };
            let acquire = |credit: &mut ClosedRefetchCredit| {
                assert_eq!(credit.request(), original_demand);
                assert_eq!(acquisitions.get(), 0);
                credit.validate()?;
                acquisitions.set(1);
                Ok(AcquiredRefetch {
                    observation: ClosedRefetchObservation {
                        source: key.source,
                        before: context.resolved,
                        after: context.resolved,
                        range: original_demand.descriptor().anchor.range,
                        sensitivity: context.sensitivity,
                    },
                    permission: context.permission,
                    root: AomNode::new(0, Role::Document)
                        .with_name("Fixture")
                        .with_children(vec![AomNode::new(2, Role::Paragraph).with_text("Beta")]),
                    table: None,
                })
            };
            let step = |handoff: &mut crate::bounded_document_consumer::WindowsDocumentHandoff| {
                handoff.step_refetch(&transaction, allowance, 16 * 1024, verify, acquire)
            };
            let before = cache()?;
            transaction
                .qualify_refetch_writer(|| {
                    assert_eq!(step(&mut handoff), Ok(RefetchStep::Busy));
                })
                .map_err(failure)?;
            assert_eq!(cache()?, before);
            assert_eq!(acquisitions.get(), 0);
            // Busy after successful reservation used to drop the credit
            // while leaving the directory demand claimed indefinitely.
            let reservation_checks = Cell::new(0);
            let after_reservation = |observed| {
                assert_eq!(observed, original_demand);
                reservation_checks.set(reservation_checks.get() + 1);
                if reservation_checks.get() == 2 {
                    Err(DocumentAdmissionError::WouldBlock)
                } else {
                    Ok(())
                }
            };
            assert_eq!(
                handoff.step_refetch(
                    &transaction,
                    allowance,
                    16 * 1024,
                    after_reservation,
                    acquire
                ),
                Ok(RefetchStep::Busy)
            );
            assert_eq!(reservation_checks.get(), 2);
            assert_eq!(acquisitions.get(), 0);
            let reserved = cache()?;
            assert!(reserved > before);
            blocked.set(true);
            assert_eq!(step(&mut handoff), Ok(RefetchStep::Busy));
            assert_eq!(cache()?, reserved);
            assert_eq!(acquisitions.get(), 0);
            blocked.set(false);
            assert_eq!(step(&mut handoff), Ok(RefetchStep::Progress));
            assert_eq!(acquisitions.get(), 1);
            for _ in 0..2 {
                let charged = cache()?;
                transaction
                    .qualify_refetch_writer(|| {
                        assert_eq!(step(&mut handoff), Ok(RefetchStep::Busy));
                    })
                    .map_err(failure)?;
                assert_eq!(cache()?, charged);
                blocked.set(true);
                assert_eq!(step(&mut handoff), Ok(RefetchStep::Busy));
                assert_eq!(cache()?, charged);
                assert_eq!(
                    handoff.host_parts(&transaction).err(),
                    Some(DocumentAdmissionError::WouldBlock)
                );
                blocked.set(false);
                assert_eq!(step(&mut handoff), Ok(RefetchStep::Progress));
            }
            let charged = cache()?;
            transaction
                .qualify_refetch_writer(|| {
                    assert_eq!(step(&mut handoff), Ok(RefetchStep::Busy));
                })
                .map_err(failure)?;
            assert_eq!(cache()?, charged);
            let checks = Cell::new(0);
            let late = |observed| {
                assert_eq!(observed, original_demand);
                checks.set(checks.get() + 1);
                if checks.get() == 2 {
                    Err(DocumentAdmissionError::WouldBlock)
                } else {
                    Ok(())
                }
            };
            assert_eq!(
                handoff.step_refetch(&transaction, allowance, 16 * 1024, late, acquire),
                Ok(RefetchStep::Busy)
            );
            assert_eq!(checks.get(), 2);
            assert_eq!(
                handoff.host_parts(&transaction).err(),
                Some(DocumentAdmissionError::WouldBlock)
            );
            let charged = cache()?;
            transaction
                .qualify_refetch_writer(|| {
                    assert_eq!(step(&mut handoff), Ok(RefetchStep::Busy));
                })
                .map_err(failure)?;
            assert_eq!(cache()?, charged);
            assert_eq!(step(&mut handoff), Ok(RefetchStep::Installed));
            assert_eq!(acquisitions.get(), 1);
            assert_eq!(step(&mut handoff), Err(DocumentAdmissionError::Stale));
            let parts = handoff.host_parts(&transaction).map_err(failure)?;
            let pin = match parts
                .directory
                .lookup(parts.transaction, 2)
                .map_err(failure)?
            {
                DocumentWindowLookup::Resident(pin) => pin,
                _ => return Err("resumed original window missing".into()),
            };
            assert!(pin.buffer().text.contains("Beta"));
            assert_eq!(pin.range(), original_demand.descriptor().anchor.range);
            assert!(matches!(
                parts.coverage,
                ClosedCoverageStatus::Unknown { occurrence: 0 }
            ));
        } else {
            handoff
                .start_refetch(&transaction, original_demand)
                .map_err(failure)?;
            assert_eq!(
                handoff.host_parts(&transaction).err(),
                Some(DocumentAdmissionError::WouldBlock)
            );
            transaction
                .qualify_refetch_writer(|| {
                    assert_eq!(
                        handoff.withdraw_pending_refetch(&transaction),
                        Err(DocumentAdmissionError::WouldBlock)
                    );
                })
                .map_err(failure)?;
            handoff
                .withdraw_pending_refetch(&transaction)
                .map_err(failure)?;
        }
        assert!(transaction.terminal().is_none());
        // Independent replacement on the same sink, distinct transfer
        // and producer sequence. Original retirement cannot cancel it.
        let replacement_key = DocumentTransferKey {
            transfer: key.transfer.checked_next().ok_or("replacement transfer")?,
            source_sequence: key
                .source_sequence
                .checked_next()
                .ok_or("replacement sequence")?,
            ..key
        };
        let replacement = begin(sink, generation, epoch, replacement_key)?;
        assert!(replacement.terminal().is_none());
        match retirement {
            BusyRetirement::HandoffReplacement => {
                assert_eq!(
                    handoff.host_parts(&replacement).err(),
                    Some(DocumentAdmissionError::Stale)
                );
            }
            BusyRetirement::HandoffNativeRetirement => {
                // Native retirement while the host still holds its
                // original parts: even without a new host borrow it must
                // reject this receipt, not refresh it to the replacement.
                let parts = handoff.host_parts(&transaction).map_err(failure)?;
                lifetime.transition();
                assert!(lifetime.ticket().is_ok());
                assert_eq!(parts.check_original(), Err(DocumentAdmissionError::Stale));
                assert_eq!(
                    handoff.host_parts(&transaction).err(),
                    Some(DocumentAdmissionError::Stale)
                );
            }
            BusyRetirement::HandoffAbandon | BusyRetirement::HandoffRecovery => {}
            _ => return Err("unexpected host handoff case".into()),
        }
        drop(handoff);
        assert_eq!(transaction.terminal(), Some(DocumentTerminal::Cancelled));
        assert!(replacement.terminal().is_none());
        drop((replacement, transaction, coverage));
        assert_eq!(cache()?, baseline);
        assert_eq!(ingress()?, baseline_ingress);
        sink.invalidate_live(okur_runtime::events::LiveInvalidation::DocumentRetired);
        assert!(sink.is_closed());
        return Ok(());
    }
    let (directory, end, original) = consumer.take_installation().map_err(failure)?;
    original.validate().map_err(failure)?;
    assert_eq!(consumer.step().err(), Some(DocumentAdmissionError::Stale));
    drop(consumer);
    assert!(transaction.terminal().is_none());
    assert_eq!(end.coverage().nodes(), 3);
    assert!(matches!(
        directory.closed_coverage_status(&transaction, &end),
        Ok(ClosedCoverageStatus::Unknown { occurrence: 0 })
    ));
    let second = match directory.lookup(&transaction, 2).map_err(failure)? {
        DocumentWindowLookup::Resident(pin) => pin,
        _ => return Err("original second semantic window absent".into()),
    };
    assert!(second.buffer().text.contains("Beta"));
    drop(second);
    // The handoff still holds the actual original receipt. Retirement
    // cannot be hidden by replacing it with a new successful ticket.
    lifetime.transition();
    assert!(original.validate().is_err());
    assert!(lifetime.ticket().is_ok());
    assert!(transaction.cancellation().cancel());
    assert_eq!(
        directory.lookup(&transaction, 2).err(),
        Some(DocumentAdmissionError::Stale)
    );
    drop((end, directory, coverage, transaction, original));
    assert_eq!(cache()?, baseline);
    assert_eq!(ingress()?, baseline_ingress);
    sink.invalidate_live(okur_runtime::events::LiveInvalidation::DocumentRetired);
    assert!(sink.is_closed());
    Ok(())
}

struct Source(Arc<AtomicBool>, BusyRetirement);
impl EventSource for Source {
    fn start(&mut self, sink: EventSink) -> Result<(), RuntimeError> {
        exercise(&sink, self.1).map_err(RuntimeError::EventSource)?;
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
async fn bounded_consumer_retains_original_page_and_installation_under_pressure(
) -> Result<(), String> {
    run_consumer(BusyRetirement::None).await
}

#[tokio::test(flavor = "current_thread")]
async fn bounded_consumer_host_handoff_resumes_exact_refetch_across_turns() -> Result<(), String> {
    run_consumer(BusyRetirement::HandoffRecovery).await
}

#[tokio::test(flavor = "current_thread")]
async fn bounded_consumer_host_handoff_rejects_replacement() -> Result<(), String> {
    run_consumer(BusyRetirement::HandoffReplacement).await
}

#[tokio::test(flavor = "current_thread")]
async fn bounded_consumer_host_handoff_rejects_native_retirement() -> Result<(), String> {
    run_consumer(BusyRetirement::HandoffNativeRetirement).await
}

#[tokio::test(flavor = "current_thread")]
async fn bounded_consumer_host_handoff_abandonment_retires_only_original() -> Result<(), String> {
    run_consumer(BusyRetirement::HandoffAbandon).await
}

#[tokio::test(flavor = "current_thread")]
async fn bounded_consumer_cancellation_retires_busy_install_without_reacquisition(
) -> Result<(), String> {
    run_consumer(BusyRetirement::Shared).await
}

#[tokio::test(flavor = "current_thread")]
async fn bounded_consumer_native_receipt_retirement_rejects_busy_install() -> Result<(), String> {
    run_consumer(BusyRetirement::Native).await
}

async fn run_consumer(retirement: BusyRetirement) -> Result<(), String> {
    use okur_core::settings::{Settings, Synthesizer};
    use okur_core::settings_layers::SettingsLayers;
    let mut settings = Settings::default();
    settings.voice.synthesizer = Synthesizer::NoSpeech;
    let done = Arc::new(AtomicBool::new(false));
    let started = Arc::new(AtomicBool::new(false));
    let platform = Platform {
        keyboard_hook: Box::new(NeverStartHook(started.clone())),
        event_source: Box::new(Source(done.clone(), retirement)),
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
        done.load(Ordering::Acquire),
        "consumer qualification incomplete: {result:?}"
    );
    assert!(!started.load(Ordering::Acquire));
    match result {
        Err(RuntimeError::EventSource(message))
            if message == "Accessibility ingress faulted during startup" =>
        {
            Ok(())
        }
        other => Err(format!("expected exact isolated retirement: {other:?}")),
    }
}

mod retained_refetch_tests;
