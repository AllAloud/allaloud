//! Synthetic adapter qualification only. The actual W3 forward directory,
//! original demand, acquisition/build reservations and semantic seal are used.
//! Verifier contention is injected; no general native authority is inferred.
use super::*;
use crate::retained_refetch::{AcquiredRefetch, RefetchStep, WindowsRetainedRefetch};

#[derive(Clone, Copy)]
enum Case {
    Recover,
    SharedRetirementAfterInstall,
    NativeRetirementAfterInstall,
    WithdrawAfterInstall,
    Withdraw,
    Retire,
    Deny,
    Abandon,
}

fn exercise_refetch(sink: &EventSink, case: Case) -> Result<(), String> {
    let (context, key) = fixture_context();
    let generation = sink.publish_live_contexts(0, &[context]).map_err(failure)?;
    sink.register_live_source(generation, key.source)
        .map_err(failure)?;
    let cache = || sink.document_cache_usage().map(|x| x.0).ok_or("cache");
    let ingress = || sink.ingress_bytes().map(|x| x.0).ok_or("ingress");
    let baseline = cache()?;
    let baseline_ingress = ingress()?;
    let lifetime = crate::native_context::NativeObservationLifetime::new(
        Arc::new(AtomicBool::new(false)),
        sink.clone(),
    );
    assert!(lifetime.mark_ready());
    let original = lifetime.ticket().map_err(failure)?;
    let mut transaction = begin(sink, generation, sink.document_epoch().current(), key)?;
    let mut coverage = transaction.reserve_coverage_storage(16).map_err(failure)?;
    let mut directory = transaction.reserve_directory(2).map_err(failure)?;
    let assembly = directory
        .reserve_closed_assembly(&transaction)
        .map_err(failure)?;
    // Measure the persistent owner reservation independently of any page.
    // The earlier fixture accidentally included first-page scratch and
    // worker credit in its lifetime floor. Those must drain between pages.
    let before_owner = cache()?;
    let permit = transaction
        .reserve_native_traversal(DocumentTraversalAllowance::new(4096, 16).map_err(failure)?)
        .map_err(failure)?;
    let floor = cache()?;
    let owner_charge = floor.checked_sub(before_owner).ok_or("owner charge")?;
    assert!(owner_charge >= permit.allowance().bytes());
    let allowance = DocumentPageAllowance::new(3, 32 * 1024).map_err(failure)?;
    let first = transaction
        .reserve_page_with_scratch(allowance, 16 * 1024)
        .map_err(failure)?;
    let acknowledged = Cell::new(0);
    let drained = Cell::new(false);
    let drop_charge = Cell::new(None);
    assert!(cache()? > floor, "the first page has its own reservation");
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
    assert_eq!(run_steps(&mut consumer)?, PublicationStep::NeedPage);
    let credit = consumer
        .reserve_next(allowance, 16 * 1024)
        .map_err(failure)?;
    let final_header = page(&mut consumer, credit, key, false)?;
    assert_eq!(run_steps(&mut consumer)?, PublicationStep::ForwardEnd);
    // Keep the original Producer::drop floor assertion, and independently
    // observe exact release of the traversal permit after final ack.
    // The two resident semantic windows and coverage remain charged.
    let before_drain = cache()?;
    drop_charge.set(Some(before_drain));
    assert!(!drained.get());
    assert_eq!(acknowledged.get(), 2);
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
    assert_eq!(
        cache()?,
        before_drain
            .checked_sub(owner_charge)
            .ok_or("owner drain")?
    );
    assert_eq!(acknowledged.get(), 2);
    let (mut directory, end, original) = consumer.take_installation().map_err(failure)?;
    drop(consumer);
    let descriptor = directory
        .closed_descriptor(&transaction, 0)
        .map_err(failure)?
        .ok_or("original descriptor")?;
    let first_pin = match directory.lookup(&transaction, 0).map_err(failure)? {
        DocumentWindowLookup::Resident(pin) => pin,
        _ => return Err("original first window missing".into()),
    };
    let expected = first_pin.buffer().text.clone(); // fixture oracle only
    drop(first_pin);
    drop(directory.evict(descriptor.anchor.range).ok_or("eviction")?);
    assert!(
        matches!(directory.closed_coverage_status(&transaction, &end),
        Ok(ClosedCoverageStatus::Demand(d)) if d == descriptor)
    );
    let request = directory
        .request_closed_refetch(&transaction, descriptor)
        .map_err(failure)?;
    let mut adapter = WindowsRetainedRefetch::new(&transaction, &mut directory, &original, request)
        .map_err(failure)?;
    let acquired = Cell::new(0usize);
    let checks = Cell::new(0usize);
    let blocked = Cell::new(true);
    let permission = Cell::new(Permission::Granted);
    let verify = |observed: ClosedRefetchRequest| {
        assert_eq!(observed, request);
        checks.set(checks.get() + 1);
        if permission.get() != Permission::Granted {
            return Err(DocumentAdmissionError::Protected);
        }
        if blocked.get() {
            Err(DocumentAdmissionError::WouldBlock)
        } else {
            Ok(())
        }
    };
    let acquire = |credit: &mut ClosedRefetchCredit| {
        assert_eq!(credit.request(), request);
        credit.validate()?;
        assert_eq!(acquired.get(), 0, "never acquire a second time");
        acquired.set(1);
        Ok(AcquiredRefetch {
            observation: ClosedRefetchObservation {
                source: key.source,
                before: context.resolved,
                after: context.resolved,
                range: descriptor.anchor.range,
                sensitivity: Sensitivity::Ordinary,
            },
            permission: Permission::Granted,
            root: AomNode::new(0, Role::Document)
                .with_name("Fixture")
                .with_children(vec![AomNode::new(1, Role::Paragraph).with_text("Alpha")]),
            table: None,
        })
    };
    let step = |adapter: &mut WindowsRetainedRefetch<'_>| {
        adapter.step(allowance, 16 * 1024, verify, acquire)
    };
    let before_acquisition = cache()?;
    assert_eq!(step(&mut adapter).map_err(failure)?, RefetchStep::Busy);
    assert_eq!(acquired.get(), 0);
    assert_eq!(cache()?, before_acquisition);
    blocked.set(false);
    assert_eq!(step(&mut adapter).map_err(failure)?, RefetchStep::Progress);
    assert_eq!(acquired.get(), 1);
    let retained = cache()?;
    assert!(retained > before_acquisition);
    blocked.set(true);
    assert_eq!(step(&mut adapter).map_err(failure)?, RefetchStep::Busy);
    assert_eq!(cache()?, retained);
    let terminal = match case {
        Case::Withdraw => {
            adapter.withdraw().map_err(failure)?;
            false
        }
        Case::Retire => {
            lifetime.transition();
            assert!(lifetime.ticket().is_ok());
            assert_eq!(
                step(&mut adapter).err(),
                Some(DocumentAdmissionError::Stale)
            );
            drop(adapter);
            true
        }
        Case::Deny => {
            permission.set(Permission::Denied);
            assert_eq!(
                step(&mut adapter).err(),
                Some(DocumentAdmissionError::Protected)
            );
            drop(adapter);
            true
        }
        Case::Abandon => {
            drop(adapter);
            true
        }
        Case::Recover
        | Case::SharedRetirementAfterInstall
        | Case::NativeRetirementAfterInstall
        | Case::WithdrawAfterInstall => {
            blocked.set(false);
            assert_eq!(step(&mut adapter).map_err(failure)?, RefetchStep::Progress);
            blocked.set(true);
            let rendered = cache()?;
            assert_eq!(step(&mut adapter).map_err(failure)?, RefetchStep::Busy);
            assert_eq!(cache()?, rendered);
            blocked.set(false);
            assert_eq!(step(&mut adapter).map_err(failure)?, RefetchStep::Progress);
            // Model a Busy independent verification immediately AFTER the
            // actual shared installation. Keep the directory borrowed.
            let counter = Cell::new(0);
            let late = |observed: ClosedRefetchRequest| {
                assert_eq!(observed, request);
                counter.set(counter.get() + 1);
                if counter.get() > 1 {
                    Err(DocumentAdmissionError::WouldBlock)
                } else {
                    Ok(())
                }
            };
            assert_eq!(
                adapter
                    .step(allowance, 16 * 1024, late, acquire)
                    .map_err(failure)?,
                RefetchStep::Busy
            );
            assert_eq!(counter.get(), 2);
            match case {
                Case::SharedRetirementAfterInstall => {
                    // Independent W3 epoch change without an injected
                    // verifier failure or a native receipt transition.
                    sink.document_epoch().advance();
                    assert!(original.validate().is_ok());
                    assert_eq!(
                        step(&mut adapter).err(),
                        Some(DocumentAdmissionError::Stale)
                    );
                    drop(adapter);
                    true
                }
                Case::NativeRetirementAfterInstall => {
                    lifetime.transition();
                    assert_eq!(
                        step(&mut adapter).err(),
                        Some(DocumentAdmissionError::Stale)
                    );
                    drop(adapter);
                    true
                }
                Case::WithdrawAfterInstall => {
                    // The demand has been consumed but the result was
                    // never validated for the caller. Do not expose it.
                    assert_eq!(adapter.withdraw(), Err(DocumentAdmissionError::Stale));
                    true
                }
                _ => {
                    let charged = cache()?;
                    transaction
                        .qualify_refetch_writer(|| {
                            assert_eq!(step(&mut adapter), Ok(RefetchStep::Busy));
                        })
                        .map_err(failure)?;
                    assert_eq!(cache()?, charged);
                    assert_eq!(acquired.get(), 1);
                    assert_eq!(step(&mut adapter).map_err(failure)?, RefetchStep::Installed);
                    assert_eq!(
                        step(&mut adapter).err(),
                        Some(DocumentAdmissionError::Stale)
                    );
                    drop(adapter);
                    let recovered = match directory.lookup(&transaction, 0).map_err(failure)? {
                        DocumentWindowLookup::Resident(pin) => pin,
                        _ => return Err("retained recovery absent".into()),
                    };
                    assert_eq!(recovered.buffer().text, expected);
                    drop(recovered);
                    assert!(matches!(
                        directory.closed_coverage_status(&transaction, &end),
                        Ok(ClosedCoverageStatus::AllResident)
                    ));
                    false
                }
            }
        }
    };
    assert_eq!(acquired.get(), 1);
    assert!(checks.get() > 1);
    assert_eq!(transaction.terminal().is_some(), terminal);
    if terminal {
        assert_eq!(
            directory.lookup(&transaction, 0).err(),
            Some(DocumentAdmissionError::Stale)
        );
    } else if matches!(case, Case::Withdraw) {
        assert!(
            matches!(directory.closed_coverage_status(&transaction, &end),
            Ok(ClosedCoverageStatus::Demand(d)) if d == descriptor)
        );
        let next = directory
            .request_closed_refetch(&transaction, descriptor)
            .map_err(failure)?;
        assert_ne!(next, request);
        assert!(directory.abandon_closed_refetch(next));
    }
    drop((directory, end, coverage, transaction, original));
    assert_eq!(cache()?, baseline);
    assert_eq!(ingress()?, baseline_ingress);
    sink.invalidate_live(okur_runtime::events::LiveInvalidation::DocumentRetired);
    assert!(sink.is_closed());
    Ok(())
}

struct RefetchSource(Arc<AtomicBool>, Case);
impl EventSource for RefetchSource {
    fn start(&mut self, sink: EventSink) -> Result<(), RuntimeError> {
        exercise_refetch(&sink, self.1).map_err(RuntimeError::EventSource)?;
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

async fn run_refetch(case: Case) -> Result<(), String> {
    use okur_core::settings::{Settings, Synthesizer};
    use okur_core::settings_layers::SettingsLayers;
    let mut settings = Settings::default();
    settings.voice.synthesizer = Synthesizer::NoSpeech;
    let done = Arc::new(AtomicBool::new(false));
    let started = Arc::new(AtomicBool::new(false));
    let platform = Platform {
        keyboard_hook: Box::new(NeverStartHook(started.clone())),
        event_source: Box::new(RefetchSource(done.clone(), case)),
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
        "retained refetch incomplete: {result:?}"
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

#[tokio::test(flavor = "current_thread")]
async fn retained_refetch_preserves_original_work_across_verifier_contention() -> Result<(), String>
{
    run_refetch(Case::Recover).await
}
#[tokio::test(flavor = "current_thread")]
async fn retained_refetch_shared_retirement_after_install() -> Result<(), String> {
    run_refetch(Case::SharedRetirementAfterInstall).await
}
#[tokio::test(flavor = "current_thread")]
async fn retained_refetch_native_retirement_after_install() -> Result<(), String> {
    run_refetch(Case::NativeRetirementAfterInstall).await
}
#[tokio::test(flavor = "current_thread")]
async fn retained_refetch_withdrawal_after_unvalidated_install() -> Result<(), String> {
    run_refetch(Case::WithdrawAfterInstall).await
}
#[tokio::test(flavor = "current_thread")]
async fn retained_refetch_normal_withdrawal_preserves_transfer() -> Result<(), String> {
    run_refetch(Case::Withdraw).await
}
#[tokio::test(flavor = "current_thread")]
async fn retained_refetch_native_retirement_rejects_original_work() -> Result<(), String> {
    run_refetch(Case::Retire).await
}
#[tokio::test(flavor = "current_thread")]
async fn retained_refetch_permission_denial_rejects_original_work() -> Result<(), String> {
    run_refetch(Case::Deny).await
}
#[tokio::test(flavor = "current_thread")]
async fn retained_refetch_unexpected_abandonment_retires_transfer() -> Result<(), String> {
    run_refetch(Case::Abandon).await
}
