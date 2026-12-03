//! Bounded shared request ledger. Native calls remain synchronous on the
//! registered native owner thread; the ledger never holds a lock across them.
pub use crate::event_budget::MeasuredQueryFacts;
use crate::events::{EventSink, LiveContext};
use okur_core::semantic_contract::*;
use std::{
    marker::PhantomData,
    rc::Rc,
    sync::{Arc, Mutex},
    thread::{self, ThreadId},
    time::{Duration, Instant},
};

pub const MAX_PROVIDER_REQUESTS: usize = 16;
const MAX_PROVIDER_LANES: usize = 64;
/// Reserved result capacity, not an RSS limit. Keep charges until the terminal
/// is consumed AND the native invocation has returned.
pub const MAX_PROVIDER_RESERVED_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_SESSION_RESERVED_BYTES: usize = 32 * 1024 * 1024;
const MAX_REQUEST_BUDGET: Budget = Budget {
    max_items: 8192,
    max_bytes: 4 * 1024 * 1024,
    max_depth: 128,
};

// Inline bounded evidence avoids a heap allocation per terminal outcome.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RequestTerminal {
    QueryComplete,
    QueryPartial,
    ActionObserved(EffectEvidence),
    Rejected(ErrorCode),
    CancelledBeforeDispatch,
    OutcomeUnknown(ErrorCode),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeOperation {
    Query,
    Action,
    TextAction,
}
impl NativeOperation {
    fn permits(self, meta: &RequestMeta) -> bool {
        match self {
            Self::Query => matches!(
                meta.capability,
                Capability::Role
                    | Capability::Name
                    | Capability::State
                    | Capability::Value
                    | Capability::Relations
                    | Capability::Geometry
                    | Capability::Text
                    | Capability::NativeRange
            ),
            Self::Action => {
                matches!(
                    meta.capability,
                    Capability::Focus | Capability::Activate | Capability::Select
                ) && (meta.capability != Capability::Select || meta.revision.is_some())
            }
            Self::TextAction => {
                matches!(meta.capability, Capability::Edit | Capability::Select)
                    && meta.text_revision.is_some()
            }
        }
    }
}

struct Entry {
    meta: RequestMeta,
    operation: NativeOperation,
    generation: u64,
    running: bool,
    terminal: Option<RequestTerminal>,
    consumed: bool,
}
impl Entry {
    fn reserved_bytes(&self) -> usize {
        self.meta.budget.max_bytes as usize + std::mem::size_of::<Self>()
    }
}
struct ProviderLane {
    id: ProviderInstanceId,
    owner: Option<ThreadId>,
    last_id: u64,
    entries: Vec<Entry>,
}
#[derive(Default)]
struct Ledger {
    providers: Vec<ProviderLane>,
}
impl Ledger {
    fn reserved_bytes(&self) -> usize {
        self.providers
            .iter()
            .flat_map(|lane| &lane.entries)
            .map(Entry::reserved_bytes)
            .fold(0, usize::saturating_add)
    }
    fn lane(&mut self, provider: ProviderInstanceId) -> Result<&mut ProviderLane, ErrorCode> {
        self.providers
            .iter_mut()
            .find(|lane| lane.id == provider)
            .ok_or(ErrorCode::ProviderLost)
    }
}

#[derive(Clone)]
pub(crate) struct RequestRegistry {
    ledger: Arc<Mutex<Ledger>>,
    start: Instant,
}
impl Default for RequestRegistry {
    fn default() -> Self {
        Self {
            ledger: Arc::new(Mutex::new(Ledger::default())),
            start: Instant::now(),
        }
    }
}
impl RequestRegistry {
    fn now(&self) -> MonoInstant {
        MonoInstant {
            clock: ClockId::FIRST,
            nanos: u64::try_from(self.start.elapsed().as_nanos()).unwrap_or(u64::MAX),
        }
    }
    pub(crate) fn stalled(&self) -> bool {
        let now = self.now();
        self.ledger.try_lock().is_ok_and(|ledger| {
            ledger.providers.iter().any(|lane| {
                lane.entries
                    .iter()
                    .any(|entry| entry.running && !now.before(entry.meta.deadline))
            })
        })
    }

    pub(crate) fn reconcile(&self, current: impl FnOnce() -> Result<Option<u64>, ErrorCode>) {
        // A contended ledger never delays lifecycle fault/disarm. The next
        // ledger operation also reconciles before it can dispatch or publish.
        if let Ok(mut ledger) = self.ledger.try_lock() {
            let Ok(generation) = current() else {
                return;
            };
            let now = self.now();
            for lane in &mut ledger.providers {
                for entry in &mut lane.entries {
                    if entry.terminal.is_none() {
                        let reason = if generation != Some(entry.generation) {
                            Some(ErrorCode::Stale)
                        } else if !now.before(entry.meta.deadline) {
                            Some(ErrorCode::Deadline)
                        } else if entry.meta.cancellation.is_cancelled() {
                            Some(ErrorCode::Cancelled)
                        } else {
                            None
                        };
                        if let Some(reason) = reason {
                            cancel_entry(entry, reason);
                        }
                    }
                }
            }
        }
    }
}

fn cancel_entry(entry: &mut Entry, reason: ErrorCode) {
    if entry.terminal.is_some() {
        return;
    }
    let disposition = entry.meta.cancellation.cancel();
    entry.terminal = Some(
        if disposition == CancelDisposition::InFlight
            || (entry.running && disposition == CancelDisposition::AfterCompletion)
        {
            RequestTerminal::OutcomeUnknown(reason)
        } else if reason == ErrorCode::Cancelled {
            RequestTerminal::CancelledBeforeDispatch
        } else {
            RequestTerminal::Rejected(reason)
        },
    );
}

/// A session's shared admission interface; this clock is local to this broker.
#[derive(Clone)]
pub struct NativeBroker {
    sink: EventSink,
    registry: RequestRegistry,
}
impl NativeBroker {
    pub(crate) fn new(sink: EventSink, registry: RequestRegistry) -> Self {
        Self { sink, registry }
    }
    pub fn now(&self) -> MonoInstant {
        self.registry.now()
    }
    pub fn deadline_after(&self, duration: Duration) -> Option<MonoInstant> {
        let now = self.now();
        Some(MonoInstant {
            nanos: now
                .nanos
                .checked_add(u64::try_from(duration.as_nanos()).ok()?)?,
            ..now
        })
    }
    fn reconcile(&self) {
        self.registry
            .reconcile(|| self.sink.current_live_generation());
        if self.registry.stalled() {
            self.sink.fault("native request deadline exceeded");
        }
    }
    /// Must be called by the native worker itself, at initialization, not by
    /// a command submitter impersonating the native worker. One lane/provider
    /// deliberately serializes native calls; no helper threads are spawned.
    pub fn register_owner(&self, provider: ProviderInstanceId) -> Result<NativeOwner, ErrorCode> {
        if self.sink.live_lease(provider).is_none() {
            return Err(ErrorCode::ProviderLost);
        }
        let mut ledger = self
            .registry
            .ledger
            .try_lock()
            .map_err(|_| ErrorCode::Busy)?;
        // A departed owner cannot be silently replaced within the same
        // provider incarnation. Recovery requires a fresh incarnation.
        if ledger.lane(provider).is_ok() {
            return Err(ErrorCode::Busy);
        }
        if ledger.providers.len() >= MAX_PROVIDER_LANES {
            return Err(ErrorCode::InvalidBudget);
        }
        ledger.providers.push(ProviderLane {
            id: provider,
            owner: Some(thread::current().id()),
            last_id: 0,
            entries: Vec::new(),
        });
        Ok(NativeOwner {
            broker: self.clone(),
            provider,
            thread: thread::current().id(),
            _local: PhantomData,
        })
    }
    /// Request payloads stay with the submitter/native operation; only bounded
    /// structural metadata enters the ledger. IDs increase within provider.
    pub fn submit(&self, meta: RequestMeta, operation: NativeOperation) -> Result<(), ErrorCode> {
        self.reconcile();
        let provider = meta.scope.provider.ok_or(ErrorCode::Stale)?;
        let lease = self
            .sink
            .live_lease(provider)
            .ok_or(ErrorCode::ProviderLost)?;
        if !operation.permits(&meta) {
            return Err(ErrorCode::Unsupported);
        }
        if !meta.budget.fits(MAX_REQUEST_BUDGET) {
            return Err(ErrorCode::InvalidBudget);
        }
        meta.validate(
            &lease.context.resolved,
            self.now(),
            CapabilityState::Supported,
        )?;
        if !meta
            .scope
            .matches(lease.context.resolved.scope, ScopeMatch::Focus)
        {
            return Err(ErrorCode::Stale);
        }
        let mut ledger = self
            .registry
            .ledger
            .try_lock()
            .map_err(|_| ErrorCode::Busy)?;
        let charge = (meta.budget.max_bytes as usize)
            .checked_add(std::mem::size_of::<Entry>())
            .ok_or(ErrorCode::InvalidBudget)?;
        if charge > MAX_PROVIDER_RESERVED_BYTES {
            return Err(ErrorCode::InvalidBudget);
        }
        if ledger
            .reserved_bytes()
            .checked_add(charge)
            .is_none_or(|total| total > MAX_SESSION_RESERVED_BYTES)
        {
            return Err(ErrorCode::Busy);
        }
        let lane = ledger.lane(provider)?;
        if lane.owner.is_none() {
            return Err(ErrorCode::ProviderLost);
        }
        if meta.id.get() <= lane.last_id {
            return Err(ErrorCode::Stale);
        }
        if lane.entries.len() >= MAX_PROVIDER_REQUESTS
            || lane
                .entries
                .iter()
                .map(Entry::reserved_bytes)
                .fold(0, usize::saturating_add)
                .checked_add(charge)
                .is_none_or(|total| total > MAX_PROVIDER_RESERVED_BYTES)
        {
            return Err(ErrorCode::Busy);
        }
        if !self.sink.live_is_current(Some(lease.generation)) {
            return Err(ErrorCode::Stale);
        }
        lane.last_id = meta.id.get();
        lane.entries.push(Entry {
            meta,
            operation,
            generation: lease.generation,
            running: false,
            terminal: None,
            consumed: false,
        });
        Ok(())
    }
    pub fn cancel(&self, provider: ProviderInstanceId, id: RequestId) -> Result<(), ErrorCode> {
        let mut ledger = self
            .registry
            .ledger
            .try_lock()
            .map_err(|_| ErrorCode::Busy)?;
        let entry = find(ledger.lane(provider)?, id)?;
        cancel_entry(entry, ErrorCode::Cancelled);
        Ok(())
    }
    /// Read a terminal exactly once. In-flight entries remain charged even
    /// after their cancellation/timeout outcome has been consumed.
    pub fn take_terminal(
        &self,
        provider: ProviderInstanceId,
        id: RequestId,
    ) -> Result<Option<RequestTerminal>, ErrorCode> {
        self.reconcile();
        let mut ledger = self
            .registry
            .ledger
            .try_lock()
            .map_err(|_| ErrorCode::Busy)?;
        let lane = ledger.lane(provider)?;
        let entry = find(lane, id)?;
        if entry.consumed {
            return Ok(None);
        }
        let terminal = entry.terminal;
        if terminal.is_some() {
            entry.consumed = true;
        }
        lane.entries
            .retain(|entry| entry.running || !entry.consumed);
        Ok(terminal)
    }
    pub fn reserved_bytes(&self, provider: ProviderInstanceId) -> Result<usize, ErrorCode> {
        self.reconcile();
        let mut ledger = self
            .registry
            .ledger
            .try_lock()
            .map_err(|_| ErrorCode::Busy)?;
        Ok(ledger
            .lane(provider)?
            .entries
            .iter()
            .map(Entry::reserved_bytes)
            .fold(0, usize::saturating_add))
    }

    pub fn outstanding(&self, provider: ProviderInstanceId) -> Result<usize, ErrorCode> {
        self.reconcile();
        let mut ledger = self
            .registry
            .ledger
            .try_lock()
            .map_err(|_| ErrorCode::Busy)?;
        Ok(ledger.lane(provider)?.entries.len())
    }
}
fn find(lane: &mut ProviderLane, id: RequestId) -> Result<&mut Entry, ErrorCode> {
    lane.entries
        .iter_mut()
        .find(|entry| entry.meta.id == id)
        .ok_or(ErrorCode::Stale)
}

/// !Send/!Sync, tied to the thread that registered the actual native owner.
pub struct NativeOwner {
    broker: NativeBroker,
    provider: ProviderInstanceId,
    thread: ThreadId,
    _local: PhantomData<Rc<()>>,
}
impl NativeOwner {
    fn claim(
        &self,
        id: RequestId,
        operation: NativeOperation,
        current: LiveContext,
        capability: CapabilityState,
    ) -> Result<(Running<'_>, RequestMeta), ErrorCode> {
        self.broker.reconcile();
        let lease = self
            .broker
            .sink
            .live_lease(self.provider)
            .ok_or(ErrorCode::ProviderLost)?;
        let mut ledger = self
            .broker
            .registry
            .ledger
            .try_lock()
            .map_err(|_| ErrorCode::Busy)?;
        let lane = ledger.lane(self.provider)?;
        if lane.owner != Some(self.thread) || self.thread != thread::current().id() {
            return Err(ErrorCode::PermissionDenied);
        }
        if lane.entries.iter().any(|entry| entry.running) {
            return Err(ErrorCode::Busy);
        }
        let entry = find(lane, id)?;
        if entry.operation != operation || entry.terminal.is_some() {
            return Err(ErrorCode::Stale);
        }
        let result = if current != lease.context
            || entry.generation != lease.generation
            || !self.broker.sink.live_is_current(Some(lease.generation))
        {
            Err(ErrorCode::Stale)
        } else {
            entry
                .meta
                .validate(&current.resolved, self.broker.now(), capability)
        };
        if let Err(error) = result {
            entry.terminal = Some(RequestTerminal::Rejected(error));
            return Err(error);
        }
        entry.running = true;
        Ok((
            Running {
                owner: self,
                id,
                generation: entry.generation,
            },
            entry.meta.clone(),
        ))
    }

    /// Resolve the target on this owner immediately before calling; the
    /// callback is never invoked with an unvalidated dispatch permit.
    pub fn query<T: MeasuredQueryFacts>(
        &self,
        id: RequestId,
        current: LiveContext,
        capability: CapabilityState,
        invoke: impl FnOnce(&DispatchPermit) -> (LiveContext, Usage, QueryResult<T>),
    ) -> Result<QueryResult<T>, ErrorCode> {
        let (flight, meta) = self.claim(id, NativeOperation::Query, current, capability)?;
        let permit = match self
            .broker
            .sink
            .fence_dispatch(flight.generation, current, || {
                meta.begin_dispatch(&current.resolved, self.broker.now(), capability)
            }) {
            Ok(permit) => permit,
            Err(error) => {
                flight.finish(RequestTerminal::Rejected(error));
                return Err(error);
            }
        };
        let (after, usage, result) = invoke(&permit);
        let result = match &result {
            QueryResult::Complete { facts, .. } | QueryResult::Partial { facts, .. }
                if facts.retained_bytes().is_none_or(|bytes| {
                    bytes > usage.bytes as usize || bytes > meta.budget.max_bytes as usize
                }) =>
            {
                QueryResult::Error {
                    code: ErrorCode::InvalidBudget,
                }
            }
            _ => result,
        };
        self.broker.reconcile();
        let result = if self
            .broker
            .sink
            .live_lease(self.provider)
            .is_some_and(|lease| lease.generation == flight.generation && lease.context == after)
        {
            permit.complete_query(&after.resolved, self.broker.now(), usage, result)
        } else {
            QueryResult::Error {
                code: ErrorCode::Stale,
            }
        };
        let terminal = match &result {
            QueryResult::Complete { .. } => RequestTerminal::QueryComplete,
            QueryResult::Partial { .. } => RequestTerminal::QueryPartial,
            QueryResult::Error { code } => RequestTerminal::Rejected(*code),
        };
        if flight.finish(terminal) == terminal {
            Ok(result)
        } else {
            Err(ErrorCode::Stale)
        }
    }

    pub fn action(
        &self,
        id: RequestId,
        operation: NativeOperation,
        current: LiveContext,
        capability: CapabilityState,
        authorization: ActionAuthorization,
        invoke: impl FnOnce(&ActionDispatch) -> (LiveContext, NativeReceipt, Option<EffectEvidence>),
    ) -> Result<RequestTerminal, ErrorCode> {
        if operation == NativeOperation::Query {
            return Err(ErrorCode::Unsupported);
        }
        let (flight, meta) = self.claim(id, operation, current, capability)?;
        let dispatch = match self
            .broker
            .sink
            .fence_dispatch(flight.generation, current, || {
                meta.begin_action(
                    &current.resolved,
                    self.broker.now(),
                    capability,
                    current.permission,
                    current.sensitivity,
                    authorization,
                )
            }) {
            Ok(dispatch) => dispatch,
            Err(error) => {
                flight.finish(RequestTerminal::Rejected(error));
                return Err(error);
            }
        };
        let (after, _receipt, evidence) = invoke(&dispatch);
        self.broker.reconcile();
        let outcome = if self
            .broker
            .sink
            .live_lease(self.provider)
            .is_some_and(|lease| lease.generation == flight.generation && lease.context == after)
        {
            dispatch.finish(&after.resolved, self.broker.now(), evidence)
        } else {
            ActionOutcome::OutcomeUnknown(ErrorCode::Stale)
        };
        let terminal = match outcome {
            ActionOutcome::Observed(evidence) => RequestTerminal::ActionObserved(evidence),
            ActionOutcome::OutcomeUnknown(code) => RequestTerminal::OutcomeUnknown(code),
            _ => RequestTerminal::OutcomeUnknown(ErrorCode::OutcomeUnknown),
        };
        Ok(flight.finish(terminal))
    }
}
impl Drop for NativeOwner {
    fn drop(&mut self) {
        if let Ok(mut ledger) = self.broker.registry.ledger.lock() {
            if let Ok(lane) = ledger.lane(self.provider) {
                lane.owner = None;
                for entry in &mut lane.entries {
                    cancel_entry(entry, ErrorCode::ProviderLost);
                }
            }
        }
    }
}
struct Running<'a> {
    owner: &'a NativeOwner,
    id: RequestId,
    generation: u64,
}
impl Running<'_> {
    fn finish(&self, terminal: RequestTerminal) -> RequestTerminal {
        let Ok(mut ledger) = self.owner.broker.registry.ledger.lock() else {
            return RequestTerminal::OutcomeUnknown(ErrorCode::Fault);
        };
        let Ok(lane) = ledger.lane(self.owner.provider) else {
            return RequestTerminal::OutcomeUnknown(ErrorCode::ProviderLost);
        };
        let Ok(entry) = find(lane, self.id) else {
            return RequestTerminal::OutcomeUnknown(ErrorCode::Stale);
        };
        let terminal = if entry.terminal.is_none()
            && matches!(
                terminal,
                RequestTerminal::QueryComplete
                    | RequestTerminal::QueryPartial
                    | RequestTerminal::ActionObserved(_)
            ) {
            let reason = if !self.owner.broker.now().before(entry.meta.deadline) {
                Some(ErrorCode::Deadline)
            } else if !self
                .owner
                .broker
                .sink
                .live_is_current(Some(self.generation))
            {
                Some(ErrorCode::Stale)
            } else {
                None
            };
            match (terminal, reason) {
                (RequestTerminal::ActionObserved(_), Some(code)) => {
                    RequestTerminal::OutcomeUnknown(code)
                }
                (_, Some(code)) => RequestTerminal::Rejected(code),
                (_, None) => terminal,
            }
        } else {
            terminal
        };
        let actual = *entry.terminal.get_or_insert(terminal);
        entry.running = false;
        lane.entries
            .retain(|entry| entry.running || !entry.consumed);
        actual
    }
}
impl Drop for Running<'_> {
    fn drop(&mut self) {
        // Only released after the synchronous native call actually returns or
        // unwinds. Never release a running slot just because a deadline passed.
        self.finish(RequestTerminal::OutcomeUnknown(ErrorCode::OutcomeUnknown));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::ProviderHealth;

    fn context() -> LiveContext {
        LiveContext {
            resolved: ScopeState {
                scope: Scope {
                    provider: Some(ProviderInstanceId::FIRST),
                    process: Some(ProcessIncarnation::FIRST),
                    window: Some(WindowIncarnation::FIRST),
                    focus: Some(FocusGeneration::FIRST),
                    ..Scope::session(SessionId::FIRST)
                },
                object: None,
                revision: None,
                text_revision: None,
            },
            permission: Permission::Granted,
            sensitivity: Sensitivity::Ordinary,
            editable: Fact::Known(false),
            health: ProviderHealth::Healthy,
        }
    }
    fn meta(
        broker: &NativeBroker,
        current: LiveContext,
        id: RequestId,
    ) -> Result<RequestMeta, ErrorCode> {
        Ok(RequestMeta {
            id,
            scope: current.resolved.scope,
            target: RequestTarget::Window,
            required_match: ScopeMatch::Focus,
            revision: None,
            text_revision: None,
            deadline: broker
                .deadline_after(Duration::from_secs(2))
                .ok_or(ErrorCode::Fault)?,
            budget: Budget {
                max_items: 1,
                max_bytes: 32,
                max_depth: 1,
            },
            cancellation: CancellationToken::new(),
            capability: Capability::Role,
        })
    }
    #[test]
    fn broker_exactly_once_and_owner_capacity() -> Result<(), ErrorCode> {
        let (sink, _receiver) = EventSink::bounded(8, || {});
        let current = context();
        sink.publish_live_contexts(0, &[current])?;
        let broker = sink.native_broker();
        let provider = ProviderInstanceId::FIRST;
        let owner = broker.register_owner(provider)?;
        assert!(matches!(
            broker.register_owner(provider),
            Err(ErrorCode::Busy)
        ));
        let mut id = RequestId::FIRST;
        for _ in 0..MAX_PROVIDER_REQUESTS {
            broker.submit(meta(&broker, current, id)?, NativeOperation::Query)?;
            assert_eq!(
                broker.submit(meta(&broker, current, id)?, NativeOperation::Query),
                Err(ErrorCode::Stale)
            );
            id = id.checked_next().ok_or(ErrorCode::Fault)?;
        }
        assert_eq!(
            broker.submit(meta(&broker, current, id)?, NativeOperation::Query),
            Err(ErrorCode::Busy)
        );
        let result = owner.query(
            RequestId::FIRST,
            current,
            CapabilityState::Supported,
            |_| {
                (
                    current,
                    Usage {
                        items: 1,
                        bytes: 4,
                        depth: 1,
                    },
                    QueryResult::Complete {
                        facts: 7,
                        revision: None,
                    },
                )
            },
        )?;
        assert!(matches!(result, QueryResult::Complete { facts: 7, .. }));
        assert_eq!(
            broker.take_terminal(provider, RequestId::FIRST)?,
            Some(RequestTerminal::QueryComplete)
        );
        assert_eq!(
            broker.take_terminal(provider, RequestId::FIRST),
            Err(ErrorCode::Stale)
        );
        broker.submit(meta(&broker, current, id)?, NativeOperation::Query)?;
        assert_eq!(broker.outstanding(provider)?, MAX_PROVIDER_REQUESTS);
        Ok(())
    }
    #[test]
    fn cancel_in_flight_keeps_charge_and_discards_late_result() -> Result<(), ErrorCode> {
        let (sink, _receiver) = EventSink::bounded(8, || {});
        let current = context();
        sink.publish_live_contexts(0, &[current])?;
        let broker = sink.native_broker();
        let provider = ProviderInstanceId::FIRST;
        let owner = broker.register_owner(provider)?;
        broker.submit(
            meta(&broker, current, RequestId::FIRST)?,
            NativeOperation::Query,
        )?;
        let result = owner.query(
            RequestId::FIRST,
            current,
            CapabilityState::Supported,
            |_| {
                assert_eq!(broker.cancel(provider, RequestId::FIRST), Ok(()));
                assert_eq!(
                    broker.take_terminal(provider, RequestId::FIRST),
                    Ok(Some(RequestTerminal::OutcomeUnknown(ErrorCode::Cancelled)))
                );
                assert_eq!(broker.outstanding(provider), Ok(1));
                (
                    current,
                    Usage {
                        items: 1,
                        bytes: 1,
                        depth: 1,
                    },
                    QueryResult::Complete {
                        facts: 1,
                        revision: None,
                    },
                )
            },
        );
        assert!(matches!(result, Err(ErrorCode::Stale)));
        assert_eq!(broker.outstanding(provider), Ok(0));
        Ok(())
    }
    #[test]
    fn lifecycle_revokes_pending_and_query_cannot_mutate() -> Result<(), ErrorCode> {
        let (sink, _receiver) = EventSink::bounded(8, || {});
        let current = context();
        sink.publish_live_contexts(0, &[current])?;
        let broker = sink.native_broker();
        let provider = ProviderInstanceId::FIRST;
        let owner = broker.register_owner(provider)?;
        let mut edit = meta(&broker, current, RequestId::FIRST)?;
        edit.capability = Capability::Edit;
        assert_eq!(
            broker.submit(edit, NativeOperation::Query),
            Err(ErrorCode::Unsupported)
        );
        broker.submit(
            meta(&broker, current, RequestId::FIRST)?,
            NativeOperation::Query,
        )?;
        sink.invalidate_live(crate::events::LiveInvalidation::ProtectedFocus);
        assert_eq!(
            broker.take_terminal(provider, RequestId::FIRST)?,
            Some(RequestTerminal::Rejected(ErrorCode::Stale))
        );
        let called = std::cell::Cell::new(false);
        let result = owner.query(
            RequestId::FIRST,
            current,
            CapabilityState::Supported,
            |_| {
                called.set(true);
                (
                    current,
                    Usage {
                        items: 1,
                        bytes: 1,
                        depth: 1,
                    },
                    QueryResult::<()>::Error {
                        code: ErrorCode::Fault,
                    },
                )
            },
        );
        assert!(result.is_err());
        assert!(!called.get());
        Ok(())
    }
    #[test]
    fn underreported_owned_capacity_is_rejected() -> Result<(), ErrorCode> {
        let (sink, _receiver) = EventSink::bounded(8, || {});
        let current = context();
        sink.publish_live_contexts(0, &[current])?;
        let broker = sink.native_broker();
        let provider = ProviderInstanceId::FIRST;
        let owner = broker.register_owner(provider)?;
        let id = RequestId::FIRST;
        broker.submit(meta(&broker, current, id)?, NativeOperation::Query)?;
        let result = owner.query(id, current, CapabilityState::Supported, |_| {
            let mut facts = String::with_capacity(2048);
            facts.push('x');
            (
                current,
                Usage {
                    items: 1,
                    bytes: 1,
                    depth: 1,
                },
                QueryResult::Complete {
                    facts,
                    revision: None,
                },
            )
        })?;
        assert!(matches!(
            result,
            QueryResult::Error {
                code: ErrorCode::InvalidBudget
            }
        ));
        assert_eq!(
            broker.take_terminal(provider, id)?,
            Some(RequestTerminal::Rejected(ErrorCode::InvalidBudget))
        );
        Ok(())
    }

    #[test]
    fn expired_before_dispatch_and_owner_cannot_be_reused() -> Result<(), ErrorCode> {
        let (sink, _receiver) = EventSink::bounded(8, || {});
        let current = context();
        sink.publish_live_contexts(0, &[current])?;
        let broker = sink.native_broker();
        let provider = ProviderInstanceId::FIRST;
        let owner = broker.register_owner(provider)?;
        let id = RequestId::FIRST;
        let mut request = meta(&broker, current, id)?;
        request.deadline = broker
            .deadline_after(Duration::from_millis(20))
            .ok_or(ErrorCode::Fault)?;
        broker.submit(request, NativeOperation::Query)?;
        thread::sleep(Duration::from_millis(25));
        let called = std::cell::Cell::new(false);
        let result = owner.query(id, current, CapabilityState::Supported, |_| {
            called.set(true);
            (
                current,
                Usage {
                    items: 1,
                    bytes: 4,
                    depth: 1,
                },
                QueryResult::Complete {
                    facts: 1_i32,
                    revision: None,
                },
            )
        });
        assert!(result.is_err());
        assert!(!called.get());
        assert_eq!(
            broker.take_terminal(provider, id)?,
            Some(RequestTerminal::Rejected(ErrorCode::Deadline))
        );
        drop(owner);
        assert!(matches!(
            broker.register_owner(provider),
            Err(ErrorCode::Busy)
        ));
        Ok(())
    }

    #[test]
    fn shutdown_cancels_and_late_query_is_discarded() -> Result<(), ErrorCode> {
        let (sink, _receiver) = EventSink::bounded(8, || {});
        let current = context();
        sink.publish_live_contexts(0, &[current])?;
        let broker = sink.native_broker();
        let provider = ProviderInstanceId::FIRST;
        let owner = broker.register_owner(provider)?;
        let id = RequestId::FIRST;
        broker.submit(meta(&broker, current, id)?, NativeOperation::Query)?;
        let result = owner.query(id, current, CapabilityState::Supported, |_| {
            sink.retire_on_shutdown();
            assert_eq!(
                broker.take_terminal(provider, id),
                Ok(Some(RequestTerminal::OutcomeUnknown(ErrorCode::Stale)))
            );
            assert_eq!(broker.outstanding(provider), Ok(1));
            (
                current,
                Usage {
                    items: 1,
                    bytes: 4,
                    depth: 1,
                },
                QueryResult::Complete {
                    facts: 1_i32,
                    revision: None,
                },
            )
        });
        assert!(result.is_err());
        assert_eq!(broker.outstanding(provider), Ok(0));
        Ok(())
    }
    #[test]
    fn aggregate_reservations_survive_cancel_until_terminal_consumed() -> Result<(), ErrorCode> {
        let (sink, _receiver) = EventSink::bounded(8, || {});
        let current = context();
        sink.publish_live_contexts(0, &[current])?;
        let broker = sink.native_broker();
        let provider = ProviderInstanceId::FIRST;
        let _owner = broker.register_owner(provider)?;
        let first = RequestId::FIRST;
        let second = first.checked_next().ok_or(ErrorCode::Fault)?;
        let large = |id| -> Result<RequestMeta, ErrorCode> {
            let mut request = meta(&broker, current, id)?;
            request.budget.max_bytes = 3 * 1024 * 1024;
            Ok(request)
        };
        broker.submit(large(first)?, NativeOperation::Query)?;
        let reserved = broker.reserved_bytes(provider)?;
        assert!(reserved > 3 * 1024 * 1024);
        assert_eq!(
            broker.submit(large(second)?, NativeOperation::Query),
            Err(ErrorCode::Busy)
        );
        broker.cancel(provider, first)?;
        assert_eq!(broker.reserved_bytes(provider)?, reserved);
        assert_eq!(
            broker.take_terminal(provider, first)?,
            Some(RequestTerminal::CancelledBeforeDispatch)
        );
        assert_eq!(broker.reserved_bytes(provider)?, 0);
        broker.submit(large(second)?, NativeOperation::Query)?;
        Ok(())
    }

    #[test]
    fn overdue_inflight_operation_faults_without_reclaiming_owner_slot() -> Result<(), ErrorCode> {
        let (sink, _receiver) = EventSink::bounded(8, || {});
        let current = context();
        sink.publish_live_contexts(0, &[current])?;
        let broker = sink.native_broker();
        let provider = ProviderInstanceId::FIRST;
        let owner = broker.register_owner(provider)?;
        let id = RequestId::FIRST;
        let mut request = meta(&broker, current, id)?;
        request.deadline = broker
            .deadline_after(Duration::from_millis(35))
            .ok_or(ErrorCode::Fault)?;
        broker.submit(request, NativeOperation::Query)?;
        let result = owner.query(id, current, CapabilityState::Supported, |_| {
            thread::sleep(Duration::from_millis(45));
            assert_eq!(
                broker.take_terminal(provider, id),
                Ok(Some(RequestTerminal::OutcomeUnknown(ErrorCode::Deadline)))
            );
            assert!(sink.is_closed());
            assert_eq!(broker.outstanding(provider), Ok(1));
            assert!(broker.reserved_bytes(provider).is_ok_and(|bytes| bytes > 0));
            (
                current,
                Usage {
                    items: 1,
                    bytes: 4,
                    depth: 1,
                },
                QueryResult::Complete {
                    facts: 1_i32,
                    revision: None,
                },
            )
        });
        assert!(result.is_err());
        assert_eq!(broker.outstanding(provider)?, 0);
        assert_eq!(broker.reserved_bytes(provider)?, 0);
        Ok(())
    }
}
