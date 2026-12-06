//! Owner-side typed scalar acquisition. The explicit fixture adapter
//! requires independent original object revision and native observer evidence.
//! This module never admits input, chooses a new target or routes output.
use crate::focus_scope::FocusScope;
use crate::typed_focus::{allowed, invalidation};
use okur_core::semantic_contract::{
    Budget, CancellationToken, Capability, CapabilityState, DispatchPermit, ErrorCode, Fact,
    Permission, ProviderFact, ProviderKind, QueryResult, RequestId, RequestMeta, RequestTarget,
    ScopeMatch, ScopeState, Sensitivity, SourceRef, Usage,
};
use okur_runtime::events::{LiveContext, ProviderHealth};
use okur_runtime::native_requests::{
    CommandQueryFacts, MeasuredQueryFacts, NativeOperation, NativeOwner, PendingCommandRequest,
    RequestTerminal,
};
use okur_runtime::EventSink;
use std::time::Duration;
use xa11y_macos::ReaderSession;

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
    /// Owner-local stop/cancellation predicate. This is a negative gate,
    /// never an independent grant of provider or command authority.
    pub owner_allowed: &'a dyn Fn() -> bool,
    /// Independently established original native object/revision witness.
    /// Required for object-scoped command queries; never inferred from
    /// matching role/name, focus, or request metadata.
    pub revision_current: Option<&'a dyn Fn() -> bool>,
    /// Original negative-only structural receipt; captured before command
    /// admission, never synthesized from a pending request. Its owner stamp
    /// also retires on a successor observation with identical native IDs.
    pub observation: Option<&'a xa11y_macos::ReaderObservationReceipt>,
    /// Additional native notification evidence, not a positive revision.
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
        let valid = (self.owner_allowed)()
            && allowed(self.pid)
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
                self.observation,
                self.notice_fence,
            ) {
                (None, None, None, None, None) => true,
                (Some(object), Some(revision), Some(witness), Some(observation), Some(fence)) => {
                    let structure = observation.structure();
                    revision.object == object
                        && structure.application_pid == self.pid
                        && structure.anchor == self.anchor
                        && self.session.observation_unrevoked(observation)
                        && fence.is_unrevoked_for(self.session, self.anchor)
                        && witness()
                        && fence.is_unrevoked_for(self.session, self.anchor)
                        && self.session.observation_unrevoked(observation)
                }
                _ => false,
            }
            && (self.owner_allowed)();
        if let Some(observation) = self.observation.filter(|_| !valid) {
            self.session.retire_observation(observation);
        }
        valid
    }

    // Local original-scope, permission, shared lease and independent
    // revision checks. No repeated AX structural IPC before dispatch.
    // The actual scalar acquisition independently verifies the original
    // native target before and after reading it.
    fn authority_current(&self) -> bool {
        let structural = ScopeState {
            object: None,
            revision: None,
            text_revision: None,
            ..self.context.resolved
        };
        let valid =
            self.policy_current() && self.scopes.matches_original(self.anchor.into(), structural);
        if let Some(observation) = self.observation.filter(|_| !valid) {
            self.session.retire_observation(observation);
        }
        valid
    }

    // Independent final acceptance fence. Keep the original owner/receipt
    // and positive native revalidation before handing a fact to the broker.
    fn current(&self) -> bool {
        let valid = self.authority_current()
            && match self.observation {
                Some(observation) => self
                    .session
                    .revalidate_observation(observation, || self.policy_current()),
                None => {
                    self.session.verified_anchor(
                        self.anchor.focus_generation,
                        self.anchor.window_generation,
                    ) == Some(self.anchor)
                }
            }
            && self.policy_current();
        if let Some(observation) = self.observation.filter(|_| !valid) {
            self.session.retire_observation(observation);
        }
        valid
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
        {
            return Err(ErrorCode::Stale);
        }
        if !self.authority_current() {
            self.sink.invalidate_live(invalidation());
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
        if !permit.result_is_current(&self.context.resolved, broker.now())
            || !self.authority_current()
        {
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

    pub(crate) fn run(
        &self,
        next: &mut RequestId,
        expected: xa11y_core::Role,
    ) -> Result<(), ErrorCode> {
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
