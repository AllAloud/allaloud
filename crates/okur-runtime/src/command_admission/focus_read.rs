//! First actual multi-request command coordinator. No alternate semantic
//! engine, result queue, unscoped action port, or output permission.
use super::*;
use crate::native_requests::{CommandQueryDelivery, CommandQueryFacts, DeliveredCommandQuery};
use okur_core::semantic_contract::*;
use std::time::Duration;

const SCALAR_BUDGET: Budget = Budget {
    max_items: 1,
    max_bytes: 4096,
    max_depth: 1,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FocusReadPoll {
    Pending,
    /// One validated fact acquired; the second request is now pending.
    Progress,
    Finished(TerminalOutcome),
}

/// Owns the original running command and at most one delivered role fact
/// while reading its name. Both facts remain charged to C1 until consumed.
/// No continuation or retry after a native terminal failure.
pub struct FocusRead {
    // Drop delivered fact before the running command, including on abandon.
    role: Option<CommandQueryDelivery>,
    work: Option<CommandWork>,
    deadline: MonoInstant,
}

pub(super) fn scalar_outcome(terminal: Option<RequestTerminal>) -> ScalarQueryOutcome {
    match terminal {
        Some(RequestTerminal::QueryComplete) => ScalarQueryOutcome::Complete,
        Some(RequestTerminal::Rejected(code)) => ScalarQueryOutcome::Rejected(code),
        Some(RequestTerminal::CancelledBeforeDispatch) => {
            ScalarQueryOutcome::CancelledBeforeDispatch
        }
        Some(RequestTerminal::OutcomeUnknown(code)) => ScalarQueryOutcome::Unknown(code),
        Some(_) => ScalarQueryOutcome::Unknown(ErrorCode::Fault),
        None => ScalarQueryOutcome::Unresolved,
    }
}

fn failure(terminal: RequestTerminal, work: &CommandWork) -> TerminalOutcome {
    match terminal {
        RequestTerminal::CancelledBeforeDispatch => work
            .stale_outcome()
            .unwrap_or(TerminalOutcome::CancelledBeforeExecution),
        RequestTerminal::Rejected(ErrorCode::Stale) => work
            .stale_outcome()
            .unwrap_or(TerminalOutcome::CancelledStale),
        RequestTerminal::Rejected(ErrorCode::Unsupported) => TerminalOutcome::Unsupported,
        RequestTerminal::Rejected(_) => TerminalOutcome::Failed,
        RequestTerminal::OutcomeUnknown(_) => TerminalOutcome::OutcomeUnknown,
        _ => TerminalOutcome::Failed,
    }
}

impl CommandWork {
    /// Route an explicit Say Current Focus in an attested native mode.
    /// The focused object and revision must be present in the ORIGINAL
    /// committed snapshot. Never infer identity from a legacy node ID.
    pub fn begin_focus_read(self) -> Result<FocusRead, ErrorCode> {
        let e = self.intent.snapshot.eligibility;
        if self.intent.command != &Command::SayCurrentFocus
            || !matches!(
                e.mode,
                ReaderMode::NativeFocus
                    | ReaderMode::Menu
                    | ReaderMode::Dialog
                    | ReaderMode::Terminal
            )
        {
            let _ = self.finish(TerminalOutcome::Unsupported);
            return Err(ErrorCode::Unsupported);
        }
        if let Some(outcome) = self.stale_outcome() {
            let _ = self.finish(outcome);
            return Err(ErrorCode::Stale);
        }
        let remaining = e
            .expires_at
            .min(e.lease.expires_at)
            .saturating_duration_since(Instant::now());
        let broker = self.admission.0.sink.native_broker();
        let deadline = broker
            .deadline_after(remaining.min(Duration::from_millis(75)))
            .ok_or(ErrorCode::Deadline)?;
        let mut route = FocusRead {
            role: None,
            work: Some(self),
            deadline,
        };
        match route.submit(0, Capability::Role) {
            Ok(()) | Err(ErrorCode::Busy) => Ok(route),
            Err(error) => {
                route.settle_error(error)?;
                Err(error)
            }
        }
    }
}

impl FocusRead {
    pub(crate) fn output_origin(&self) -> Option<CommandOutputOrigin> {
        self.work.as_ref().map(CommandWork::output_origin)
    }

    fn submit(&mut self, step: usize, capability: Capability) -> Result<(), ErrorCode> {
        let work = self.work.as_mut().ok_or(ErrorCode::Stale)?;
        if work.native.is_some() || work.stale_outcome().is_some() {
            return Err(ErrorCode::Stale);
        }
        let scope = work.intent.snapshot.eligibility.lease.context.resolved;
        let provider = scope.scope.provider.ok_or(ErrorCode::Stale)?;
        let target = scope.object.ok_or(ErrorCode::Stale)?;
        let revision = scope
            .revision
            .filter(|r| r.object == target)
            .ok_or(ErrorCode::Stale)?;
        let cancellation = CancellationToken::new();
        let meta = RequestMeta {
            id: RequestId::FIRST, // allocated atomically by the broker
            scope: scope.scope,
            target: RequestTarget::Object(target),
            required_match: ScopeMatch::ObjectRevision,
            revision: Some(revision),
            text_revision: None,
            deadline: self.deadline,
            budget: SCALAR_BUDGET,
            cancellation: cancellation.clone(),
            capability,
        };
        let origin = CommandOrigin {
            admission: WeakCommandAdmission(Arc::downgrade(&work.admission.0)),
            snapshot: work.intent.snapshot,
            command_id: work.id,
            command: work.intent.command,
            reading_generation: work.intent.reading_generation,
        };
        let broker = work.admission.0.sink.native_broker();
        work.mark_phase(RunningPhase::NativeSubmitting)
            .map_err(|_| ErrorCode::Fault)?;
        let id = broker.submit_typed_command_query(origin, meta)?;
        work.native = Some(NativeLink {
            provider,
            id,
            operation: NativeOperation::Query,
            cancellation,
            scalar_step: Some((step, capability)),
        });
        work.mark_native_link()?;
        Ok(())
    }

    fn finish(&mut self, outcome: TerminalOutcome) -> Result<FocusReadPoll, ErrorCode> {
        self.role = None;
        let work = self.work.take().ok_or(ErrorCode::Stale)?;
        work.finish(outcome).map_err(|_| ErrorCode::Fault)?;
        Ok(FocusReadPoll::Finished(outcome))
    }

    fn settle_error(&mut self, code: ErrorCode) -> Result<FocusReadPoll, ErrorCode> {
        let work = self.work.as_ref().ok_or(ErrorCode::Stale)?;
        let outcome = work.stale_outcome().unwrap_or(match code {
            ErrorCode::Unsupported => TerminalOutcome::Unsupported,
            ErrorCode::Stale => TerminalOutcome::CancelledStale,
            _ => TerminalOutcome::Failed,
        });
        self.finish(outcome)
    }

    /// Single-reducer continuation. The consumer sees borrowed, independently
    /// acquired facts only under a current C1 reduction guard. It must not
    /// perform native calls or bypass W2 output fencing. The two scalar reads
    /// do not establish the full legacy Say Focus semantics (state, value,
    /// hints, and application-specific context remain unqualified).
    pub fn poll(
        &mut self,
        consume: impl FnOnce(
            &ProviderFact<okur_core::Role>,
            &ProviderFact<String>,
        ) -> Result<(), ErrorCode>,
    ) -> Result<FocusReadPoll, ErrorCode> {
        let work = self.work.as_ref().ok_or(ErrorCode::Stale)?;
        if work.native.is_none() {
            let (index, capability) = if self.role.is_some() {
                (1, Capability::Name)
            } else {
                (0, Capability::Role)
            };
            return match self.submit(index, capability) {
                Ok(()) => Ok(FocusReadPoll::Progress),
                Err(ErrorCode::Busy) => Ok(FocusReadPoll::Pending),
                Err(code) => self.settle_error(code),
            };
        }
        let link = work.native.as_ref().ok_or(ErrorCode::Stale)?;
        let broker = work.admission.0.sink.native_broker();
        let (terminal, source, delivery) =
            match broker.take_typed_command_query(link.provider, link.id, work.id) {
                Ok(None) | Err(ErrorCode::Busy) => return Ok(FocusReadPoll::Pending),
                Ok(Some(DeliveredCommandQuery {
                    terminal,
                    source,
                    delivery,
                })) => (terminal, source, delivery),
                Err(code) => return Err(code),
            };
        let work = self.work.as_mut().ok_or(ErrorCode::Stale)?;
        let link = work.native.take().ok_or(ErrorCode::Stale)?;
        let (step, capability) = link.scalar_step.ok_or(ErrorCode::Fault)?;
        *work
            .evidence
            .scalar_queries
            .get_mut(step)
            .ok_or(ErrorCode::Fault)? = Some(ScalarQueryRecord {
            request: link.id,
            capability,
            source,
            outcome: scalar_outcome(Some(terminal)),
        });
        work.evidence.native = Some(NativeTerminalRecord {
            provider: link.provider,
            request: link.id,
            operation: NativeOperation::Query,
            terminal: Some(terminal),
        });
        if terminal != RequestTerminal::QueryComplete {
            let outcome = failure(terminal, work);
            return self.finish(outcome);
        }
        let Some(delivery) = delivery else {
            let outcome = work.stale_outcome().unwrap_or(TerminalOutcome::Failed);
            return self.finish(outcome);
        };
        if let Some(outcome) = work.stale_outcome() {
            drop(delivery);
            return self.finish(outcome);
        }
        if !broker.now().before(self.deadline) {
            drop(delivery);
            return self.finish(TerminalOutcome::Failed);
        }
        if step == 0 {
            if !matches!(
                delivery.facts(),
                Some(CommandQueryFacts::Role(ProviderFact {
                    fact: Fact::Known(_),
                    ..
                }))
            ) {
                drop(delivery);
                return self.finish(TerminalOutcome::Unsupported);
            }
            self.role = Some(delivery);
            return match self.submit(1, Capability::Name) {
                Ok(()) => Ok(FocusReadPoll::Progress),
                Err(ErrorCode::Busy) => Ok(FocusReadPoll::Pending),
                Err(code) => self.settle_error(code),
            };
        }
        let Some(role) = self.role.take() else {
            drop(delivery);
            return self.finish(TerminalOutcome::Failed);
        };
        let e = work.intent.snapshot.eligibility;
        let sink = work.admission.0.sink.clone();
        let outcome = match (role.facts(), delivery.facts()) {
            (Some(CommandQueryFacts::Role(role)), Some(CommandQueryFacts::Name(name))) => {
                if !matches!(name.fact, Fact::Known(_) | Fact::Absent) {
                    TerminalOutcome::Unsupported
                } else if let Ok(guard) =
                    sink.begin_reduction(e.lease.generation, Some(e.document_epoch))
                {
                    let mut invoked = false;
                    let result = if let Some(outcome) = work.stale_outcome() {
                        outcome
                    } else if !broker.now().before(self.deadline) {
                        TerminalOutcome::Failed
                    } else {
                        work.mark_phase(RunningPhase::SemanticExecuting)
                            .map_err(|_| ErrorCode::Fault)?;
                        invoked = true;
                        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            consume(role, name)
                        })) {
                            Ok(Ok(())) => TerminalOutcome::Completed,
                            Ok(Err(_)) => TerminalOutcome::Failed,
                            Err(_) => {
                                sink.fault("focus read semantic consumer failed");
                                TerminalOutcome::OutcomeUnknown
                            }
                        }
                    };
                    drop(guard);
                    if invoked && work.stale_outcome().is_some() {
                        // W2 owns final output fencing. If the logical
                        // transaction completed before revocation, report
                        // uncertainty without inventing another C1 fault.
                        TerminalOutcome::OutcomeUnknown
                    } else {
                        result
                    }
                } else {
                    TerminalOutcome::CancelledStale
                }
            }
            _ => TerminalOutcome::Failed,
        };
        drop(role);
        drop(delivery);
        self.finish(outcome)
    }
}
