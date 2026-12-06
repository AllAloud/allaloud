//! Passive, fixture-qualified C1 ingress. No legacy actions, input suppression,
//! document/text authority, or W2 output claims. The real AX owner publishes
//! structural context first, then reacquires before capturing an envelope.
use crate::focus_scope::FocusScope;
use okur_core::event::{AccessibilityEvent, FocusEvent};
use okur_core::semantic_contract::{
    Admission, Budget, CancellationToken, Capability, CapabilityState, DispatchPermit, ErrorCode,
    Fact, LiveMetadata, Permission, ProviderFact, ProviderInstanceId, ProviderKind, QueryResult,
    RequestId, RequestMeta, RequestTarget, ScopeMatch, ScopeState, Sensitivity, SessionId,
    SourceRef, SourceSequence, Usage, LIVE_VERSION,
};
use okur_runtime::events::{LiveContext, LiveEnvelope, LiveInvalidation, ProviderHealth};
use okur_runtime::host::{ExitReason, ExitSender};
use okur_runtime::native_requests::{
    CommandQueryFacts, MeasuredQueryFacts, NativeOperation, NativeOwner, PendingCommandRequest,
    RequestTerminal,
};
use okur_runtime::{EventSink, EventSource, RuntimeError};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Mutex,
};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use xa11y_macos::ReaderSession;

static NEXT_SESSION: Mutex<Option<SessionId>> = Mutex::new(Some(SessionId::FIRST));

pub struct TypedFixtureEvents {
    pid: i32,
    active: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    exit: ExitSender,
}

impl TypedFixtureEvents {
    pub fn new(pid: i32, exit: ExitSender) -> Self {
        Self {
            pid,
            active: Arc::new(AtomicBool::new(false)),
            worker: None,
            exit,
        }
    }
}

fn allowed(pid: i32) -> bool {
    xa11y_macos::reader_accessibility_trusted()
        && !crate::secure_input_active()
        && crate::lab_fixture_allowed(pid)
        && crate::lab_fixture_frontmost(pid)
}

fn invalidation() -> LiveInvalidation {
    if !xa11y_macos::reader_accessibility_trusted() {
        LiveInvalidation::PermissionLost
    } else if crate::secure_input_active() {
        LiveInvalidation::ProtectedFocus
    } else {
        LiveInvalidation::UnknownFocus
    }
}

/// Exercise the actual shared request reservation and dispatch fence on
/// the registered owner, without arming input or authorizing commands.
/// Synthetic fixture only; these results are never routed to output.
pub struct FixtureScalarService<'a> {
    pub sink: &'a EventSink,
    pub owner: &'a NativeOwner,
    pub session: &'a ReaderSession,
    pub scopes: &'a FocusScope,
    pub pid: i32,
    pub anchor: xa11y_macos::ReaderAnchor,
    pub context: LiveContext,
    pub source: SourceRef,
    pub ticket: u64,
    /// Independently established original native object/revision witness.
    /// Required for object-scoped command queries; never inferred from
    /// matching role/name, focus, or request metadata.
    pub revision_current: Option<&'a dyn Fn() -> bool>,
    /// Original negative-only observer fence; captured before command
    /// admission, never synthesized from a pending request.
    pub notice_fence: Option<&'a xa11y_macos::ReaderNoticeFence<'a>>,
}

fn original_typed_request_matches(
    pending: &PendingCommandRequest,
    context: LiveContext,
    source: SourceRef,
    ticket: u64,
) -> bool {
    pending.typed_query
        && pending.operation == NativeOperation::Query
        && pending.command == &okur_core::command::Command::SayCurrentFocus
        && pending.original_generation == ticket
        && original_scalar_meta_matches(&pending.request, context, source)
}

fn original_scalar_meta_matches(
    request: &RequestMeta,
    context: LiveContext,
    source: SourceRef,
) -> bool {
    let resolved = context.resolved;
    let (Some(object), Some(revision)) = (resolved.object, resolved.revision) else {
        return false;
    };
    context.permission == Permission::Granted
        && context.sensitivity == Sensitivity::Ordinary
        && context.health == ProviderHealth::Healthy
        && source.session == resolved.scope.session
        && source.provider == resolved.scope.provider
        && revision.object == object
        && request.scope == resolved.scope
        && request.target == RequestTarget::Object(object)
        && request.required_match == ScopeMatch::ObjectRevision
        && request.revision == Some(revision)
        && request.text_revision.is_none()
        && matches!(request.capability, Capability::Role | Capability::Name)
}

impl FixtureScalarService<'_> {
    fn policy_current(&self) -> bool {
        allowed(self.pid)
            && self
                .source
                .provider
                .and_then(|provider| self.sink.live_lease(provider))
                .is_some_and(|lease| {
                    lease.generation == self.ticket && lease.context == self.context
                })
            && match (
                self.context.resolved.object,
                self.context.resolved.revision,
                self.revision_current,
                self.notice_fence,
            ) {
                (None, None, None, None) => true,
                (Some(object), Some(revision), Some(witness), Some(fence)) => {
                    revision.object == object
                        && fence.is_unrevoked_for(self.session, self.anchor)
                        && witness()
                        && fence.is_unrevoked_for(self.session, self.anchor)
                }
                _ => false,
            }
    }

    fn current(&self) -> bool {
        let structural = ScopeState {
            object: None,
            revision: None,
            text_revision: None,
            ..self.context.resolved
        };
        self.policy_current()
            && self.scopes.matches_original(self.anchor.into(), structural)
            && self
                .session
                .verified_anchor(self.anchor.focus_generation, self.anchor.window_generation)
                == Some(self.anchor)
            && self.policy_current()
    }

    /// Owner-side adapter for an already admitted, original object-scoped
    /// SayCurrentFocus scalar request. This does not admit a command or
    /// arm input. Only the independently witnessed synthetic fixture is
    /// supported; ordinary production AX revision evidence is still open.
    /// The passive fixture loop deliberately does not invoke this method.
    pub fn serve_pending_fixture_query(&self) -> Result<bool, ErrorCode> {
        let Some(pending) = self.owner.pending_command_request()? else {
            return Ok(false);
        };
        if self.revision_current.is_none()
            || !original_typed_request_matches(&pending, self.context, self.source, self.ticket)
            || !self.current()
        {
            return Err(ErrorCode::Stale);
        }
        self.owner.query_command(
            pending.request.id,
            self.context,
            CapabilityState::Supported,
            |permit| self.acquire(permit),
        )?;
        Ok(true)
    }

    fn request(&self, id: RequestId, capability: Capability) -> Result<RequestMeta, ErrorCode> {
        Ok(RequestMeta {
            id,
            scope: self.context.resolved.scope,
            target: RequestTarget::Window,
            required_match: ScopeMatch::Focus,
            revision: None,
            text_revision: None,
            deadline: self
                .sink
                .native_broker()
                .deadline_after(Duration::from_millis(150))
                .ok_or(ErrorCode::Fault)?,
            budget: Budget {
                max_items: 1,
                max_bytes: 4096,
                max_depth: 1,
            },
            cancellation: CancellationToken::new(),
            capability,
        })
    }

    fn acquire(
        &self,
        permit: &DispatchPermit,
    ) -> (LiveContext, Usage, QueryResult<CommandQueryFacts>) {
        let broker = self.sink.native_broker();
        let capability = permit.request().capability;
        if !permit.result_is_current(&self.context.resolved, broker.now()) || !self.current() {
            return (
                self.context,
                Usage {
                    items: 0,
                    bytes: 0,
                    depth: 0,
                },
                QueryResult::Error {
                    code: ErrorCode::Stale,
                },
            );
        }
        let guard = || {
            self.policy_current()
                && !permit.request().cancellation.is_cancelled()
                && broker.now().before(permit.request().deadline)
        };
        let acquired = match capability {
            Capability::Role => self
                .session
                .fixture_scalar_role(self.pid, self.anchor.focus_generation, guard)
                .map(|role| {
                    CommandQueryFacts::Role(ProviderFact {
                        source: self.source,
                        provider_kind: ProviderKind::Ax,
                        capability,
                        fact: Fact::Known(okur_model::element::role(role, None)),
                    })
                }),
            Capability::Name => self
                .session
                .fixture_scalar_name(self.pid, self.anchor.focus_generation, guard)
                .map(|name| {
                    CommandQueryFacts::Name(ProviderFact {
                        source: self.source,
                        provider_kind: ProviderKind::Ax,
                        capability,
                        fact: Fact::Known(name),
                    })
                }),
            _ => Err(xa11y_macos::ReaderTextError::Unsupported),
        };
        let mut after = self.context;
        let current = self.current();
        if !current {
            after.health = ProviderHealth::Unknown;
            after.sensitivity = Sensitivity::Unknown;
            self.sink.invalidate_live(invalidation());
        }
        let rejection = if !current || permit.request().cancellation.is_cancelled() {
            Some(ErrorCode::Stale)
        } else if !broker.now().before(permit.request().deadline) {
            Some(ErrorCode::Deadline)
        } else {
            None
        };
        if let Some(code) = rejection {
            // Discard any acquired fact before returning from the native
            // owner. The broker separately enforces the original terminal.
            drop(acquired);
            return (
                after,
                Usage {
                    items: 0,
                    bytes: 0,
                    depth: 0,
                },
                QueryResult::Error { code },
            );
        }
        let (usage, result) = match acquired {
            Ok(facts) => {
                let bytes = facts.retained_bytes().and_then(|n| u32::try_from(n).ok());
                match bytes {
                    Some(bytes) => (
                        Usage {
                            items: 1,
                            bytes,
                            depth: 1,
                        },
                        QueryResult::Complete {
                            facts,
                            revision: self.context.resolved.revision,
                        },
                    ),
                    None => (
                        Usage {
                            items: 0,
                            bytes: 0,
                            depth: 0,
                        },
                        QueryResult::Error {
                            code: ErrorCode::InvalidBudget,
                        },
                    ),
                }
            }
            Err(error) => (
                Usage {
                    items: 0,
                    bytes: 0,
                    depth: 0,
                },
                QueryResult::Error {
                    code: match error {
                        xa11y_macos::ReaderTextError::Protected => ErrorCode::Protected,
                        xa11y_macos::ReaderTextError::Stale => ErrorCode::Stale,
                        xa11y_macos::ReaderTextError::PermissionDenied => {
                            ErrorCode::PermissionDenied
                        }
                        xa11y_macos::ReaderTextError::Oversize => ErrorCode::InvalidBudget,
                        xa11y_macos::ReaderTextError::Unsupported => ErrorCode::Unsupported,
                        _ => ErrorCode::NativeFailure,
                    },
                },
            ),
        };
        (after, usage, result)
    }

    fn run(&self, next: &mut RequestId, expected: xa11y_core::Role) -> Result<(), ErrorCode> {
        let broker = self.sink.native_broker();
        let provider = self.source.provider.ok_or(ErrorCode::Stale)?;
        for capability in [Capability::Role, Capability::Name] {
            if !self.current() {
                return Err(ErrorCode::Stale);
            }
            let id = *next;
            *next = next.checked_next().ok_or(ErrorCode::Fault)?;
            let request = self.request(id, capability)?;
            broker.submit(self.ticket, request, NativeOperation::Query)?;
            if !self.current() {
                return Err(ErrorCode::Stale);
            }
            let result =
                self.owner
                    .query(id, self.context, CapabilityState::Supported, |permit| {
                        self.acquire(permit)
                    })?;
            let correct = match result {
                QueryResult::Complete {
                    facts: CommandQueryFacts::Role(fact),
                    ..
                } => {
                    capability == Capability::Role
                        && fact.fact == Fact::Known(okur_model::element::role(expected, None))
                }
                QueryResult::Complete {
                    facts: CommandQueryFacts::Name(fact),
                    ..
                } => {
                    let name = match expected {
                        xa11y_core::Role::Button => "Open sample",
                        xa11y_core::Role::CheckBox => "Enable sample",
                        _ => return Err(ErrorCode::Unsupported),
                    };
                    capability == Capability::Name && fact.fact.known().as_deref() == Some(name)
                }
                _ => false,
            };
            if !correct
                || broker.take_terminal(provider, id)? != Some(RequestTerminal::QueryComplete)
                || broker.take_terminal(provider, id) != Err(ErrorCode::Stale)
            {
                return Err(ErrorCode::Fault);
            }
        }
        // Cancellation before dispatch must prevent the actual acquisition
        // closure from running, and release its shared reservation on drain.
        let id = *next;
        *next = next.checked_next().ok_or(ErrorCode::Fault)?;
        broker.submit(
            self.ticket,
            self.request(id, Capability::Role)?,
            NativeOperation::Query,
        )?;
        broker.cancel(provider, id)?;
        let invoked = std::cell::Cell::new(false);
        let cancelled = self.owner.query::<CommandQueryFacts>(
            id,
            self.context,
            CapabilityState::Supported,
            |_| {
                invoked.set(true);
                (
                    self.context,
                    Usage {
                        items: 0,
                        bytes: 0,
                        depth: 0,
                    },
                    QueryResult::Error {
                        code: ErrorCode::Fault,
                    },
                )
            },
        );
        if !matches!(cancelled, Err(ErrorCode::Stale))
            || invoked.get()
            || broker.take_terminal(provider, id)? != Some(RequestTerminal::CancelledBeforeDispatch)
            || broker.reserved_bytes(provider)? != 0
        {
            return Err(ErrorCode::Fault);
        }
        Ok(())
    }
}

fn fixture_loop(
    sink: &EventSink,
    active: &AtomicBool,
    pid: i32,
    session: &mut ReaderSession,
    session_id: SessionId,
    exit: &ExitSender,
) -> Result<(), ErrorCode> {
    let broker = sink.native_broker();
    let admission = sink.command_admission().ok_or(ErrorCode::Unsupported)?;
    admission.disarm();
    let provider = ProviderInstanceId::FIRST;
    let mut scopes = FocusScope::new(session_id, provider);
    let source = scopes.source();
    let mut published = None;
    let mut native_owner: Option<NativeOwner> = None;
    let mut sequence = SourceSequence::FIRST;
    let mut next_request = RequestId::FIRST;
    let mut scalar_scopes = 0usize;
    let mut last_sent = None;
    let mut observed_button = false;
    let mut observed_checkbox = false;
    let mut stale_rejected = false;
    let start = Instant::now();
    let mut finished = false;
    while active.load(Ordering::Acquire) && !sink.is_closed() {
        if !allowed(pid) {
            sink.invalidate_live(invalidation());
            return Err(ErrorCode::Protected);
        }
        if start.elapsed() >= Duration::from_secs(10) && !finished {
            return Err(ErrorCode::Deadline);
        }
        // A ticket obtained before capture; no old observation is restamped.
        let Some(ticket) = sink.live_generation() else {
            session.wait(Duration::from_millis(10));
            continue;
        };
        let observed_at = broker.now();
        let Some(sample) = session.snapshot_for_pid_guarded(pid, || allowed(pid)) else {
            sink.invalidate_live(invalidation());
            return Err(ErrorCode::Stale);
        };
        // This is deliberately scoped to the independent synthetic fixture's
        // ordinary button/checkbox scenario. No generic app sensitivity guess.
        if sample.password || !allowed(pid) {
            sink.invalidate_live(invalidation());
            return Err(ErrorCode::Protected);
        }
        if !matches!(
            sample.element.role,
            xa11y_core::Role::Button | xa11y_core::Role::CheckBox
        ) {
            sink.invalidate_live(LiveInvalidation::UnknownFocus);
            return Err(ErrorCode::Unsupported);
        }
        let anchor = session
            .verified_anchor(sample.focus_generation, sample.window_generation)
            .ok_or(ErrorCode::Stale)?;
        if !allowed(pid) {
            sink.invalidate_live(invalidation());
            return Err(ErrorCode::Protected);
        }
        let resolved = match scopes.observe_owned(anchor.into()) {
            Ok(resolved) => resolved,
            Err(error) => {
                admission.disarm();
                sink.invalidate_live(LiveInvalidation::ProviderRetired);
                return Err(error);
            }
        };
        let context = LiveContext {
            resolved,
            permission: Permission::Granted,
            sensitivity: Sensitivity::Ordinary,
            editable: Fact::Unknown,
            health: ProviderHealth::Healthy,
        };
        if published != Some(context) {
            admission.disarm();
            let result = if published.is_none() {
                sink.publish_live_contexts(ticket, &[context])
            } else {
                // No output modality or action port is enabled in this
                // qualification route. W2 fencing is still required for live use.
                admission.resynchronize_foreground(ticket, &[context])
            };
            let generation = match result {
                Ok(generation) => generation,
                Err(ErrorCode::Busy) if published.is_some() => {
                    session.wait(Duration::from_millis(10));
                    continue;
                }
                Err(error) => return Err(error),
            };
            sink.register_live_source(generation, source)?;
            if native_owner.is_none() {
                native_owner = Some(broker.register_owner(provider)?);
            }
            published = Some(context);
            // The capture above only prepared context. The next loop obtains
            // the new original ticket and independently acquires its payload.
            continue;
        }
        if sink.publish_live_contexts(ticket, &[context])? != ticket {
            return Err(ErrorCode::Stale);
        }
        let role = sample.element.role;
        if last_sent != Some((resolved, role)) {
            let mut focus = FocusEvent::new(okur_model::element::focus_event(&sample.element).role);
            // Only the fixture role/name observation is in this route.
            focus.name = sample.element.name.filter(|name| name.len() <= 1024);
            let metadata = LiveMetadata {
                schema: LIVE_VERSION,
                source,
                source_seq: sequence,
                scope: resolved.scope,
                matching: ScopeMatch::Focus,
                observed_at,
                enqueued_at: broker.now(),
                causal: None,
                target: None,
                revision: None,
                text_revision: None,
                sensitivity: Sensitivity::Ordinary,
            };
            let event = AccessibilityEvent::Focus(focus);
            let envelope = LiveEnvelope::new(ticket, metadata, event.clone())?;
            if !matches!(
                sink.send_live(envelope, &resolved, None),
                Admission::Accepted(_)
            ) {
                return Err(ErrorCode::Stale);
            }
            // Explicit fixture-only duplicate replay of the exact same
            // captured observation: verify source high-water rejection.
            let duplicate = LiveEnvelope::new(ticket, metadata, event)?;
            if sink.send_live(duplicate, &resolved, None) != Admission::Stale {
                return Err(ErrorCode::Fault);
            }
            stale_rejected = true;
            let owner = native_owner.as_ref().ok_or(ErrorCode::ProviderLost)?;
            FixtureScalarService {
                sink,
                owner,
                session,
                scopes: &scopes,
                pid,
                anchor,
                context,
                source,
                ticket,
                revision_current: None,
                notice_fence: None,
            }
            .run(&mut next_request, role)?;
            scalar_scopes += 1;
            sequence = sequence.checked_next().ok_or(ErrorCode::Fault)?;
            last_sent = Some((resolved, role));
            observed_button |= role == xa11y_core::Role::Button;
            observed_checkbox |= role == xa11y_core::Role::CheckBox;
        }
        // No shared request is expected in passive mode. Never dispatch
        // unexpected commands through a compatibility action queue.
        if let Some(owner) = &native_owner {
            match owner.pending_command_request() {
                Ok(None) | Err(ErrorCode::Busy) => {}
                Ok(Some(_)) => return Err(ErrorCode::Fault),
                Err(error) => return Err(error),
            }
        }
        if !finished && observed_button && observed_checkbox && stale_rejected {
            if scalar_scopes != 2 {
                return Err(ErrorCode::Fault);
            }
            println!(
                r#"{{"event":"typed_fixture_scalar_queries","passed":true,"scopes":{scalar_scopes},"queries":4,"cancelled_before_dispatch":2,"reservations_drained":true}}"#
            );
            println!(
                r#"{{"event":"typed_fixture_ingress","passed":true,"roles":2,"duplicate_rejected":true,"native_owner":true,"speech_disabled":true}}"#
            );
            finished = true;
            exit.send(ExitReason::Interrupted);
            // Keep the owner alive until the host retires C1 and stops us.
        }
        session.wait(Duration::from_millis(40));
    }
    scopes.retire();
    Ok(())
}

impl EventSource for TypedFixtureEvents {
    fn start(&mut self, sink: EventSink) -> Result<(), RuntimeError> {
        self.stop()?;
        if !crate::lab_fixture_allowed(self.pid) {
            return Err(RuntimeError::EventSource(
                "Typed fixture target not authorized".into(),
            ));
        }
        let session_id = {
            let mut next = NEXT_SESSION
                .lock()
                .map_err(|_| RuntimeError::EventSource("AX session ID unavailable".into()))?;
            let current =
                next.ok_or_else(|| RuntimeError::EventSource("AX session IDs exhausted".into()))?;
            *next = current.checked_next();
            current
        };
        self.active = Arc::new(AtomicBool::new(true));
        let active = self.active.clone();
        let pid = self.pid;
        let exit = self.exit.clone();
        let (ready, result) = mpsc::sync_channel(1);
        self.worker = Some(std::thread::spawn(move || {
            let Ok(mut session) = ReaderSession::new() else {
                let _ = ready.send(false);
                active.store(false, Ordering::Release);
                return;
            };
            let _ = ready.send(true);
            let result = fixture_loop(&sink, &active, pid, &mut session, session_id, &exit);
            if result.is_err() && !sink.is_closed() {
                sink.fault("typed AX fixture ingress failed");
            }
            active.store(false, Ordering::Release);
        }));
        if result.recv_timeout(Duration::from_secs(2)) != Ok(true) {
            self.stop()?;
            return Err(RuntimeError::EventSource(
                "Typed AX fixture initialization failed".into(),
            ));
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<(), RuntimeError> {
        self.active.store(false, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let deadline = Instant::now() + Duration::from_millis(400);
            while !worker.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            if !worker.is_finished() {
                self.worker = Some(worker);
                return Err(RuntimeError::EventSource(
                    "Typed AX owner removal unconfirmed".into(),
                ));
            }
            if worker.join().is_err() {
                return Err(RuntimeError::EventSource("Typed AX owner failed".into()));
            }
        }
        Ok(())
    }

    fn is_active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
}

impl Drop for TypedFixtureEvents {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(test)]
mod original_request_tests {
    use super::*;
    use okur_core::semantic_contract::*;

    #[test]
    fn typed_scalar_requires_exact_original_object_revision_and_ordinary_authority(
    ) -> Result<(), ErrorCode> {
        let scope = Scope {
            session: SessionId::FIRST,
            provider: Some(ProviderInstanceId::FIRST),
            process: Some(ProcessIncarnation::FIRST),
            window: Some(WindowIncarnation::FIRST),
            focus: Some(FocusGeneration::FIRST),
            root: None,
            document: None,
        };
        let object = ObjectRef {
            scope: ObjectScope {
                session: scope.session,
                provider: ProviderInstanceId::FIRST,
                process: ProcessIncarnation::FIRST,
                window: WindowIncarnation::FIRST,
                root: None,
                generation: ObjectGeneration::FIRST,
            },
            token: ObjectToken::FIRST,
        };
        let revision = RevisionRef {
            object,
            revision: Revision::FIRST,
        };
        let context = LiveContext {
            resolved: ScopeState {
                scope,
                object: Some(object),
                revision: Some(revision),
                text_revision: None,
            },
            permission: Permission::Granted,
            sensitivity: Sensitivity::Ordinary,
            editable: Fact::Unknown,
            health: ProviderHealth::Healthy,
        };
        let source = SourceRef {
            session: scope.session,
            provider: scope.provider,
            source: SourceId::FIRST,
        };
        let request = RequestMeta {
            id: RequestId::FIRST,
            scope,
            target: RequestTarget::Object(object),
            required_match: ScopeMatch::ObjectRevision,
            revision: Some(revision),
            text_revision: None,
            deadline: MonoInstant {
                clock: ClockId::FIRST,
                nanos: 1,
            },
            budget: Budget {
                max_items: 1,
                max_bytes: 4096,
                max_depth: 1,
            },
            cancellation: CancellationToken::new(),
            capability: Capability::Role,
        };
        assert!(original_scalar_meta_matches(&request, context, source));
        let mut changed = request.clone();
        changed.capability = Capability::Name;
        assert!(original_scalar_meta_matches(&changed, context, source));
        changed.revision = Some(RevisionRef {
            object,
            revision: revision.revision.checked_next().ok_or(ErrorCode::Fault)?,
        });
        assert!(!original_scalar_meta_matches(&changed, context, source));
        changed = request.clone();
        changed.target = RequestTarget::Window;
        assert!(!original_scalar_meta_matches(&changed, context, source));
        changed = request.clone();
        changed.capability = Capability::Text;
        assert!(!original_scalar_meta_matches(&changed, context, source));
        let mut retired = context;
        retired.sensitivity = Sensitivity::Unknown;
        assert!(!original_scalar_meta_matches(&request, retired, source));
        retired = context;
        retired.resolved.revision = None;
        assert!(!original_scalar_meta_matches(&request, retired, source));
        let foreign = SourceRef {
            provider: Some(
                ProviderInstanceId::FIRST
                    .checked_next()
                    .ok_or(ErrorCode::Fault)?,
            ),
            ..source
        };
        assert!(!original_scalar_meta_matches(&request, context, foreign));
        Ok(())
    }
}
