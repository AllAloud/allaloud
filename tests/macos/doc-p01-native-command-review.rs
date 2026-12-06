// Test-only exact-pin overlay. Real native AX owner/fixture, existing
// C1 contract test admission and reducer. No OS key injection, real
// input witness, activation, speech or production authorization.
use super::*;
use std::io::Read;
use std::time::Duration;
use xa11y_macos::ReaderSession;

mod focus_scope {
    include!("macos-focus-scope-review.rs");
}
mod scalar_service {
    include!("macos-scalar-service-review.rs");
}

// Same public native security-state query as the Mac runtime. Read only.
#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}
fn secure_input_active() -> bool {
    unsafe { IsSecureEventInputEnabled() != 0 }
}
fn allowed(pid: i32) -> bool {
    xa11y_macos::reader_accessibility_trusted()
        && !secure_input_active()
        && xa11y_macos::reader_application_matches(pid, &["org.allaloud.validation"])
        && xa11y_macos::reader_frontmost_pid() == Some(pid)
        && !secure_input_active()
}
fn invalidation() -> crate::events::LiveInvalidation {
    use crate::events::LiveInvalidation::*;
    if !xa11y_macos::reader_accessibility_trusted() {
        PermissionLost
    } else if secure_input_active() {
        ProtectedFocus
    } else {
        UnknownFocus
    }
}
fn exact_journal(path: &std::path::Path, expected: &[u8]) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut buffer = [0u8; 64];
    let Some(slice) = buffer.get_mut(..expected.len()) else {
        return false;
    };
    if file.read_exact(slice).is_err() || slice != expected {
        return false;
    }
    let mut extra = [0u8; 1];
    file.read(&mut extra).is_ok_and(|n| n == 0)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NativeScalarCase {
    Complete,
    Revision,
    OwnerStop,
}

fn native_scalar_command(case: NativeScalarCase) -> Result<(), String> {
    let revoke = case == NativeScalarCase::Revision;
    let stopped = case == NativeScalarCase::OwnerStop;
    if std::env::var("ALLALOUD_ISOLATED_MACOS_COMMAND").as_deref() != Ok("1")
        || std::env::var("GITHUB_ACTIONS").as_deref() != Ok("true")
    {
        return Err("Only the hosted isolated fixture may run this test".into());
    }
    let pid = std::env::var("ALLALOUD_DOC_P01_FIXTURE_PID")
        .checked()?
        .parse::<i32>()
        .checked()?;
    let directory = std::env::var_os("ALLALOUD_DOC_P01_FIXTURE_DIRECTORY")
        .map(std::path::PathBuf::from)
        .checked()?;
    if !xa11y_macos::reader_accessibility_trusted() {
        println!(
            r#"{{"event":"native_macos_command","status":"BLOCKED","permission":"accessibility"}}"#
        );
        return Ok(());
    }
    let journal = directory.join("scalar-revision");
    let revision_one = format!("{pid}:scalar-button:1");
    let witness = || exact_journal(&journal, revision_one.as_bytes());
    let privacy = || allowed(pid) && witness();
    let mut reader = ReaderSession::new().checked()?;
    let start = Instant::now();
    let anchor = loop {
        if start.elapsed() >= Duration::from_secs(4) {
            return Err("Independent scalar root not acquired".into());
        }
        if privacy() {
            if let Ok(structure) = reader.structure_for_pid_guarded(pid, privacy) {
                if reader.fixture_scalar_root_matches(pid, structure.anchor, privacy) {
                    break structure.anchor;
                }
            }
        }
        reader.wait(Duration::from_millis(20));
    };
    // Drain already queued notifications before the original capture.
    // No authority has yet been established in the contract test lane.
    reader.wait(Duration::from_millis(5));
    if !reader.fixture_scalar_root_matches(pid, anchor, privacy) {
        return Err("Original fixture root changed before capture".into());
    }
    // Acquire a fresh original structural receipt BEFORE contract-test
    // command admission. Do not create a replacement receipt in servicing.
    let observation = reader
        .structure_observation_for_pid_guarded(pid, privacy)
        .checked()?;
    assert_eq!(observation.structure().anchor, anchor);
    assert!(reader.revalidate_observation(&observation, privacy));
    let waker = reader.command_waker().checked()?;
    let fence = reader.capture_notice_fence(anchor, privacy).checked()?;
    assert!(reader.observation_unrevoked(&observation));
    let mut scopes = focus_scope::FocusScope::new(SessionId::FIRST, ProviderInstanceId::FIRST);
    let structural = scopes.observe_owned(anchor.into()).checked()?;
    let source = scopes.source();
    let object = ObjectRef {
        scope: ObjectScope {
            session: structural.scope.session,
            provider: ProviderInstanceId::FIRST,
            process: structural.scope.process.checked()?,
            window: structural.scope.window.checked()?,
            root: None,
            generation: ObjectGeneration::FIRST,
        },
        token: ObjectToken::FIRST,
    };
    let revision = RevisionRef {
        object,
        revision: Revision::FIRST,
    };
    let resolved = ScopeState {
        object: Some(object),
        revision: Some(revision),
        ..structural
    };

    // The existing contract-test lane provides deliberately simulated input
    // eligibility. It must not be mistaken for OS composition/layout or
    // modality qualification. Native object/revision evidence above is real.
    let mut f = fixture(Fact::Known(false))?;
    f.admission.disarm();
    f.context.resolved = resolved;
    let generation = f
        .sink
        .publish_live_contexts(f.eligibility.lease.generation, &[f.context])
        .checked()?;
    f.eligibility.lease = f.sink.live_lease(ProviderInstanceId::FIRST).checked()?;
    f.eligibility.expires_at = f.eligibility.lease.expires_at;
    f.eligibility.document_epoch = f.sink.document_epoch().current();
    f.eligibility.native.scope = resolved.scope;
    f.eligibility.mode = ReaderMode::NativeFocus;
    f.sink.register_live_source(generation, source).checked()?;
    let broker = f.sink.native_broker();
    let owner = broker.register_owner(ProviderInstanceId::FIRST).checked()?;
    owner.register_command_waker(&waker).checked()?;
    let original_wake_count = reader.command_wake_signal_count().checked()?;

    if !privacy()
        || !reader.observation_unrevoked(&observation)
        || !fence.is_unrevoked_for(&reader, anchor)
    {
        return Err("Original native observation retired before test command".into());
    }
    rearm(&mut f)?;
    let work = commit_focus(&mut f)?;
    let id = work.id();
    let mut route = work.begin_focus_read().checked()?;
    assert!(reader.command_wake_signal_count().checked()? > original_wake_count);

    let owner_active = std::cell::Cell::new(true);
    let denied_checks = std::cell::Cell::new(0usize);
    let owner_allowed = || {
        if owner_active.get() {
            true
        } else {
            denied_checks.set(denied_checks.get().saturating_add(1));
            false
        }
    };
    let service = scalar_service::FixtureScalarService {
        sink: &f.sink,
        owner: &owner,
        session: &reader,
        scopes: &scopes,
        pid,
        anchor,
        context: f.context,
        source,
        ticket: generation,
        owner_allowed: &owner_allowed,
        revision_current: Some(&witness),
        observation: Some(&observation),
        notice_fence: Some(&fence),
    };
    let began = Instant::now();
    let first = owner.pending_command_request().checked()?.checked()?;
    assert!(first.typed_query && first.request.capability == Capability::Role);
    assert_eq!(first.request.target, RequestTarget::Object(object));
    assert_eq!(first.request.revision, Some(revision));
    assert_eq!(first.original_generation, generation);
    assert!(service.serve_pending_fixture_query().checked()?);
    assert_eq!(
        route.poll(|_, _| Err(ErrorCode::Fault)).checked()?,
        FocusReadPoll::Progress
    );
    let role_us = began.elapsed().as_micros();
    let second = match owner.pending_command_request().checked()? {
        Some(request) => request,
        None => {
            let now = broker.now();
            let deadline_current = now.before(first.request.deadline);
            println!(
                r#"{{"event":"native_macos_command_missing_name","status":"FAIL","role_us":{role_us},"deadline_current":{deadline_current},"lease_current":{},"original_observation_current":{},"notice_current":{},"revision_current":{},"sink_closed":{}}}"#,
                f.sink
                    .live_lease(ProviderInstanceId::FIRST)
                    .is_some_and(|lease| lease.generation == generation),
                reader.observation_unrevoked(&observation),
                fence.is_unrevoked_for(&reader, anchor),
                witness(),
                f.sink.is_closed()
            );
            // Observe the original terminal, if available; never retry,
            // renew the deadline, or submit a replacement name query.
            let terminal = route.poll(|_, _| Err(ErrorCode::Fault));
            println!("Original command missing name terminal: {terminal:?}");
            return Err("Original name request no longer pending".into());
        }
    };
    assert!(reader.command_wake_signal_count().checked()? >= original_wake_count.saturating_add(2));
    assert!(second.typed_query && second.request.capability == Capability::Name);
    assert_eq!(second.request.target, first.request.target);
    assert_eq!(second.request.revision, first.request.revision);
    assert_eq!(second.original_generation, first.original_generation);
    assert_ne!(second.request.id, first.request.id);

    let mut delivered = 0usize;
    let outcome = if revoke {
        // Provider performs the actual independent title revision. Do not
        // renew the original lease or attempt a replacement native query.
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(directory.join("scalar-revise"))
            .checked()?;
        let changed = Instant::now();
        let revision_two = format!("{pid}:scalar-button:2");
        let pid_text = pid.to_string();
        // The independently authored original witness revokes authority
        // immediately. Do NOT wait for a notification or new revision.
        while witness() {
            if changed.elapsed() >= Duration::from_millis(500) || !allowed(pid) {
                return Err("Independent original scalar witness not retired".into());
            }
            reader.wait(Duration::from_millis(2));
        }
        assert!(!witness());
        let retired = Instant::now();
        // A still-pending request rejects; a deadline-retired request is
        // already absent. Neither may acquire a name from the new object.
        let result = service.serve_pending_fixture_query();
        assert!(matches!(result, Ok(false) | Err(ErrorCode::Stale)));
        if matches!(result, Ok(false)) {
            // Broker already retired the request. Host retirement must
            // also explicitly retire the original native observation.
            reader.retire_observation(&observation);
        }
        assert!(!reader.observation_unrevoked(&observation));
        f.sink
            .invalidate_live(crate::events::LiveInvalidation::UnknownFocus);
        assert!(f.sink.is_closed());
        assert!(f.sink.live_lease(ProviderInstanceId::FIRST).is_none());
        let outcome = match route
            .poll(|_, _| {
                delivered += 1;
                Err(ErrorCode::Fault)
            })
            .checked()?
        {
            FocusReadPoll::Finished(outcome) if outcome != TerminalOutcome::Completed => outcome,
            other => return Err(format!("Revoked command did not retire: {other:?}")),
        };
        let retirement_us = retired.elapsed().as_micros();
        // Only inspect the independent provider receipt and service the
        // original observer. No AX content read or authority renewal.
        while !exact_journal(&journal, revision_two.as_bytes())
            || !exact_journal(&directory.join("scalar-revised"), pid_text.as_bytes())
        {
            if changed.elapsed() >= Duration::from_millis(700) || !allowed(pid) {
                return Err("Independent new scalar revision receipt not observed".into());
            }
            reader.wait(Duration::from_millis(5));
        }
        while !fence.notification_delivered_since_capture()
            && changed.elapsed() < Duration::from_millis(700)
            && allowed(pid)
        {
            reader.wait(Duration::from_millis(5));
        }
        let observed = fence.notification_delivered_since_capture();
        let registered = fence.title_notification_registered();
        let notice_status = if observed {
            "OBSERVED"
        } else if registered {
            "NOT_OBSERVED"
        } else {
            "NOT_REGISTERED"
        };
        // This independent diagnostic is NEVER promoted to a notification
        // pass when the provider did not deliver a callback.
        println!(
            r#"{{"event":"native_macos_notice_delivery","status":"{notice_status}","title_registration":{registered},"delivered_notification":{observed},"retirement_us":{retirement_us},"journal_revision":true}}"#
        );
        outcome
    } else if stopped {
        // This exercises the owner stop predicate while the original
        // second command is still pending. No provider mutation, new
        // request, revision refresh, or permission bypass.
        assert!(witness());
        assert!(reader.observation_unrevoked(&observation));
        owner_active.set(false);
        let retired = Instant::now();
        assert_eq!(service.serve_pending_fixture_query(), Err(ErrorCode::Stale));
        assert!(denied_checks.get() > 0);
        assert!(witness());
        assert!(!reader.observation_unrevoked(&observation));
        assert!(f.sink.is_closed());
        assert!(f.sink.live_lease(ProviderInstanceId::FIRST).is_none());
        let outcome = match route
            .poll(|_, _| {
                delivered += 1;
                Err(ErrorCode::Fault)
            })
            .checked()?
        {
            FocusReadPoll::Finished(outcome) if outcome != TerminalOutcome::Completed => outcome,
            other => return Err(format!("Stopped owner command did not retire: {other:?}")),
        };
        println!(
            r#"{{"event":"native_macos_owner_stop","status":"PASS","original_revision_unchanged":true,"stop_gate_checked":true,"original_observation_retired":true,"retirement_us":{}}}"#,
            retired.elapsed().as_micros()
        );
        outcome
    } else {
        assert!(service.serve_pending_fixture_query().checked()?);
        let result = route
            .poll(|role, name| {
                delivered += 1;
                assert_eq!(role.source, source);
                assert_eq!(name.source, source);
                assert_eq!(role.fact, Fact::Known(okur_core::Role::Button));
                assert_eq!(name.fact, Fact::Known("Open sample".into()));
                assert_eq!(broker.outstanding(ProviderInstanceId::FIRST), Ok(2));
                Ok(())
            })
            .checked()?;
        assert_eq!(result, FocusReadPoll::Finished(TerminalOutcome::Completed));
        TerminalOutcome::Completed
    };
    assert_eq!(delivered, usize::from(case == NativeScalarCase::Complete));
    let terminal = f.reducer.take_terminal().checked()?;
    assert_eq!(terminal.id, id);
    assert_eq!(terminal.outcome, outcome);
    assert!(f.reducer.take_terminal().is_none());
    assert_eq!(broker.outstanding(ProviderInstanceId::FIRST).checked()?, 0);
    assert_eq!(
        broker.reserved_bytes(ProviderInstanceId::FIRST).checked()?,
        0
    );
    println!(
        r#"{{"event":"native_macos_command_wake","registered":true,"signals":{},"shared_ledger":true}}"#,
        reader
            .command_wake_signal_count()
            .checked()?
            .saturating_sub(original_wake_count)
    );
    println!(
        r#"{{"event":"native_macos_command","status":"PASS","revoked":{revoke},"owner_stopped":{stopped},"role_us":{role_us},"elapsed_us":{},"reducer_deliveries":{delivered},"reservations_drained":true,"terminal_once":true,"simulated_input":true,"native_effect":false,"speech":false}}"#,
        began.elapsed().as_micros()
    );
    Ok(())
}

#[test]
#[ignore = "explicit hosted native fixture"]
fn native_macos_typed_scalar_command() -> Result<(), String> {
    native_scalar_command(NativeScalarCase::Complete)
}
#[test]
#[ignore = "explicit hosted native fixture"]
fn native_macos_typed_scalar_revision_revoked() -> Result<(), String> {
    native_scalar_command(NativeScalarCase::Revision)
}

#[test]
#[ignore = "explicit hosted native fixture"]
fn native_macos_typed_scalar_owner_stopped() -> Result<(), String> {
    native_scalar_command(NativeScalarCase::OwnerStop)
}
