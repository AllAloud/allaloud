use super::*;
use crate::aom::AomNode;
use crate::event::{AccessibilityEvent, FocusEvent, Role, TextContext};
use std::sync::{Arc, Barrier};
use std::thread;

fn fixture() -> (Scope, ObjectRef, RevisionRef, TextRevisionRef, ScopeState) {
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
            session: SessionId::FIRST,
            provider: ProviderInstanceId::FIRST,
            process: ProcessIncarnation::FIRST,
            window: WindowIncarnation::FIRST,
            root: Some(RootIncarnation::FIRST),
            generation: ObjectGeneration::FIRST,
        },
        token: ObjectToken::FIRST,
    };
    let revision = RevisionRef {
        object,
        revision: Revision::FIRST,
    };
    let text_revision = TextRevisionRef {
        object,
        revision: TextRevision::FIRST,
    };
    let state = ScopeState {
        scope,
        object: Some(object),
        revision: Some(revision),
        text_revision: Some(text_revision),
    };
    (scope, object, revision, text_revision, state)
}
fn tick(nanos: u64) -> MonoInstant {
    MonoInstant {
        clock: ClockId::FIRST,
        nanos,
    }
}
fn budget() -> Budget {
    Budget {
        max_items: 1000,
        max_bytes: 4096,
        max_depth: 12,
    }
}
fn request() -> (RequestMeta, ScopeState) {
    let (scope, object, revision, text_revision, state) = fixture();
    (
        RequestMeta {
            id: RequestId::FIRST,
            scope,
            target: RequestTarget::Object(object),
            required_match: ScopeMatch::ObjectRevision,
            revision: Some(revision),
            text_revision: Some(text_revision),
            deadline: tick(100),
            budget: budget(),
            cancellation: CancellationToken::new(),
            capability: Capability::Activate,
        },
        state,
    )
}
#[test]
fn scoped_identity_retirement_and_focus_independence() -> Result<(), Box<dyn std::error::Error>> {
    let (scope, object, revision, _, state) = fixture();
    let mut new = state;
    new.scope.focus = FocusGeneration::FIRST.checked_next();
    assert!(new.matches(
        scope,
        RequestTarget::Object(object),
        ScopeMatch::ObjectRevision,
        Some(revision),
        None
    ));
    assert!(!new.matches(
        scope,
        RequestTarget::Object(object),
        ScopeMatch::Focus,
        None,
        None
    ));
    for changed in [
        Scope {
            session: SessionId::FIRST.checked_next().ok_or("counter exhausted")?,
            ..scope
        },
        Scope {
            provider: ProviderInstanceId::FIRST.checked_next(),
            ..scope
        },
        Scope {
            process: ProcessIncarnation::FIRST.checked_next(),
            ..scope
        },
        Scope {
            window: WindowIncarnation::FIRST.checked_next(),
            ..scope
        },
        Scope {
            root: RootIncarnation::FIRST.checked_next(),
            ..scope
        },
        Scope {
            document: DocumentGeneration::FIRST.checked_next(),
            ..scope
        },
    ] {
        new.scope = changed;
        assert!(!new.matches(
            scope,
            RequestTarget::Object(object),
            ScopeMatch::ObjectRevision,
            Some(revision),
            None
        ));
    }
    let other = ObjectRef {
        scope: ObjectScope {
            provider: ProviderInstanceId::FIRST
                .checked_next()
                .ok_or("counter exhausted")?,
            ..object.scope
        },
        ..object
    };
    assert_ne!(object, other);
    let replacement = ObjectRef {
        scope: ObjectScope {
            generation: ObjectGeneration::FIRST
                .checked_next()
                .ok_or("counter exhausted")?,
            ..object.scope
        },
        ..object
    };
    new = ScopeState {
        object: Some(replacement),
        ..state
    };
    assert!(!new.matches(
        scope,
        RequestTarget::Object(object),
        ScopeMatch::Window,
        None,
        None
    ));
    assert_ne!(replacement, object);
    Ok(())
}
#[test]
fn scope_missing_fields_never_authorize() -> Result<(), Box<dyn std::error::Error>> {
    let (scope, object, _, _, state) = fixture();
    let empty = Scope::session(scope.session);
    for matching in [
        ScopeMatch::Provider,
        ScopeMatch::Process,
        ScopeMatch::Window,
        ScopeMatch::Root,
        ScopeMatch::Document,
        ScopeMatch::Focus,
        ScopeMatch::ObjectRevision,
        ScopeMatch::TextRevision,
    ] {
        assert!(!empty.matches(empty, matching));
    }
    assert!(!state.matches(
        scope,
        RequestTarget::Object(object),
        ScopeMatch::ObjectRevision,
        None,
        None
    ));
    assert!(!state.matches(
        scope,
        RequestTarget::Object(object),
        ScopeMatch::TextRevision,
        None,
        None
    ));
    assert!(!Scope {
        provider: None,
        ..scope
    }
    .is_well_formed());
    Ok(())
}
#[test]
fn facts_distinguish_unknown_absent_false_and_denial() -> Result<(), Box<dyn std::error::Error>> {
    assert_ne!(Fact::<bool>::Unknown, Fact::Known(false));
    assert_ne!(Fact::<bool>::Absent, Fact::Unsupported);
    assert_ne!(Fact::<bool>::Denied, Fact::Unavailable);
    assert_ne!(
        CapabilityState::PermissionDenied,
        CapabilityState::TemporarilyUnavailable
    );
    assert_eq!(
        Fact::from_legacy_flag(false, Sensitivity::Ordinary),
        Fact::Unknown
    );
    let mut node = AomNode::new(7, Role::Button).with_name("synthetic protected canary");
    node.states.selected = Some(false);
    node.states.disabled = true;
    let ordinary = node.semantic_facts(Sensitivity::Ordinary);
    assert_eq!(ordinary.selected, Fact::Known(false));
    assert_eq!(ordinary.disabled, Fact::Known(true));
    let protected = node.semantic_facts(Sensitivity::Protected);
    assert_eq!(protected.name, Fact::Protected);
    assert_eq!(protected.value, Fact::Protected);
    assert!(!format!("{protected:?}").contains("canary"));
    assert!(!format!("{ordinary:?}").contains("canary"));
    Ok(())
}
#[test]
fn metadata_independent_sources_and_clock_validation() -> Result<(), Box<dyn std::error::Error>> {
    let (scope, object, revision, _, state) = fixture();
    let m = LiveMetadata {
        schema: LIVE_VERSION,
        source: SourceRef {
            session: scope.session,
            provider: scope.provider,
            source: SourceId::FIRST,
        },
        source_seq: SourceSequence::FIRST,
        scope,
        matching: ScopeMatch::ObjectRevision,
        observed_at: tick(1),
        enqueued_at: tick(2),
        causal: Some(CausalId::FIRST),
        target: Some(object),
        revision: Some(revision),
        text_revision: None,
        sensitivity: Sensitivity::Ordinary,
    };
    assert_eq!(m.validate(&state), Ok(()));
    assert_eq!(
        LiveMetadata {
            source: SourceRef {
                source: SourceId::FIRST.checked_next().ok_or("counter exhausted")?,
                ..m.source
            },
            ..m
        }
        .validate(&state),
        Ok(())
    );
    assert_eq!(
        LiveMetadata {
            enqueued_at: tick(0),
            ..m
        }
        .validate(&state),
        Err(ErrorCode::Stale)
    );
    assert_eq!(
        LiveMetadata {
            schema: Version { major: 2, minor: 0 },
            ..m
        }
        .validate(&state),
        Err(ErrorCode::InvalidVersion)
    );
    assert_eq!(
        LiveMetadata {
            enqueued_at: MonoInstant {
                clock: ClockId::FIRST.checked_next().ok_or("counter exhausted")?,
                nanos: 2
            },
            ..m
        }
        .validate(&state),
        Err(ErrorCode::Stale)
    );
    Ok(())
}
#[test]
fn request_failures_explicit_and_permission_fail_closed() -> Result<(), Box<dyn std::error::Error>>
{
    let (req, state) = request();
    for (cap, error) in [
        (CapabilityState::Unsupported, ErrorCode::Unsupported),
        (CapabilityState::Unknown, ErrorCode::UnknownCapability),
        (
            CapabilityState::PermissionDenied,
            ErrorCode::PermissionDenied,
        ),
        (
            CapabilityState::TemporarilyUnavailable,
            ErrorCode::ProviderLost,
        ),
    ] {
        assert_eq!(req.validate(&state, tick(2), cap), Err(error));
    }
    assert_eq!(
        req.validate(&state, tick(100), CapabilityState::Supported),
        Err(ErrorCode::Deadline)
    );
    assert!(matches!(
        req.begin_action(
            &state,
            tick(2),
            CapabilityState::Supported,
            Permission::Unknown,
            Sensitivity::Ordinary,
            ActionAuthorization::Ordinary
        ),
        Err(ErrorCode::PermissionDenied)
    ));
    assert!(matches!(
        req.begin_action(
            &state,
            tick(2),
            CapabilityState::Supported,
            Permission::Granted,
            Sensitivity::Protected,
            ActionAuthorization::Ordinary
        ),
        Err(ErrorCode::Protected)
    ));
    Ok(())
}
#[test]
fn queued_action_cancelled_before_dispatch_barrier() -> Result<(), Box<dyn std::error::Error>> {
    let (req, state) = request();
    let token = req.cancellation.clone();
    let barrier = Arc::new(Barrier::new(2));
    let b = barrier.clone();
    let handle = thread::spawn(move || {
        b.wait();
        req.begin_action(
            &state,
            tick(2),
            CapabilityState::Supported,
            Permission::Granted,
            Sensitivity::Ordinary,
            ActionAuthorization::Ordinary,
        )
        .is_err()
    });
    assert_eq!(token.cancel(), CancelDisposition::BeforeDispatch);
    barrier.wait();
    assert!(handle.join().map_err(|_| "worker failed")?);
    Ok(())
}
#[test]
fn in_flight_action_cancellation_never_verified_effect() -> Result<(), Box<dyn std::error::Error>> {
    let (req, state) = request();
    let token = req.cancellation.clone();
    let barrier = Arc::new(Barrier::new(2));
    let b = barrier.clone();
    let handle = thread::spawn(
        move || -> Result<ActionOutcome, Box<dyn std::error::Error + Send + Sync>> {
            let action = req.begin_action(
                &state,
                tick(2),
                CapabilityState::Supported,
                Permission::Granted,
                Sensitivity::Ordinary,
                ActionAuthorization::Ordinary,
            );
            b.wait();
            b.wait();
            let action = action?;
            let e = EffectEvidence {
                request: req.id,
                target: state.object.ok_or("missing object")?,
                observed_at: tick(4),
                revision: state.revision,
                text_revision: state.text_revision,
            };
            assert!(!action.receipt(NativeReceipt::ReportedSuccess).is_terminal());
            Ok(action.finish(&state, tick(5), Some(e)))
        },
    );
    barrier.wait();
    assert_eq!(token.cancel(), CancelDisposition::InFlight);
    barrier.wait();
    assert_eq!(
        handle
            .join()
            .map_err(|_| "worker failed")?
            .map_err(|e| e.to_string())?,
        ActionOutcome::OutcomeUnknown(ErrorCode::OutcomeUnknown)
    );
    Ok(())
}
#[test]
fn fake_provider_stale_before_dispatch_unknown_after_deadline_and_no_retry(
) -> Result<(), Box<dyn std::error::Error>> {
    let (req, state) = request();
    let mut replacement = state;
    replacement.scope.window = WindowIncarnation::FIRST.checked_next();
    let mut effects = 0;
    if req
        .begin_action(
            &replacement,
            tick(2),
            CapabilityState::Supported,
            Permission::Granted,
            Sensitivity::Ordinary,
            ActionAuthorization::Ordinary,
        )
        .is_ok()
    {
        effects += 1;
    }
    assert_eq!(effects, 0);
    let action = req.begin_action(
        &state,
        tick(3),
        CapabilityState::Supported,
        Permission::Granted,
        Sensitivity::Ordinary,
        ActionAuthorization::Ordinary,
    )?;
    effects += 1;
    let e = EffectEvidence {
        request: req.id,
        target: state.object.ok_or("missing object")?,
        observed_at: tick(4),
        revision: state.revision,
        text_revision: state.text_revision,
    };
    assert_eq!(
        action.finish(&state, tick(100), Some(e)),
        ActionOutcome::OutcomeUnknown(ErrorCode::OutcomeUnknown)
    );
    assert!(req
        .begin_action(
            &state,
            tick(5),
            CapabilityState::Supported,
            Permission::Granted,
            Sensitivity::Ordinary,
            ActionAuthorization::Ordinary
        )
        .is_err());
    assert_eq!(effects, 1);
    Ok(())
}
#[test]
fn observed_effect_is_target_specific_and_legacy_bool_is_not_success(
) -> Result<(), Box<dyn std::error::Error>> {
    let (req, state) = request();
    assert_eq!(
        ActionOutcome::legacy_receipt(req.id, true),
        ActionOutcome::Accepted(req.id)
    );
    assert_eq!(
        ActionOutcome::legacy_receipt(req.id, false),
        ActionOutcome::OutcomeUnknown(ErrorCode::OutcomeUnknown)
    );
    let action = req.begin_action(
        &state,
        tick(2),
        CapabilityState::Supported,
        Permission::Granted,
        Sensitivity::Ordinary,
        ActionAuthorization::Ordinary,
    )?;
    let e = EffectEvidence {
        request: req.id,
        target: state.object.ok_or("missing object")?,
        observed_at: tick(3),
        revision: state.revision,
        text_revision: state.text_revision,
    };
    assert_eq!(
        action.finish(&state, tick(4), Some(e)),
        ActionOutcome::Observed(e)
    );
    Ok(())
}
#[test]
fn consent_binds_content_target_request_and_expiry() -> Result<(), Box<dyn std::error::Error>> {
    let (req, state) = request();
    let binding = ConsentBinding {
        target: state.object.ok_or("missing object")?,
        action: req.capability,
        content_fingerprint: [1; 32],
    };
    let grant = ConsentGrant::approved(binding, req.id, tick(20), Sensitivity::Ordinary)?;
    let changed = ConsentBinding {
        content_fingerprint: [2; 32],
        ..binding
    };
    assert!(matches!(
        req.begin_action(
            &state,
            tick(2),
            CapabilityState::Supported,
            Permission::Granted,
            Sensitivity::Ordinary,
            ActionAuthorization::ConsentRequired {
                binding: changed,
                grant: Some(grant)
            }
        ),
        Err(ErrorCode::PermissionDenied)
    ));
    assert!(matches!(
        req.begin_action(
            &state,
            tick(20),
            CapabilityState::Supported,
            Permission::Granted,
            Sensitivity::Ordinary,
            ActionAuthorization::ConsentRequired {
                binding,
                grant: Some(grant)
            }
        ),
        Err(ErrorCode::PermissionDenied)
    ));
    assert!(ConsentGrant::approved(binding, req.id, tick(20), Sensitivity::Protected).is_err());
    assert!(req
        .begin_action(
            &state,
            tick(3),
            CapabilityState::Supported,
            Permission::Granted,
            Sensitivity::Ordinary,
            ActionAuthorization::ConsentRequired {
                binding,
                grant: Some(grant)
            }
        )
        .is_ok());
    Ok(())
}
#[test]
fn partial_result_is_budgeted_revision_scoped_and_cancelled(
) -> Result<(), Box<dyn std::error::Error>> {
    let (mut req, state) = request();
    req.capability = Capability::Relations;
    let revision = state.revision.ok_or("missing revision")?;
    let usage = Usage {
        items: 10,
        bytes: 80,
        depth: 2,
    };
    let remaining = req.budget.remaining_after(usage).ok_or("invalid usage")?;
    let c = Continuation::new(&req, ContinuationId::FIRST, revision, remaining)?;
    let dispatch = req.begin_dispatch(&state, tick(2), CapabilityState::Supported)?;
    let result = dispatch.complete_query(
        &state,
        tick(3),
        usage,
        QueryResult::Partial {
            facts: vec![1; 10],
            revision,
            continuation: c.clone(),
        },
    );
    assert!(matches!(result, QueryResult::Partial { .. }));
    let next = RequestMeta {
        id: RequestId::FIRST.checked_next().ok_or("counter exhausted")?,
        budget: remaining,
        cancellation: CancellationToken::new(),
        ..req.clone()
    };
    assert_eq!(c.resume(&next, &state, tick(4)), Ok(ContinuationId::FIRST));
    let stale = ScopeState {
        revision: Some(RevisionRef {
            revision: Revision::FIRST.checked_next().ok_or("counter exhausted")?,
            ..revision
        }),
        ..state
    };
    assert_eq!(c.resume(&next, &stale, tick(4)), Err(ErrorCode::Stale));
    let absent = RequestMeta {
        revision: None,
        ..next.clone()
    };
    assert_eq!(c.resume(&absent, &state, tick(4)), Err(ErrorCode::Stale));
    let oversized = RequestMeta {
        budget: budget(),
        ..next.clone()
    };
    assert_eq!(
        c.resume(&oversized, &state, tick(4)),
        Err(ErrorCode::InvalidBudget)
    );
    req.cancellation.cancel();
    assert_eq!(
        c.resume(&next, &state, tick(4)),
        Err(ErrorCode::CancelledBeforeDispatch)
    );
    Ok(())
}
#[test]
fn bounded_fake_relationship_walk_distinguishes_loaded_and_total(
) -> Result<(), Box<dyn std::error::Error>> {
    // Two nodes reference each other; the visited set is bounded by the page budget.
    let mut seen = Vec::new();
    let mut node = 0;
    let budget = Budget {
        max_items: 4,
        max_bytes: 32,
        max_depth: 4,
    };
    while budget.allows(Usage {
        items: seen.len() as u32 + 1,
        bytes: (seen.len() as u32 + 1) * 4,
        depth: seen.len() as u16 + 1,
    }) {
        if seen.contains(&node) {
            break;
        }
        seen.push(node);
        node = 1 - node;
    }
    assert_eq!(seen, vec![0, 1]);
    let loaded = 10;
    let total = Fact::Known(100);
    assert_ne!(Fact::Known(loaded), total);
    assert_ne!(Fact::<usize>::Unknown, total);
    Ok(())
}
#[test]
fn unicode_fixture_all_coordinate_boundaries() -> Result<(), Box<dyn std::error::Error>> {
    let (_, _, _, rev, _) = fixture();
    let text = "A😀e\u{301} אב 👩‍👩‍👧‍👦 12";
    let mut utf16 = 0;
    for (scalar, (byte, ch)) in text.char_indices().enumerate() {
        assert_eq!(
            offset_to_byte(text, OffsetUnit::UnicodeScalar, scalar as u64),
            Ok(byte)
        );
        assert_eq!(offset_to_byte(text, OffsetUnit::Utf16, utf16), Ok(byte));
        assert_eq!(
            offset_to_byte(text, OffsetUnit::Utf8Byte, byte as u64),
            Ok(byte)
        );
        for inner in 1..ch.len_utf8() {
            assert_eq!(
                offset_to_byte(text, OffsetUnit::Utf8Byte, (byte + inner) as u64),
                Err(ErrorCode::InvalidBoundary)
            );
        }
        if ch.len_utf16() == 2 {
            assert_eq!(
                offset_to_byte(text, OffsetUnit::Utf16, utf16 + 1),
                Err(ErrorCode::InvalidBoundary)
            );
        }
        utf16 += ch.len_utf16() as u64;
    }
    assert_eq!(
        offset_to_byte(text, OffsetUnit::Utf16, utf16),
        Ok(text.len())
    );
    let r = TextRange::numeric(rev, OffsetUnit::Utf16, 1, 3)?;
    let bytes = r.byte_range(rev, text, Sensitivity::Ordinary)?;
    assert_eq!(text.get(bytes), Some("😀"));
    let combining = TextRange::numeric(rev, OffsetUnit::Utf16, 3, 5)?;
    assert_eq!(
        text.get(combining.byte_range(rev, text, Sensitivity::Ordinary)?),
        Some("e\u{301}")
    );
    assert!(offset_to_byte(text, OffsetUnit::Utf16, 4).is_ok()); // scalar boundary, not grapheme boundary
    let stale = TextRevisionRef {
        revision: TextRevision::FIRST
            .checked_next()
            .ok_or("counter exhausted")?,
        ..rev
    };
    assert_eq!(
        r.byte_range(stale, text, Sensitivity::Ordinary),
        Err(ErrorCode::Stale)
    );
    assert_eq!(
        r.byte_range(rev, text, Sensitivity::Protected),
        Err(ErrorCode::Protected)
    );
    let native = TextRange {
        revision: rev,
        coordinate: RangeCoordinate::NativeToken(ProviderRangeToken::FIRST),
    };
    assert_eq!(
        native.byte_range(rev, text, Sensitivity::Ordinary),
        Err(ErrorCode::Unsupported)
    );
    Ok(())
}
#[test]
fn legacy_text_golden_and_selection_uncertainty() -> Result<(), Box<dyn std::error::Error>> {
    let (_, _, _, rev, _) = fixture();
    let golden = r#"{"text":"A😀é אב","caret":2,"selection":[1,3]}"#;
    let text: TextContext = serde_json::from_str(golden)?;
    assert_eq!(serde_json::to_string(&text)?, golden);
    let view = text.semantic_text_view(rev, Sensitivity::Ordinary)?;
    assert!(matches!(
        view.selection,
        Selection::Range {
            direction: Fact::Unknown,
            ..
        }
    ));
    assert!(text
        .semantic_text_view(rev, Sensitivity::Protected)
        .is_err());
    let e = AccessibilityEvent::TextContext(text);
    let serialized = serde_json::to_string(&e)?;
    assert_eq!(serialized, format!("{{\"TextContext\":{golden}}}"));
    assert_eq!(serde_json::from_str::<AccessibilityEvent>(&serialized)?, e);
    let focus = AccessibilityEvent::Focus(FocusEvent::new(Role::Button).with_name("Save"));
    let focus_wire = serde_json::to_value(&focus)?;
    assert_eq!(
        serde_json::from_value::<AccessibilityEvent>(focus_wire)?,
        focus
    );
    Ok(())
}
#[test]
fn checked_identity_sequence_overflow() -> Result<(), Box<dyn std::error::Error>> {
    assert!(Sequence::from_counter(0).is_none());
    assert!(Sequence::from_counter(u64::MAX)
        .ok_or("invalid sequence")?
        .checked_next()
        .is_none());
    assert_eq!(
        SessionId::FIRST
            .checked_next()
            .ok_or("counter exhausted")?
            .get(),
        2
    );
    Ok(())
}
#[test]
fn type_sizes_and_metadata_operation_samples() -> Result<(), Box<dyn std::error::Error>> {
    use std::{hint::black_box, mem::size_of, time::Instant};
    let (scope, object, revision, _, state) = fixture();
    let (request, _) = request();
    let n = 100_000;
    let started = Instant::now();
    for _ in 0..n {
        black_box(black_box(state).matches(
            black_box(scope),
            RequestTarget::Object(black_box(object)),
            ScopeMatch::ObjectRevision,
            Some(black_box(revision)),
            None,
        ));
    }
    let scope_ns = started.elapsed().as_nanos() / n;
    let started = Instant::now();
    for _ in 0..n {
        black_box(black_box(&request.cancellation).is_cancelled());
    }
    let cancel_ns = started.elapsed().as_nanos() / n;
    let started = Instant::now();
    let mut id = ObjectToken::FIRST;
    for _ in 0..n {
        id = black_box(id).checked_next().ok_or("counter")?;
    }
    black_box(id);
    let id_ns = started.elapsed().as_nanos() / n;
    let started = Instant::now();
    for _ in 0..n {
        black_box(black_box(Admission::Accepted(Sequence::FIRST)).legacy_bool());
    }
    let admission_ns = started.elapsed().as_nanos() / n;
    let started = Instant::now();
    for _ in 0..n {
        black_box(Fact::from_legacy_flag(
            black_box(false),
            Sensitivity::Ordinary,
        ));
    }
    let fact_ns = started.elapsed().as_nanos() / n;
    println!("C0 size_bytes scope={} object={} revision={} metadata={} request={} text_range={} cancellation={} admission={} scope_check_ns_mean={} cancellation_check_ns_mean={} identity_increment_ns_mean={} admission_bool_ns_mean={} fact_adapter_ns_mean={} iterations={n}",
        size_of::<Scope>(), size_of::<ObjectRef>(), size_of::<RevisionRef>(), size_of::<LiveMetadata>(),
        size_of::<RequestMeta>(), size_of::<TextRange>(), size_of::<CancellationToken>(), size_of::<Admission>(), scope_ns, cancel_ns, id_ns, admission_ns, fact_ns);
    Ok(())
}

#[test]
fn query_completion_rejects_missing_revision_and_excess_usage(
) -> Result<(), Box<dyn std::error::Error>> {
    let (req, state) = request();
    let permit = req.begin_dispatch(&state, tick(2), CapabilityState::Supported)?;
    let result = permit.complete_query(
        &state,
        tick(3),
        Usage {
            items: 1,
            bytes: 1,
            depth: 1,
        },
        QueryResult::Complete {
            facts: true,
            revision: None,
        },
    );
    assert!(matches!(
        result,
        QueryResult::Error {
            code: ErrorCode::Stale
        }
    ));
    let (req, state) = request();
    let permit = req.begin_dispatch(&state, tick(2), CapabilityState::Supported)?;
    let result = permit.complete_query(
        &state,
        tick(3),
        Usage {
            items: 1001,
            bytes: 1,
            depth: 1,
        },
        QueryResult::Complete {
            facts: true,
            revision: state.revision,
        },
    );
    assert!(matches!(
        result,
        QueryResult::Error {
            code: ErrorCode::InvalidBudget
        }
    ));
    let (req, state) = request();
    let permit = req.begin_dispatch(&state, tick(2), CapabilityState::Supported)?;
    req.cancellation.cancel();
    let result = permit.complete_query(
        &state,
        tick(3),
        Usage {
            items: 1,
            bytes: 1,
            depth: 1,
        },
        QueryResult::Complete {
            facts: true,
            revision: state.revision,
        },
    );
    assert!(matches!(
        result,
        QueryResult::Error {
            code: ErrorCode::Cancelled
        }
    ));
    assert!(matches!(
        req.begin_dispatch(&state, tick(3), CapabilityState::Supported),
        Err(ErrorCode::OutcomeUnknown)
    ));
    Ok(())
}

#[test]
fn independent_utf16_oracle_and_generated_boundaries() -> Result<(), Box<dyn std::error::Error>> {
    let known = "A😀e\u{301} אב";
    for (unit, byte) in [
        (0, 0),
        (1, 1),
        (3, 5),
        (4, 6),
        (5, 8),
        (6, 9),
        (7, 11),
        (8, 13),
    ] {
        assert_eq!(offset_to_byte(known, OffsetUnit::Utf16, unit), Ok(byte));
    }
    let alphabet = ['a', '😀', '\u{301}', 'א', 'ב', '\u{200d}', '👩', '9'];
    let mut seed = 42_u32;
    for _ in 0..64 {
        let mut sample = String::new();
        for _ in 0..24 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let ch = alphabet
                .get((seed >> 16) as usize % alphabet.len())
                .ok_or("alphabet")?;
            sample.push(*ch);
        }
        for byte in 0..=sample.len() {
            if let Some(prefix) = sample.get(..byte) {
                assert_eq!(
                    offset_to_byte(
                        &sample,
                        OffsetUnit::Utf16,
                        prefix.encode_utf16().count() as u64
                    ),
                    Ok(byte)
                );
                assert_eq!(
                    offset_to_byte(
                        &sample,
                        OffsetUnit::UnicodeScalar,
                        prefix.chars().count() as u64
                    ),
                    Ok(byte)
                );
            } else {
                assert_eq!(
                    offset_to_byte(&sample, OffsetUnit::Utf8Byte, byte as u64),
                    Err(ErrorCode::InvalidBoundary)
                );
            }
        }
    }
    Ok(())
}

#[test]
fn typed_action_port_effect_and_retirement() -> Result<(), Box<dyn std::error::Error>> {
    struct FakeProvider {
        count: u32,
    }
    impl NativeActionPort<()> for FakeProvider {
        fn execute(&mut self, (): (), _dispatch: &ActionDispatch) -> NativeReceipt {
            self.count += 1;
            NativeReceipt::ReportedSuccess
        }
    }
    let (req, state) = request();
    let mut provider = FakeProvider { count: 0 };
    let dispatch = req.begin_action(
        &state,
        tick(2),
        CapabilityState::Supported,
        Permission::Granted,
        Sensitivity::Ordinary,
        ActionAuthorization::Ordinary,
    )?;
    assert_eq!(dispatch.dispatched(), ActionOutcome::Dispatched(req.id));
    let receipt = provider.execute((), &dispatch);
    assert_eq!(
        dispatch.receipt(receipt),
        ActionOutcome::NativeReceipt(NativeReceipt::ReportedSuccess)
    );
    assert_eq!(provider.count, 1);
    let evidence = EffectEvidence {
        request: req.id,
        target: state.object.ok_or("missing object")?,
        observed_at: tick(3),
        revision: state.revision,
        text_revision: state.text_revision,
    };
    assert_eq!(
        dispatch.finish(&state, tick(4), Some(evidence)),
        ActionOutcome::Observed(evidence)
    );
    assert_eq!(
        req.cancellation.cancel(),
        CancelDisposition::AfterCompletion
    );
    assert!(req.cancellation.is_cancelled());
    assert!(req
        .begin_action(
            &state,
            tick(5),
            CapabilityState::Supported,
            Permission::Granted,
            Sensitivity::Ordinary,
            ActionAuthorization::Ordinary
        )
        .is_err());
    assert_eq!(provider.count, 1);
    Ok(())
}

const ALL_MATCH_POLICIES: [ScopeMatch; 9] = [
    ScopeMatch::Session,
    ScopeMatch::Provider,
    ScopeMatch::Process,
    ScopeMatch::Window,
    ScopeMatch::Root,
    ScopeMatch::Document,
    ScopeMatch::Focus,
    ScopeMatch::ObjectRevision,
    ScopeMatch::TextRevision,
];

#[test]
fn explicit_revisions_are_conjunctive_under_every_matching_policy() -> Result<(), ErrorCode> {
    let (scope, object, revision, text, current) = fixture();
    let newer_object = RevisionRef {
        revision: revision.revision.checked_next().ok_or(ErrorCode::Fault)?,
        ..revision
    };
    let newer_text = TextRevisionRef {
        revision: text.revision.checked_next().ok_or(ErrorCode::Fault)?,
        ..text
    };
    let target = RequestTarget::Object(object);
    for policy in ALL_MATCH_POLICIES {
        assert!(
            current.matches(scope, target, policy, Some(revision), Some(text)),
            "{policy:?}"
        );
        assert!(
            !current.matches(scope, target, policy, Some(newer_object), Some(text)),
            "{policy:?}"
        );
        assert!(
            !current.matches(scope, target, policy, Some(revision), Some(newer_text)),
            "{policy:?}"
        );
        for state in [
            ScopeState {
                revision: None,
                ..current
            },
            ScopeState {
                text_revision: None,
                ..current
            },
            ScopeState {
                object: None,
                ..current
            },
            ScopeState {
                revision: Some(newer_object),
                ..current
            },
            ScopeState {
                text_revision: Some(newer_text),
                ..current
            },
        ] {
            assert!(
                !state.matches(scope, target, policy, Some(revision), Some(text)),
                "{policy:?}"
            );
        }
    }
    // Independent revision domains: missing a required kind is not compensated
    // by a different valid revision.
    assert!(!current.matches(scope, target, ScopeMatch::ObjectRevision, None, Some(text)));
    assert!(!current.matches(
        scope,
        target,
        ScopeMatch::TextRevision,
        Some(revision),
        None
    ));
    // Stable non-revision-bound review remains legal under a window policy.
    assert!(current.matches(scope, target, ScopeMatch::Window, None, None));
    Ok(())
}

#[test]
fn contradictory_revision_metadata_and_wrong_targets_fail_closed() -> Result<(), ErrorCode> {
    let (scope, object, revision, text, current) = fixture();
    let other = ObjectRef {
        token: object.token.checked_next().ok_or(ErrorCode::Fault)?,
        ..object
    };
    let other_revision = RevisionRef {
        object: other,
        ..revision
    };
    let other_text = TextRevisionRef {
        object: other,
        ..text
    };
    for policy in ALL_MATCH_POLICIES {
        assert!(!current.matches(
            scope,
            RequestTarget::Object(other),
            policy,
            Some(revision),
            Some(text)
        ));
        assert!(!current.matches(
            scope,
            RequestTarget::Object(object),
            policy,
            Some(other_revision),
            Some(text)
        ));
        assert!(!current.matches(
            scope,
            RequestTarget::Object(object),
            policy,
            Some(revision),
            Some(other_text)
        ));
        // A provider snapshot echoing a foreign revision must not be sufficient.
        let contradictory = ScopeState {
            text_revision: Some(other_text),
            ..current
        };
        assert!(!contradictory.matches(
            scope,
            RequestTarget::Object(object),
            policy,
            Some(revision),
            Some(other_text)
        ));
        let contradictory = ScopeState {
            revision: Some(other_revision),
            ..current
        };
        assert!(!contradictory.matches(
            scope,
            RequestTarget::Object(object),
            policy,
            Some(other_revision),
            Some(text)
        ));
    }
    for target in [
        RequestTarget::Session,
        RequestTarget::Provider,
        RequestTarget::Window,
    ] {
        assert!(!current.matches(scope, target, ScopeMatch::Session, Some(revision), None));
        assert!(!current.matches(scope, target, ScopeMatch::Session, None, Some(text)));
    }
    // Root traversal may bind an explicit independently resolved object anchor.
    assert!(current.matches(
        scope,
        RequestTarget::Root,
        ScopeMatch::Root,
        Some(revision),
        Some(text)
    ));
    assert!(!current.matches(
        scope,
        RequestTarget::Root,
        ScopeMatch::Root,
        Some(other_revision),
        Some(text)
    ));
    assert!(!current.matches(
        scope,
        RequestTarget::Root,
        ScopeMatch::Root,
        Some(revision),
        Some(other_text)
    ));
    Ok(())
}

#[test]
fn request_validation_and_dispatch_reject_stale_explicit_constraints() -> Result<(), ErrorCode> {
    let (req, current) = request();
    let object = current.object.ok_or(ErrorCode::Fault)?;
    let revision = current.revision.ok_or(ErrorCode::Fault)?;
    let text_revision = current.text_revision.ok_or(ErrorCode::Fault)?;
    let other = ObjectRef {
        token: object.token.checked_next().ok_or(ErrorCode::Fault)?,
        ..object
    };
    let stale_revision = RevisionRef {
        revision: revision.revision.checked_next().ok_or(ErrorCode::Fault)?,
        ..revision
    };
    let stale_text = TextRevisionRef {
        revision: text_revision
            .revision
            .checked_next()
            .ok_or(ErrorCode::Fault)?,
        ..text_revision
    };
    for policy in ALL_MATCH_POLICIES {
        let valid = RequestMeta {
            required_match: policy,
            ..req.clone()
        };
        assert_eq!(
            valid.validate(&current, tick(2), CapabilityState::Supported),
            Ok(())
        );
        for invalid in [
            RequestMeta {
                revision: Some(stale_revision),
                ..valid.clone()
            },
            RequestMeta {
                text_revision: Some(stale_text),
                ..valid.clone()
            },
            RequestMeta {
                target: RequestTarget::Object(other),
                ..valid.clone()
            },
            RequestMeta {
                text_revision: Some(TextRevisionRef {
                    object: other,
                    ..text_revision
                }),
                ..valid.clone()
            },
        ] {
            assert_eq!(
                invalid.validate(&current, tick(2), CapabilityState::Supported),
                Err(ErrorCode::Stale)
            );
            assert!(matches!(
                invalid.begin_dispatch(&current, tick(2), CapabilityState::Supported),
                Err(ErrorCode::Stale)
            ));
        }
    }
    // Rejected validation must leave the shared token pending.
    assert!(req
        .begin_dispatch(&current, tick(3), CapabilityState::Supported)
        .is_ok());
    Ok(())
}

#[test]
fn live_metadata_rejects_stale_or_unbound_revisions_under_all_policies() -> Result<(), ErrorCode> {
    let (scope, object, revision, text_revision, current) = fixture();
    let other = ObjectRef {
        token: object.token.checked_next().ok_or(ErrorCode::Fault)?,
        ..object
    };
    let meta = LiveMetadata {
        schema: LIVE_VERSION,
        source: SourceRef {
            session: scope.session,
            provider: scope.provider,
            source: SourceId::FIRST,
        },
        source_seq: SourceSequence::FIRST,
        scope,
        matching: ScopeMatch::Session,
        observed_at: tick(1),
        enqueued_at: tick(2),
        causal: None,
        target: Some(object),
        revision: Some(revision),
        text_revision: Some(text_revision),
        sensitivity: Sensitivity::Ordinary,
    };
    let stale_revision = RevisionRef {
        revision: revision.revision.checked_next().ok_or(ErrorCode::Fault)?,
        ..revision
    };
    let stale_text = TextRevisionRef {
        revision: text_revision
            .revision
            .checked_next()
            .ok_or(ErrorCode::Fault)?,
        ..text_revision
    };
    for policy in ALL_MATCH_POLICIES {
        let valid = LiveMetadata {
            matching: policy,
            ..meta
        };
        assert_eq!(valid.validate(&current), Ok(()));
        for invalid in [
            LiveMetadata {
                revision: Some(stale_revision),
                ..valid
            },
            LiveMetadata {
                text_revision: Some(stale_text),
                ..valid
            },
            LiveMetadata {
                target: None,
                ..valid
            },
            LiveMetadata {
                target: Some(other),
                ..valid
            },
            LiveMetadata {
                text_revision: Some(TextRevisionRef {
                    object: other,
                    ..text_revision
                }),
                ..valid
            },
        ] {
            assert_eq!(
                invalid.validate(&current),
                Err(ErrorCode::Stale),
                "{policy:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn continuation_cannot_drop_or_weaken_revision_anchor_at_dispatch() -> Result<(), ErrorCode> {
    let (req, current) = request();
    let revision = current.revision.ok_or(ErrorCode::Fault)?;
    let text_revision = current.text_revision.ok_or(ErrorCode::Fault)?;
    let other = ObjectRef {
        token: revision
            .object
            .token
            .checked_next()
            .ok_or(ErrorCode::Fault)?,
        ..revision.object
    };
    let stale_text = TextRevisionRef {
        revision: text_revision
            .revision
            .checked_next()
            .ok_or(ErrorCode::Fault)?,
        ..text_revision
    };
    for target in [req.target, RequestTarget::Root] {
        let initial = RequestMeta {
            target,
            required_match: ScopeMatch::Window,
            capability: Capability::Relations,
            revision: None,
            cancellation: CancellationToken::new(),
            ..req.clone()
        };
        let remaining = Budget {
            max_items: 5,
            max_bytes: 100,
            max_depth: 2,
        };
        let c = Continuation::new(&initial, ContinuationId::FIRST, revision, remaining)?;
        let permit = initial.begin_dispatch(&current, tick(2), CapabilityState::Supported)?;
        assert!(matches!(
            permit.complete_query(
                &current,
                tick(3),
                Usage {
                    items: 1,
                    bytes: 1,
                    depth: 1
                },
                QueryResult::Partial {
                    facts: (),
                    revision,
                    continuation: c.clone()
                }
            ),
            QueryResult::Partial { .. }
        ));
        let next = RequestMeta {
            id: initial.id.checked_next().ok_or(ErrorCode::Fault)?,
            revision: Some(revision),
            budget: remaining,
            cancellation: CancellationToken::new(),
            ..initial.clone()
        };
        assert_eq!(
            c.resume(&next, &current, tick(4)),
            Ok(ContinuationId::FIRST)
        );
        for invalid in [
            RequestMeta {
                revision: None,
                ..next.clone()
            },
            RequestMeta {
                text_revision: None,
                ..next.clone()
            },
            RequestMeta {
                text_revision: Some(stale_text),
                ..next.clone()
            },
            RequestMeta {
                required_match: ScopeMatch::Session,
                ..next.clone()
            },
            RequestMeta {
                target: RequestTarget::Object(other),
                ..next.clone()
            },
        ] {
            assert_eq!(c.resume(&invalid, &current, tick(4)), Err(ErrorCode::Stale));
        }
        let stale = ScopeState {
            text_revision: Some(stale_text),
            ..current
        };
        assert_eq!(c.resume(&next, &stale, tick(4)), Err(ErrorCode::Stale));
        assert_eq!(
            next.validate(&stale, tick(4), CapabilityState::Supported),
            Err(ErrorCode::Stale)
        );
        let stale = ScopeState {
            revision: Some(RevisionRef {
                revision: revision.revision.checked_next().ok_or(ErrorCode::Fault)?,
                ..revision
            }),
            ..current
        };
        assert_eq!(c.resume(&next, &stale, tick(4)), Err(ErrorCode::Stale));
        assert_eq!(
            next.validate(&stale, tick(4), CapabilityState::Supported),
            Err(ErrorCode::Stale)
        );
        let contradictory = RequestMeta {
            text_revision: Some(TextRevisionRef {
                object: other,
                ..text_revision
            }),
            ..initial.clone()
        };
        assert!(matches!(
            Continuation::new(&contradictory, ContinuationId::FIRST, revision, remaining),
            Err(ErrorCode::Stale)
        ));
    }
    Ok(())
}

#[test]
fn weak_policy_query_completion_still_fences_both_explicit_revisions() -> Result<(), ErrorCode> {
    for object_changes in [true, false] {
        let (mut req, current) = request();
        req.required_match = ScopeMatch::Window;
        let permit = req.begin_dispatch(&current, tick(2), CapabilityState::Supported)?;
        let mut changed = current;
        if object_changes {
            let rev = current.revision.ok_or(ErrorCode::Fault)?;
            changed.revision = Some(RevisionRef {
                revision: rev.revision.checked_next().ok_or(ErrorCode::Fault)?,
                ..rev
            });
        } else {
            let rev = current.text_revision.ok_or(ErrorCode::Fault)?;
            changed.text_revision = Some(TextRevisionRef {
                revision: rev.revision.checked_next().ok_or(ErrorCode::Fault)?,
                ..rev
            });
        }
        let result = permit.complete_query(
            &changed,
            tick(3),
            Usage {
                items: 1,
                bytes: 1,
                depth: 1,
            },
            QueryResult::Complete {
                facts: (),
                revision: changed.revision,
            },
        );
        assert!(matches!(
            result,
            QueryResult::Error {
                code: ErrorCode::Stale
            }
        ));
    }
    Ok(())
}

#[test]
fn revision_sensitive_actions_require_minimum_evidence_before_dispatch() -> Result<(), ErrorCode> {
    let (req, current) = request();
    let req = RequestMeta {
        required_match: ScopeMatch::Window,
        ..req
    };
    for (capability, revision, text_revision) in [
        (Capability::Edit, None, None),
        (Capability::Edit, req.revision, None),
        (Capability::Select, None, None),
    ] {
        let invalid = RequestMeta {
            capability,
            revision,
            text_revision,
            ..req.clone()
        };
        assert!(matches!(
            invalid.begin_action(
                &current,
                tick(2),
                CapabilityState::Supported,
                Permission::Granted,
                Sensitivity::Ordinary,
                ActionAuthorization::Ordinary
            ),
            Err(ErrorCode::Stale)
        ));
    }
    for (capability, revision, text_revision) in [
        (Capability::Edit, None, req.text_revision),
        (Capability::Select, req.revision, None),
        (Capability::Select, None, req.text_revision),
        (Capability::Activate, None, None),
    ] {
        let valid = RequestMeta {
            capability,
            revision,
            text_revision,
            cancellation: CancellationToken::new(),
            ..req.clone()
        };
        assert!(valid
            .begin_action(
                &current,
                tick(2),
                CapabilityState::Supported,
                Permission::Granted,
                Sensitivity::Ordinary,
                ActionAuthorization::Ordinary
            )
            .is_ok());
    }
    Ok(())
}

#[test]
fn action_effect_cannot_omit_supplied_revisions_but_may_advance_them() -> Result<(), ErrorCode> {
    for (omit_object, omit_text) in [(true, false), (false, true), (false, false)] {
        let (mut req, current) = request();
        req.required_match = ScopeMatch::Window;
        req.capability = Capability::Edit;
        let dispatch = req.begin_action(
            &current,
            tick(2),
            CapabilityState::Supported,
            Permission::Granted,
            Sensitivity::Ordinary,
            ActionAuthorization::Ordinary,
        )?;
        let revision = current.revision.ok_or(ErrorCode::Fault)?;
        let text = current.text_revision.ok_or(ErrorCode::Fault)?;
        let advanced = ScopeState {
            revision: Some(RevisionRef {
                revision: revision.revision.checked_next().ok_or(ErrorCode::Fault)?,
                ..revision
            }),
            text_revision: Some(TextRevisionRef {
                revision: text.revision.checked_next().ok_or(ErrorCode::Fault)?,
                ..text
            }),
            ..current
        };
        let evidence = EffectEvidence {
            request: req.id,
            target: revision.object,
            observed_at: tick(3),
            revision: if omit_object { None } else { advanced.revision },
            text_revision: if omit_text {
                None
            } else {
                advanced.text_revision
            },
        };
        let outcome = dispatch.finish(&advanced, tick(4), Some(evidence));
        if omit_object || omit_text {
            assert_eq!(
                outcome,
                ActionOutcome::OutcomeUnknown(ErrorCode::OutcomeUnknown)
            );
        } else {
            assert_eq!(outcome, ActionOutcome::Observed(evidence));
        }
    }
    Ok(())
}

#[test]
fn document_fragment_lossless_numeric_coverage() -> Result<(), ErrorCode> {
    let (scope, object, root, _, state) = fixture();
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
    key.validate(&state, Sensitivity::Ordinary)?;
    assert_eq!(
        key.validate(&state, Sensitivity::Sensitive),
        Err(ErrorCode::Protected)
    );
    let changed = ScopeState {
        scope: Scope {
            document: DocumentGeneration::FIRST.checked_next(),
            ..scope
        },
        ..state
    };
    assert_eq!(
        key.validate(&changed, Sensitivity::Ordinary),
        Err(ErrorCode::Stale)
    );
    // More than a page: split a combining sequence and preserve an astral scalar.
    let input = "e\u{301}😀 ".repeat(160_000);
    assert!(input.len() > DOCUMENT_PAGE_BYTES);
    for unit in [
        OffsetUnit::Utf8Byte,
        OffsetUnit::Utf16,
        OffsetUnit::UnicodeScalar,
    ] {
        let mut coverage = DocumentFragmentCoverage::new(
            key,
            object,
            DocumentTextField::Text,
            FragmentCoordinate::Numeric {
                unit,
                start: 0,
                end: 0,
            },
        )?;
        let mut rest = input.as_str();
        let mut native = 0;
        let mut actual = String::new(); // test reference only; not a production accumulator
        while !rest.is_empty() {
            let text = document_fragment_prefix(rest, 4093)?;
            let end = native + document_fragment_units(text, unit)?;
            let fragment = DocumentTextFragment {
                key,
                object,
                field: DocumentTextField::Text,
                utf8_start: coverage.utf8_end(),
                coordinate: FragmentCoordinate::Numeric {
                    unit,
                    start: native,
                    end,
                },
                text,
                last: text.len() == rest.len(),
            };
            coverage.accept(&fragment, false)?;
            assert_eq!(
                coverage.accept(&fragment, false),
                Err(ErrorCode::InvalidBoundary)
            );
            actual.push_str(text);
            rest = rest.get(text.len()..).ok_or(ErrorCode::InvalidBoundary)?;
            native = end;
        }
        assert!(coverage.is_complete());
        assert_eq!(actual, input);
    }
    assert_eq!(
        document_fragment_prefix("😀", 3),
        Err(ErrorCode::InvalidBudget)
    );
    assert_eq!(document_fragment_prefix("e\u{301}", 1)?, "e");
    Ok(())
}

#[test]
fn document_page_credit_and_sequence_are_independent_of_completion() -> Result<(), ErrorCode> {
    let (scope, _, root, _, _) = fixture();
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
    assert!(DocumentPageAllowance::new(1001, 1).is_err());
    assert!(DocumentPageAllowance::new(1, DOCUMENT_PAGE_BYTES + 1).is_err());
    let allowance = DocumentPageAllowance::new(0, 1024)?;
    assert!(allowance.accepts(0, 1024));
    assert!(!allowance.accepts(0, 1025));
    assert!(!allowance.accepts(1, 0));
    let token = DocumentContinuation {
        key,
        id: ContinuationId::FIRST,
        native_range: Some(ProviderRangeToken::FIRST),
    };
    let first = DocumentPageHeader {
        key,
        sequence: Sequence::FIRST,
        requested: None,
        next: Some(token),
    };
    let second = DocumentPageHeader {
        key,
        sequence: Sequence::FIRST.checked_next().ok_or(ErrorCode::Fault)?,
        requested: Some(token),
        next: None,
    };
    let mut order = DocumentPageOrder::new(key);
    assert_eq!(
        order.validate(&second),
        Err(DocumentAdmissionError::InvalidChunk)
    );
    // Validation without acceptance models exhausted credit: retry is safe.
    assert_eq!(order.validate(&first), Ok(()));
    assert_eq!(order.validate(&first), Ok(()));
    assert_eq!(order.accepted(&first), Ok(()));
    assert!(!order.declared_end());
    assert_eq!(
        order.accepted(&first),
        Err(DocumentAdmissionError::InvalidChunk)
    );
    let wrong = DocumentPageHeader {
        key: DocumentTransferKey {
            transfer: RequestId::FIRST.checked_next().ok_or(ErrorCode::Fault)?,
            ..key
        },
        ..second
    };
    assert_eq!(order.accepted(&wrong), Err(DocumentAdmissionError::Stale));
    assert_eq!(order.accepted(&second), Ok(()));
    assert!(order.declared_end());
    assert_eq!(
        order.accepted(&second),
        Err(DocumentAdmissionError::InvalidChunk)
    );
    Ok(())
}

#[test]
fn document_structure_100001_nodes_and_large_logical_extent() -> Result<(), ErrorCode> {
    let (scope, root_object, root, _, _) = fixture();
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
    let begin = DocumentBegin {
        key,
        snapshot: DocumentSnapshot::Full,
        known_nodes: Some(100_001),
    };
    let mut storage = [DocumentCoverageFrame::default(); 4];
    let mut coverage = DocumentCoverageVerifier::new(begin, &mut storage)?;
    let absent = DocumentFieldDeclarations {
        name: DocumentFieldPresence::Absent,
        text: DocumentFieldPresence::Absent,
        value: DocumentFieldPresence::Absent,
    };
    coverage.enter(DocumentNodeEnter {
        position: DocumentNodePosition {
            object: root_object,
            parent: None,
            ordinal: 0,
        },
        occurrence: 0,
        parent_occurrence: None,
        known_children: Some(100_000),
        fields: absent,
    })?;
    assert_eq!(coverage.proof(), Err(ErrorCode::Partial));
    let mut token = root_object.token;
    // Logical payload >32 MiB, generated one bounded text field at a time.
    let text = "e\u{301}😀 ".repeat(50);
    let expected_bytes = u64::try_from(text.len()).map_err(|_| ErrorCode::Fault)? * 100_000;
    assert!(expected_bytes > DOCUMENT_CACHE_BYTES as u64);
    for ordinal in 0..100_000u64 {
        token = token.checked_next().ok_or(ErrorCode::Fault)?;
        let object = ObjectRef {
            token,
            ..root_object
        };
        let node = DocumentNodeEnter {
            position: DocumentNodePosition {
                object,
                parent: Some(root_object),
                ordinal,
            },
            occurrence: ordinal + 1,
            parent_occurrence: Some(0),
            known_children: Some(0),
            fields: DocumentFieldDeclarations {
                text: DocumentFieldPresence::Present,
                ..absent
            },
        };
        if ordinal == 0 {
            let gap = DocumentNodeEnter {
                occurrence: 2,
                ..node
            };
            assert_eq!(coverage.enter(gap), Err(ErrorCode::InvalidBoundary));
        }
        coverage.enter(node)?;
        assert_eq!(coverage.enter(node), Err(ErrorCode::InvalidBoundary));
        assert_eq!(
            coverage.leave(object, ordinal + 1),
            Err(ErrorCode::InvalidBoundary)
        );
        let end = document_fragment_units(&text, OffsetUnit::UnicodeScalar)?;
        coverage.fragment(
            &DocumentTextFragment {
                key,
                object,
                field: DocumentTextField::Text,
                utf8_start: 0,
                coordinate: FragmentCoordinate::Numeric {
                    unit: OffsetUnit::UnicodeScalar,
                    start: 0,
                    end,
                },
                text: &text,
                last: true,
            },
            false,
        )?;
        coverage.leave(object, ordinal + 1)?;
    }
    coverage.leave(root_object, 0)?;
    let proof = coverage.proof()?;
    assert_eq!(proof.key(), key);
    assert_eq!(proof.nodes(), 100_001);
    assert_eq!(proof.utf8_bytes(), expected_bytes);
    assert!(coverage
        .enter(DocumentNodeEnter {
            position: DocumentNodePosition {
                object: root_object,
                parent: None,
                ordinal: 0
            },
            occurrence: 100_001,
            parent_occurrence: None,
            known_children: Some(0),
            fields: absent,
        })
        .is_err());
    Ok(())
}

#[test]
fn document_structure_deep_iterative_and_explicit_depth_exhaustion() -> Result<(), ErrorCode> {
    let (scope, root_object, root, _, _) = fixture();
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
    let begin = DocumentBegin {
        key,
        snapshot: DocumentSnapshot::Full,
        known_nodes: Some(512),
    };
    let absent = DocumentFieldDeclarations {
        name: DocumentFieldPresence::Absent,
        text: DocumentFieldPresence::Absent,
        value: DocumentFieldPresence::Absent,
    };
    let mut frames = vec![DocumentCoverageFrame::default(); 512]; // fixture budget, not a provider allocation
    let mut coverage = DocumentCoverageVerifier::new(begin, &mut frames)?;
    let mut objects = Vec::new();
    let mut token = root_object.token;
    for occurrence in 0..512u64 {
        if occurrence != 0 {
            token = token.checked_next().ok_or(ErrorCode::Fault)?;
        }
        let object = ObjectRef {
            token,
            ..root_object
        };
        coverage.enter(DocumentNodeEnter {
            position: DocumentNodePosition {
                object,
                parent: objects.last().copied(),
                ordinal: 0,
            },
            occurrence,
            parent_occurrence: occurrence.checked_sub(1),
            known_children: Some(u64::from(occurrence != 511)),
            fields: absent,
        })?;
        objects.push(object);
    }
    let last = objects.last().copied().ok_or(ErrorCode::Fault)?;
    assert_eq!(
        coverage.enter(DocumentNodeEnter {
            position: DocumentNodePosition {
                object: last,
                parent: Some(last),
                ordinal: 0
            },
            occurrence: 512,
            parent_occurrence: Some(511),
            known_children: Some(0),
            fields: absent,
        }),
        Err(ErrorCode::InvalidBudget)
    );
    assert_eq!(coverage.proof(), Err(ErrorCode::Partial));
    for (occurrence, object) in objects.into_iter().enumerate().rev() {
        coverage.leave(
            object,
            u64::try_from(occurrence).map_err(|_| ErrorCode::Fault)?,
        )?;
    }
    assert_eq!(coverage.proof()?.nodes(), 512);
    Ok(())
}
