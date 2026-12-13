//! Bounded shared request ledger. Native calls remain synchronous on the
//! registered native owner thread; the ledger never holds a lock across them.
use crate::command_admission::{CommandId, CommandOrigin, Composition};
pub use crate::event_budget::MeasuredQueryFacts;
use crate::events::{EventSink, LiveContext, LiveEnvelope};
use okur_core::editing::VerifiedTextEffect;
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
                ) && (meta.capability != Capability::Select
                    || (meta.revision.is_some() && meta.text_revision.is_none()))
            }
            Self::TextAction => {
                matches!(meta.capability, Capability::Edit | Capability::Select)
                    && meta.scope.focus.is_some()
                    && meta.text_revision.is_some_and(|revision| {
                        meta.target == RequestTarget::Object(revision.object)
                    })
            }
        }
    }
}

/// First bounded scalar command-query slice. Each fact retains its actual
/// acquisition source and distinguishes absent/unknown/denied from known.
#[derive(Debug)]
pub enum CommandQueryFacts {
    Role(ProviderFact<okur_core::Role>),
    Name(ProviderFact<String>),
}

impl CommandQueryFacts {
    fn source(&self) -> SourceRef {
        match self {
            Self::Role(f) => f.source,
            Self::Name(f) => f.source,
        }
    }
    fn valid_for(&self, meta: &RequestMeta) -> bool {
        let (capability, declared, protected) = match self {
            Self::Role(f) => (
                Capability::Role,
                f.capability,
                matches!(f.fact, Fact::Protected),
            ),
            Self::Name(f) => (
                Capability::Name,
                f.capability,
                matches!(f.fact, Fact::Protected),
            ),
        };
        capability == meta.capability
            && declared == capability
            && !protected
            && self.source().session == meta.scope.session
            && self.source().provider == meta.scope.provider
    }
}

/// The broker reservation remains charged until the reducer drops this
/// exclusive delivered result. No clone or public extraction of owned facts.
pub(crate) struct CommandQueryDelivery {
    broker: NativeBroker,
    provider: ProviderInstanceId,
    request: RequestId,
    command: CommandId,
    facts: Option<Box<CommandQueryFacts>>,
}

impl CommandQueryDelivery {
    pub(crate) fn facts(&self) -> Option<&CommandQueryFacts> {
        self.facts.as_deref()
    }
}

impl Drop for CommandQueryDelivery {
    fn drop(&mut self) {
        drop(self.facts.take());
        let Ok(mut ledger) = self.broker.registry.ledger.lock() else {
            self.broker
                .sink
                .fault("command query delivery ledger poisoned");
            return;
        };
        let Ok(lane) = ledger.lane(self.provider) else {
            return;
        };
        if let Ok(entry) = find(lane, self.request) {
            if entry.origin.as_ref().map(CommandOrigin::command_id) == Some(self.command)
                && entry.delivery_claimed
            {
                entry.consumed = true;
                lane.entries
                    .retain(|entry| entry.running || !entry.consumed);
            }
        }
    }
}

pub(crate) struct DeliveredCommandQuery {
    pub(crate) terminal: RequestTerminal,
    pub(crate) source: Option<SourceRef>,
    pub(crate) delivery: Option<CommandQueryDelivery>,
}

struct Entry {
    meta: RequestMeta,
    operation: NativeOperation,
    generation: u64,
    origin: Option<CommandOrigin>,
    running: bool,
    terminal: Option<RequestTerminal>,
    consumed: bool,
    typed_query: bool,
    delivery_claimed: bool,
    typed_facts: Option<Box<CommandQueryFacts>>,
}
impl Entry {
    fn reserved_bytes(&self) -> usize {
        self.meta.budget.max_bytes as usize + std::mem::size_of::<Self>()
    }
}
struct ProviderLane {
    id: ProviderInstanceId,
    owner: Option<ThreadId>,
    last_id: Option<RequestId>,
    command_waker: Option<std::task::Waker>,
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
        match self.ledger.try_lock() {
            Ok(ledger) => ledger.providers.iter().any(|lane| {
                lane.entries
                    .iter()
                    .any(|entry| entry.running && !now.before(entry.meta.deadline))
            }),
            // A poisoned ledger cannot prove terminal uniqueness or capacity.
            // Quarantine it rather than reporting the worker healthy.
            Err(std::sync::TryLockError::Poisoned(_)) => true,
            Err(std::sync::TryLockError::WouldBlock) => false,
        }
    }

    pub(crate) fn reconcile(&self, current: impl FnOnce() -> Result<Option<u64>, ErrorCode>) {
        // A contended ledger never delays lifecycle fault/disarm. The next
        // ledger operation also reconciles before it can dispatch or publish.
        if let Ok(mut ledger) = self.ledger.try_lock() {
            let Ok(generation) = current() else {
                return;
            };
            let now = self.now();
            // All linked commands share one session reducer. Keep at most
            // one weak origin for the coalesced wake, outside the lock.
            let mut wake = None;
            for lane in &mut ledger.providers {
                for entry in &mut lane.entries {
                    if entry.terminal.is_none() {
                        let reason = if generation != Some(entry.generation)
                            || entry
                                .origin
                                .as_ref()
                                .is_some_and(|origin| !origin.current())
                        {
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
                            if wake.is_none() {
                                wake = entry.origin.clone();
                            }
                        }
                    }
                }
            }
            drop(ledger);
            if let Some(origin) = wake {
                origin.wake_reducer();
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
        let lease = self
            .sink
            .live_lease(provider)
            .ok_or(ErrorCode::ProviderLost)?;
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
        self.sink
            .fence_query_result(lease.generation, lease.context, |_| {
                ledger.providers.push(ProviderLane {
                    id: provider,
                    owner: Some(thread::current().id()),
                    last_id: None,
                    command_waker: None,
                    entries: Vec::new(),
                });
            })?;
        Ok(NativeOwner {
            broker: self.clone(),
            provider,
            thread: thread::current().id(),
            explicitly_retired: false,
            _local: PhantomData,
        })
    }
    pub(crate) fn command_owner_ready(&self, provider: ProviderInstanceId) -> bool {
        self.registry
            .ledger
            .try_lock()
            .ok()
            .and_then(|mut ledger| {
                ledger
                    .lane(provider)
                    .ok()
                    .map(|lane| lane.owner.is_some() && lane.command_waker.is_some())
            })
            .unwrap_or(false)
    }

    /// Request payloads stay with the submitter/native operation; only bounded
    /// structural metadata enters the ledger. IDs increase within provider.
    /// The generation belongs to the original intent/command snapshot,
    /// never the later submission time.
    pub fn submit(
        &self,
        expected_generation: u64,
        meta: RequestMeta,
        operation: NativeOperation,
    ) -> Result<(), ErrorCode> {
        self.submit_inner(expected_generation, meta, operation, None, false, false)
            .map(|_| ())
    }

    #[cfg(test)]
    pub(crate) fn submit_command(
        &self,
        origin: CommandOrigin,
        meta: RequestMeta,
        operation: NativeOperation,
    ) -> Result<(), ErrorCode> {
        if origin.scope() != meta.scope || !origin.current() {
            return Err(ErrorCode::Stale);
        }
        self.submit_inner(
            origin.generation(),
            meta,
            operation,
            Some(origin),
            false,
            false,
        )
        .map(|_| ())
    }

    /// Allocate the provider-local ID atomically with C1 admission. Legacy
    /// caller-assigned IDs still share the same high-water mark.
    pub(crate) fn submit_typed_command_query(
        &self,
        origin: CommandOrigin,
        meta: RequestMeta,
    ) -> Result<RequestId, ErrorCode> {
        if origin.scope() != meta.scope || !origin.current() {
            return Err(ErrorCode::Stale);
        }
        if !matches!(meta.capability, Capability::Role | Capability::Name) {
            return Err(ErrorCode::Unsupported);
        }
        self.submit_inner(
            origin.generation(),
            meta,
            NativeOperation::Query,
            Some(origin),
            true,
            true,
        )
    }

    /// Fixed explicit activation plan from the original committed intent.
    /// Native owner receives only structural C0 metadata and independently
    /// observes the resulting effect. No legacy arbitrary action port.
    pub(crate) fn submit_planned_activation(
        &self,
        origin: CommandOrigin,
        meta: RequestMeta,
    ) -> Result<RequestId, ErrorCode> {
        if origin.command() != &okur_core::command::Command::Activate
            || origin.scope() != meta.scope
            || !origin.current()
            || meta.capability != Capability::Activate
            || !matches!(meta.target, RequestTarget::Object(_))
            || meta.required_match != ScopeMatch::ObjectRevision
            || meta.revision.is_none()
        {
            return Err(ErrorCode::Stale);
        }
        self.submit_inner(
            origin.generation(),
            meta,
            NativeOperation::Action,
            Some(origin),
            false,
            true,
        )
    }

    fn submit_inner(
        &self,
        expected_generation: u64,
        mut meta: RequestMeta,
        operation: NativeOperation,
        origin: Option<CommandOrigin>,
        typed_query: bool,
        assign_id: bool,
    ) -> Result<RequestId, ErrorCode> {
        self.reconcile();
        let provider = meta.scope.provider.ok_or(ErrorCode::Stale)?;
        let lease = self
            .sink
            .live_lease(provider)
            .ok_or(ErrorCode::ProviderLost)?;
        if lease.generation != expected_generation {
            return Err(ErrorCode::Stale);
        }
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
        if assign_id {
            meta.id = match lane.last_id {
                Some(last) => last.checked_next().ok_or(ErrorCode::Fault)?,
                None => RequestId::FIRST,
            };
        } else if lane.last_id.is_some_and(|last| meta.id.get() <= last.get()) {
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
        let wake = if assign_id {
            lane.command_waker.clone()
        } else {
            None
        };
        let id = self
            .sink
            .fence_query_result(lease.generation, lease.context, |_| {
                if origin.as_ref().is_some_and(|origin| !origin.current()) {
                    return Err(ErrorCode::Stale);
                }
                let id = meta.id;
                lane.last_id = Some(id);
                lane.entries.push(Entry {
                    meta,
                    operation,
                    generation: lease.generation,
                    origin,
                    running: false,
                    terminal: None,
                    consumed: false,
                    typed_query,
                    delivery_claimed: false,
                    typed_facts: None,
                });
                Ok(id)
            })??;
        drop(ledger);
        // Registered by the real owner, not supplied by the keyboard
        // callback. No provider work, lock or new queue in this signal.
        if let Some(wake) = wake {
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| wake.wake())).is_err() {
                self.sink.fault("native command owner wake failed");
            }
        }
        Ok(id)
    }
    pub fn cancel(&self, provider: ProviderInstanceId, id: RequestId) -> Result<(), ErrorCode> {
        let mut ledger = self
            .registry
            .ledger
            .try_lock()
            .map_err(|_| ErrorCode::Busy)?;
        let entry = find(ledger.lane(provider)?, id)?;
        let wake = entry
            .terminal
            .is_none()
            .then(|| entry.origin.clone())
            .flatten();
        cancel_entry(entry, ErrorCode::Cancelled);
        drop(ledger);
        if let Some(origin) = wake {
            origin.wake_reducer();
        }
        Ok(())
    }
    /// Read a terminal exactly once. In-flight entries remain charged even
    /// after their cancellation/timeout outcome has been consumed.
    pub fn take_terminal(
        &self,
        provider: ProviderInstanceId,
        id: RequestId,
    ) -> Result<Option<RequestTerminal>, ErrorCode> {
        self.take_terminal_for(provider, id, None)
    }

    /// Retire an abandoned command link atomically, without releasing a
    /// native invocation which is still in flight. Request cancellation
    /// while holding the ledger; preserve independently produced evidence.
    /// Shutdown-only observation, not a cancellation or effect receipt.
    /// A claimed owner may be between claim and dispatch; never call it
    /// definitively dispatched unless the C1 terminal proves an effect.
    pub(crate) fn command_shutdown_progress(
        &self,
        provider: ProviderInstanceId,
        id: RequestId,
        command: CommandId,
    ) -> crate::command_admission::NativeShutdownProgress {
        use crate::command_admission::NativeShutdownProgress as P;
        let Ok(mut ledger) = self.registry.ledger.try_lock() else {
            return P::Unresolved;
        };
        let Ok(lane) = ledger.lane(provider) else {
            return P::Unresolved;
        };
        let Ok(entry) = find(lane, id) else {
            return P::Unresolved;
        };
        if entry.origin.as_ref().map(CommandOrigin::command_id) != Some(command) {
            return P::Unresolved;
        }
        if entry.running {
            P::OwnerInFlight {
                dispatch: entry.meta.cancellation.dispatch_progress(),
                terminal: entry.terminal,
            }
        } else if let Some(terminal) = entry.terminal {
            P::Terminal(terminal)
        } else {
            P::Pending
        }
    }

    pub(crate) fn abandon_command(
        &self,
        provider: ProviderInstanceId,
        id: RequestId,
        command: CommandId,
    ) -> Result<RequestTerminal, ErrorCode> {
        let mut ledger = self
            .registry
            .ledger
            .try_lock()
            .map_err(|_| ErrorCode::Busy)?;
        let lane = ledger.lane(provider)?;
        let entry = find(lane, id)?;
        if entry.origin.as_ref().map(CommandOrigin::command_id) != Some(command)
            || entry.consumed
            || entry.delivery_claimed
        {
            return Err(ErrorCode::Stale);
        }
        cancel_entry(entry, ErrorCode::Cancelled);
        let terminal = entry.terminal.ok_or(ErrorCode::Fault)?;
        entry.consumed = true;
        lane.entries
            .retain(|entry| entry.running || !entry.consumed);
        Ok(terminal)
    }

    pub(crate) fn take_command_terminal(
        &self,
        provider: ProviderInstanceId,
        id: RequestId,
        command: CommandId,
    ) -> Result<Option<RequestTerminal>, ErrorCode> {
        self.take_terminal_for(provider, id, Some(command))
    }

    fn take_terminal_for(
        &self,
        provider: ProviderInstanceId,
        id: RequestId,
        command: Option<CommandId>,
    ) -> Result<Option<RequestTerminal>, ErrorCode> {
        self.reconcile();
        let mut ledger = self
            .registry
            .ledger
            .try_lock()
            .map_err(|_| ErrorCode::Busy)?;
        let lane = ledger.lane(provider)?;
        let entry = find(lane, id)?;
        if entry.origin.as_ref().map(CommandOrigin::command_id) != command || entry.typed_query {
            return Err(ErrorCode::Stale);
        }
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
    pub(crate) fn take_typed_command_query(
        &self,
        provider: ProviderInstanceId,
        id: RequestId,
        command: CommandId,
    ) -> Result<Option<DeliveredCommandQuery>, ErrorCode> {
        self.reconcile();
        let mut ledger = self
            .registry
            .ledger
            .try_lock()
            .map_err(|_| ErrorCode::Busy)?;
        let lane = ledger.lane(provider)?;
        let entry = find(lane, id)?;
        if !entry.typed_query
            || entry.origin.as_ref().map(CommandOrigin::command_id) != Some(command)
            || entry.consumed
            || entry.delivery_claimed
        {
            return Err(ErrorCode::Stale);
        }
        let Some(terminal) = entry.terminal else {
            return Ok(None);
        };
        let source = entry.typed_facts.as_ref().map(|facts| facts.source());
        let delivery = if terminal == RequestTerminal::QueryComplete {
            // A successful payload that became stale before reducer delivery
            // is never exposed, even though the original native read completed.
            if entry.origin.as_ref().is_some_and(CommandOrigin::current)
                && self.now().before(entry.meta.deadline)
            {
                let facts = entry.typed_facts.take().ok_or(ErrorCode::Fault)?;
                entry.delivery_claimed = true;
                Some(CommandQueryDelivery {
                    broker: self.clone(),
                    provider,
                    request: id,
                    command,
                    facts: Some(facts),
                })
            } else {
                entry.typed_facts = None;
                None
            }
        } else {
            None
        };
        if delivery.is_none() {
            entry.consumed = true;
            lane.entries
                .retain(|entry| entry.running || !entry.consumed);
        }
        Ok(Some(DeliveredCommandQuery {
            terminal,
            source,
            delivery,
        }))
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

/// Text actions require a verified postcondition on the original owner.
#[derive(Clone, Copy)]
enum ActionRoute {
    Ordinary,
    Text(Composition),
}

/// !Send/!Sync, tied to the thread that registered the actual native owner.
pub struct NativeOwner {
    broker: NativeBroker,
    provider: ProviderInstanceId,
    thread: ThreadId,
    explicitly_retired: bool,
    _local: PhantomData<Rc<()>>,
}
/// A structural view of an existing C1 entry. Not a dispatch permit:
/// the actual native owner must independently resolve the target again
/// and use query/action, which perform the original-ticket fence.
#[derive(Clone, Debug)]
pub struct PendingCommandRequest {
    pub command_id: CommandId,
    pub command: &'static okur_core::command::Command,
    pub original_generation: u64,
    pub request: RequestMeta,
    pub operation: NativeOperation,
    pub typed_query: bool,
}

impl NativeOwner {
    /// The private modal handoff is a positive, one-way retirement receipt,
    /// not an exception for unexpected owner destruction. No request,
    /// native call or result may remain in this original lane.
    #[cfg(any(test, feature = "native-refetch-qualification"))]
    pub fn retire_for_preview_settings(
        &mut self,
        generation: u64,
        epoch: u64,
        context: LiveContext,
    ) -> Result<(), ErrorCode> {
        if self.explicitly_retired || self.thread != thread::current().id() {
            return Err(ErrorCode::Stale);
        }
        let mut ledger = self
            .broker
            .registry
            .ledger
            .try_lock()
            .map_err(|error| match error {
                std::sync::TryLockError::WouldBlock => ErrorCode::Busy,
                std::sync::TryLockError::Poisoned(_) => ErrorCode::Fault,
            })?;
        let lane = ledger.lane(self.provider)?;
        if lane.owner != Some(self.thread) {
            return Err(ErrorCode::Stale);
        }
        if !lane.entries.is_empty() {
            return Err(ErrorCode::Busy);
        }
        if let Err(error) =
            self.broker
                .sink
                .retire_preview_document(self.provider, generation, epoch, context)
        {
            drop(ledger);
            if error == ErrorCode::Fault {
                self.broker
                    .sink
                    .fault("private modal document retirement failed");
            }
            return Err(error);
        }
        lane.owner = None;
        lane.command_waker = None;
        self.explicitly_retired = true;
        Ok(())
    }

    /// Register the actual native loop's nonblocking scheduler wake.
    /// The owner must drain/discover pending entries after registration
    /// and after each wake, and must not call providers inside the waker.
    /// No second request queue is introduced.
    pub fn register_command_waker(&self, waker: &std::task::Waker) -> Result<(), ErrorCode> {
        if self.thread != thread::current().id() {
            return Err(ErrorCode::PermissionDenied);
        }
        let mut ledger = self
            .broker
            .registry
            .ledger
            .try_lock()
            .map_err(|_| ErrorCode::Busy)?;
        let lane = ledger.lane(self.provider)?;
        if lane.owner != Some(self.thread) {
            return Err(ErrorCode::PermissionDenied);
        }
        lane.command_waker = Some(waker.clone());
        Ok(())
    }

    /// Discover the oldest pending command request for this owner. No
    /// parallel command queue, ownership transfer or native call occurs.
    /// Call from the owner's normal event loop, never from a keyboard hook.
    pub fn pending_command_request(&self) -> Result<Option<PendingCommandRequest>, ErrorCode> {
        if self.thread != thread::current().id() {
            return Err(ErrorCode::PermissionDenied);
        }
        self.broker.reconcile();
        let mut ledger = self
            .broker
            .registry
            .ledger
            .try_lock()
            .map_err(|_| ErrorCode::Busy)?;
        let lane = ledger.lane(self.provider)?;
        if lane.owner != Some(self.thread) {
            return Err(ErrorCode::PermissionDenied);
        }
        if lane.entries.iter().any(|entry| entry.running) {
            return Ok(None);
        }
        Ok(lane.entries.iter().find_map(|entry| {
            let origin = entry.origin.as_ref()?;
            if entry.terminal.is_some() || !origin.current() {
                return None;
            }
            Some(PendingCommandRequest {
                command_id: origin.command_id(),
                command: origin.command(),
                original_generation: origin.generation(),
                request: entry.meta.clone(),
                operation: entry.operation,
                typed_query: entry.typed_query,
            })
        }))
    }

    /// Opt-in adapter path for an independently proven pair of reports of
    /// the same native atomic transition. Call on the actual owner, only
    /// when native evidence (not matching text/timestamps) establishes it.
    /// No asynchronous pairing or cross-provider identity is inferred.
    /// On failure both original observations remain available for delivery.
    pub fn pair_atomic_presentation(
        &self,
        first: LiveEnvelope,
        second: LiveEnvelope,
    ) -> Result<LiveEnvelope, Box<(LiveEnvelope, LiveEnvelope)>> {
        if self.thread != thread::current().id()
            || first.metadata().source.provider != Some(self.provider)
            || second.metadata().source.provider != Some(self.provider)
            || self.broker.sink.live_lease(self.provider).is_none()
        {
            return Err(Box::new((first, second)));
        }
        LiveEnvelope::owner_attested_pair(first, second)
    }

    /// Record suppression of a confirmed reader-owned console observation.
    /// Native provenance must identify the reader's own output, not merely
    /// match spoken text or the application's title. No payload is acquired
    /// or passed here. Unproven and mixed application output is ineligible.
    pub fn suppress_reader_console_echo(
        &self,
        capture_generation: u64,
        metadata: LiveMetadata,
    ) -> Result<(), ErrorCode> {
        if self.thread != thread::current().id() || metadata.source.provider != Some(self.provider)
        {
            return Err(ErrorCode::PermissionDenied);
        }
        self.broker
            .sink
            .note_reader_console_echo(capture_generation, metadata)
    }

    fn claim(
        &self,
        id: RequestId,
        operation: NativeOperation,
        current: LiveContext,
        capability: CapabilityState,
        typed_query: bool,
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
        if entry.operation != operation
            || entry.typed_query != typed_query
            || entry.terminal.is_some()
        {
            return Err(ErrorCode::Stale);
        }
        let result = if current != lease.context
            || entry.generation != lease.generation
            || entry
                .origin
                .as_ref()
                .is_some_and(|origin| !origin.current())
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
            let origin = entry.origin.clone();
            drop(ledger);
            if let Some(origin) = origin {
                origin.wake_reducer();
            }
            return Err(error);
        }
        entry.running = true;
        Ok((
            Running {
                owner: self,
                id,
                generation: entry.generation,
                origin: entry.origin.clone(),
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
        self.query_with(id, current, capability, false, invoke, |_, result| result)
    }

    /// Only for a discovered typed scalar command query. Owner supplies
    /// real acquisition facts; validation and publication share C1's fence.
    ///
    /// The adapter must independently resolve the target before dispatch,
    /// enforce acquisition limits inside the provider call, and independently
    /// resolve the post-state. This compile-checked owner-loop pattern is
    /// shared by Windows UIA/IA2, macOS AX and Linux AT-SPI adapters:
    ///
    /// ```no_run
    /// use okur_runtime::events::LiveContext;
    /// use okur_runtime::native_requests::{
    ///     NativeOwner, CommandQueryFacts, PendingCommandRequest,
    /// };
    /// use okur_core::semantic_contract::*;
    ///
    /// fn service_scalar(
    ///     owner: &NativeOwner,
    ///     resolve: impl FnOnce(&PendingCommandRequest)
    ///         -> Result<(LiveContext, CapabilityState), ErrorCode>,
    ///     acquire: impl FnOnce(&DispatchPermit)
    ///         -> (LiveContext, Usage, QueryResult<CommandQueryFacts>),
    /// ) -> Result<bool, ErrorCode> {
    ///     let Some(pending) = owner.pending_command_request()? else {
    ///         return Ok(false);
    ///     };
    ///     if !pending.typed_query {
    ///         return Ok(false);
    ///     }
    ///     let (current, capability) = resolve(&pending)?;
    ///     owner.query_command(pending.request.id, current, capability, acquire)?;
    ///     Ok(true)
    /// }
    /// ```
    pub fn query_command(
        &self,
        id: RequestId,
        current: LiveContext,
        capability: CapabilityState,
        invoke: impl FnOnce(&DispatchPermit) -> (LiveContext, Usage, QueryResult<CommandQueryFacts>),
    ) -> Result<(), ErrorCode> {
        self.query_with(
            id,
            current,
            capability,
            true,
            |permit| {
                let (after, usage, result) = invoke(permit);
                let result = match result {
                    QueryResult::Complete { facts, revision } => {
                        if usage.items != 1 || usage.depth != 1 {
                            QueryResult::Error {
                                code: ErrorCode::InvalidBudget,
                            }
                        } else if after.sensitivity != Sensitivity::Ordinary
                            || !facts.valid_for(permit.request())
                            || !self
                                .broker
                                .sink
                                .registered_query_source(facts.source(), after)
                        {
                            QueryResult::Error {
                                code: ErrorCode::Stale,
                            }
                        } else {
                            QueryResult::Complete { facts, revision }
                        }
                    }
                    // Role/name are scalar, never a paginated traversal.
                    QueryResult::Partial { .. } => QueryResult::Error {
                        code: ErrorCode::Unsupported,
                    },
                    other => other,
                };
                (after, usage, result)
            },
            |entry, result| match result {
                QueryResult::Complete { facts, .. } => {
                    entry.typed_facts = Some(Box::new(facts));
                    Ok(())
                }
                QueryResult::Error { code } => Err(code),
                QueryResult::Partial { .. } => Err(ErrorCode::Unsupported),
            },
        )?
    }

    fn query_with<T: MeasuredQueryFacts, R>(
        &self,
        id: RequestId,
        current: LiveContext,
        capability: CapabilityState,
        typed_query: bool,
        invoke: impl FnOnce(&DispatchPermit) -> (LiveContext, Usage, QueryResult<T>),
        publish: impl FnOnce(&mut Entry, QueryResult<T>) -> R,
    ) -> Result<R, ErrorCode> {
        let (flight, meta) =
            self.claim(id, NativeOperation::Query, current, capability, typed_query)?;

        let permit = match self
            .broker
            .sink
            .fence_dispatch(flight.generation, current, || {
                if !flight.command_current() {
                    return Err(ErrorCode::Stale);
                }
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
        flight.finish_query(current, after, permit, usage, result, publish)
    }

    /// Non-text action: raw metadata is not a text-effect proof.
    pub fn action(
        &self,
        id: RequestId,
        operation: NativeOperation,
        current: LiveContext,
        capability: CapabilityState,
        authorization: ActionAuthorization,
        invoke: impl FnOnce(&ActionDispatch) -> (LiveContext, NativeReceipt, Option<EffectEvidence>),
    ) -> Result<RequestTerminal, ErrorCode> {
        if operation != NativeOperation::Action {
            return Err(ErrorCode::Unsupported);
        }
        self.action_with(
            id,
            ActionRoute::Ordinary,
            current,
            capability,
            authorization,
            |dispatch| {
                let (after, _receipt, evidence) = invoke(dispatch);
                (after, evidence)
            },
        )
    }

    /// The registered native owner independently resolves the original scope,
    /// composition and bounded text before and after its actual operation.
    /// Use verify_observed_* on this dispatch; no second dispatch or receipt-
    /// only success. Unknown/active composition remains application-owned.
    pub fn text_action(
        &self,
        id: RequestId,
        current: LiveContext,
        capability: CapabilityState,
        authorization: ActionAuthorization,
        composition: Composition,
        invoke: impl FnOnce(&ActionDispatch) -> (LiveContext, Composition, Option<VerifiedTextEffect>),
    ) -> Result<RequestTerminal, ErrorCode> {
        self.action_with(
            id,
            ActionRoute::Text(composition),
            current,
            capability,
            authorization,
            |dispatch| {
                let (after, composition, verified) = invoke(dispatch);
                let evidence = if composition == Composition::Idle
                    && after.permission == Permission::Granted
                    && after.sensitivity == Sensitivity::Ordinary
                    && (dispatch.request().capability != Capability::Edit
                        || after.editable == Fact::Known(true))
                {
                    verified.and_then(|proof| proof.into_evidence(dispatch, &after.resolved))
                } else {
                    None
                };
                (after, evidence)
            },
        )
    }

    fn action_with(
        &self,
        id: RequestId,
        route: ActionRoute,
        current: LiveContext,
        capability: CapabilityState,
        authorization: ActionAuthorization,
        invoke: impl FnOnce(&ActionDispatch) -> (LiveContext, Option<EffectEvidence>),
    ) -> Result<RequestTerminal, ErrorCode> {
        let operation = match route {
            ActionRoute::Ordinary => NativeOperation::Action,
            ActionRoute::Text(_) => NativeOperation::TextAction,
        };
        let (flight, meta) = self.claim(id, operation, current, capability, false)?;
        let dispatch = match self
            .broker
            .sink
            .fence_dispatch(flight.generation, current, || {
                if !flight.command_current() {
                    return Err(ErrorCode::Stale);
                }
                if let ActionRoute::Text(composition) = route {
                    if composition != Composition::Idle {
                        return Err(ErrorCode::Unsupported);
                    }
                    if meta.scope.focus != current.resolved.scope.focus {
                        return Err(ErrorCode::Stale);
                    }
                    if current.sensitivity != Sensitivity::Ordinary {
                        return Err(ErrorCode::Protected);
                    }
                    if meta.capability == Capability::Edit && current.editable != Fact::Known(true)
                    {
                        return Err(ErrorCode::PermissionDenied);
                    }
                }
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
        let (after, evidence) = invoke(&dispatch);
        // Resolve the real new revision at the original C1 completion fence.
        let terminal = flight.finish_action(current, after, dispatch, evidence);
        self.broker.reconcile();
        Ok(terminal)
    }
}
impl Drop for NativeOwner {
    fn drop(&mut self) {
        if self.explicitly_retired {
            return;
        }
        // Revoke provider authority before waiting for the ledger, so a
        // dying worker cannot leave an apparently healthy input lease.
        self.broker.sink.retire_native_owner(self.provider);
        if let Ok(mut ledger) = self.broker.registry.ledger.lock() {
            if let Ok(lane) = ledger.lane(self.provider) {
                lane.owner = None;
                lane.command_waker = None;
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
    origin: Option<CommandOrigin>,
}
impl Running<'_> {
    fn command_current(&self) -> bool {
        self.origin.as_ref().is_none_or(CommandOrigin::current)
    }

    fn finish_query<T, R>(
        &self,
        before: LiveContext,
        after: LiveContext,
        permit: DispatchPermit,
        usage: Usage,
        result: QueryResult<T>,
        publish: impl FnOnce(&mut Entry, QueryResult<T>) -> R,
    ) -> Result<R, ErrorCode> {
        let broker = &self.owner.broker;
        let mut ledger = broker
            .registry
            .ledger
            .lock()
            .map_err(|_| ErrorCode::Fault)?;
        let lane = ledger.lane(self.owner.provider)?;
        let entry = find(lane, self.id)?;
        let mut overdue = !broker.now().before(entry.meta.deadline);
        if overdue {
            cancel_entry(entry, ErrorCode::Deadline);
        }
        if !self.command_current() {
            cancel_entry(entry, ErrorCode::Stale);
        }
        // Terminal cancellation wins. No stale or cancelled facts escape.
        let result = if entry.terminal.is_some() {
            Err(ErrorCode::Stale)
        } else {
            broker
                .sink
                .fence_query_result(self.generation, after, |resolved| {
                    let now = broker.now();
                    if !now.before(entry.meta.deadline) {
                        overdue = true;
                        cancel_entry(entry, ErrorCode::Deadline);
                        return Err(ErrorCode::Deadline);
                    }
                    if !self.command_current() {
                        cancel_entry(entry, ErrorCode::Stale);
                        return Err(ErrorCode::Stale);
                    }
                    let result = permit.complete_query(resolved, now, usage, result);
                    entry.terminal = Some(match &result {
                        QueryResult::Complete { .. } => RequestTerminal::QueryComplete,
                        QueryResult::Partial { .. } => RequestTerminal::QueryPartial,
                        QueryResult::Error { code } => RequestTerminal::Rejected(*code),
                    });
                    Ok(publish(entry, result))
                })
                .and_then(std::convert::identity)
        };
        if let Err(code) = &result {
            if entry.terminal.is_none() {
                cancel_entry(entry, *code);
            }
        }
        entry.running = false;
        lane.entries
            .retain(|entry| entry.running || !entry.consumed);
        drop(ledger);
        if let Some(origin) = &self.origin {
            origin.wake_reducer();
        }
        if overdue {
            broker.sink.fault("native query deadline exceeded");
        } else if result.is_err()
            && before != after
            && broker
                .sink
                .live_generation()
                .is_none_or(|generation| generation == self.generation)
        {
            broker.sink.fault("unresolved native query post-state");
        }
        result
    }

    fn finish_action(
        &self,
        before: LiveContext,
        after: LiveContext,
        dispatch: ActionDispatch,
        evidence: Option<EffectEvidence>,
    ) -> RequestTerminal {
        let broker = &self.owner.broker;
        let Ok(mut ledger) = broker.registry.ledger.lock() else {
            return RequestTerminal::OutcomeUnknown(ErrorCode::Fault);
        };
        let Ok(lane) = ledger.lane(self.owner.provider) else {
            return RequestTerminal::OutcomeUnknown(ErrorCode::ProviderLost);
        };
        let Ok(entry) = find(lane, self.id) else {
            return RequestTerminal::OutcomeUnknown(ErrorCode::Stale);
        };
        let mut overdue = !broker.now().before(entry.meta.deadline);
        if overdue {
            cancel_entry(entry, ErrorCode::Deadline);
        }
        if !self.command_current() {
            cancel_entry(entry, ErrorCode::Stale);
        }
        // Even cancelled native effects may have changed actual state. Retire
        // the old revision when the independently resolved snapshot permits it,
        // but never replace a terminal cancellation with reported success.
        let result = broker.sink.fence_action_result(
            self.generation,
            before,
            after,
            |resolved, generation| {
                entry.generation = generation;
                let now = broker.now();
                if !now.before(entry.meta.deadline) {
                    overdue = true;
                    cancel_entry(entry, ErrorCode::Deadline);
                }
                if self
                    .origin
                    .as_ref()
                    .is_some_and(|origin| !origin.activation_current())
                {
                    cancel_entry(entry, ErrorCode::Stale);
                }
                let outcome = dispatch.finish(resolved, now, evidence);
                let terminal = match outcome {
                    ActionOutcome::Observed(evidence) => RequestTerminal::ActionObserved(evidence),
                    ActionOutcome::OutcomeUnknown(code) => RequestTerminal::OutcomeUnknown(code),
                    _ => RequestTerminal::OutcomeUnknown(ErrorCode::OutcomeUnknown),
                };
                *entry.terminal.get_or_insert(terminal)
            },
        );
        let terminal = match result {
            Ok(terminal) => terminal,
            Err(code) => *entry
                .terminal
                .get_or_insert(RequestTerminal::OutcomeUnknown(code)),
        };
        entry.running = false;
        lane.entries
            .retain(|entry| entry.running || !entry.consumed);
        drop(ledger);
        if let Some(origin) = &self.origin {
            origin.wake_reducer();
        }
        // A changed post-state that could not be published must not leave old
        // authority armed. If another publication already won, leave it alone.
        if overdue {
            broker.sink.fault("native action deadline exceeded");
        } else if result.is_err()
            && before != after
            && broker
                .sink
                .live_generation()
                .is_none_or(|generation| generation == self.generation)
        {
            broker.sink.fault("unresolved native action post-state");
        }
        terminal
    }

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
        let newly_published = entry.terminal.is_none();
        let actual = *entry.terminal.get_or_insert(terminal);
        entry.running = false;
        lane.entries
            .retain(|entry| entry.running || !entry.consumed);
        drop(ledger);
        if newly_published {
            if let Some(origin) = &self.origin {
                origin.wake_reducer();
            }
        }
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
        let generation = sink.publish_live_contexts(0, &[current])?;
        let broker = sink.native_broker();
        let provider = ProviderInstanceId::FIRST;
        let owner = broker.register_owner(provider)?;
        assert!(matches!(
            broker.register_owner(provider),
            Err(ErrorCode::Busy)
        ));
        let mut id = RequestId::FIRST;
        for _ in 0..MAX_PROVIDER_REQUESTS {
            broker.submit(
                generation,
                meta(&broker, current, id)?,
                NativeOperation::Query,
            )?;
            assert_eq!(
                broker.submit(
                    generation,
                    meta(&broker, current, id)?,
                    NativeOperation::Query
                ),
                Err(ErrorCode::Stale)
            );
            id = id.checked_next().ok_or(ErrorCode::Fault)?;
        }
        assert_eq!(
            broker.submit(
                generation,
                meta(&broker, current, id)?,
                NativeOperation::Query
            ),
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
        broker.submit(
            generation,
            meta(&broker, current, id)?,
            NativeOperation::Query,
        )?;
        assert_eq!(broker.outstanding(provider)?, MAX_PROVIDER_REQUESTS);
        Ok(())
    }
    #[test]
    fn cancel_in_flight_keeps_charge_and_discards_late_result() -> Result<(), ErrorCode> {
        let (sink, _receiver) = EventSink::bounded(8, || {});
        let current = context();
        let generation = sink.publish_live_contexts(0, &[current])?;
        let broker = sink.native_broker();
        let provider = ProviderInstanceId::FIRST;
        let owner = broker.register_owner(provider)?;
        broker.submit(
            generation,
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
        let generation = sink.publish_live_contexts(0, &[current])?;
        let broker = sink.native_broker();
        let provider = ProviderInstanceId::FIRST;
        let owner = broker.register_owner(provider)?;
        let mut edit = meta(&broker, current, RequestId::FIRST)?;
        edit.capability = Capability::Edit;
        assert_eq!(
            broker.submit(generation, edit, NativeOperation::Query),
            Err(ErrorCode::Unsupported)
        );
        broker.submit(
            generation,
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
        let generation = sink.publish_live_contexts(0, &[current])?;
        let broker = sink.native_broker();
        let provider = ProviderInstanceId::FIRST;
        let owner = broker.register_owner(provider)?;
        let id = RequestId::FIRST;
        broker.submit(
            generation,
            meta(&broker, current, id)?,
            NativeOperation::Query,
        )?;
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
        let generation = sink.publish_live_contexts(0, &[current])?;
        let broker = sink.native_broker();
        let provider = ProviderInstanceId::FIRST;
        let owner = broker.register_owner(provider)?;
        let id = RequestId::FIRST;
        let mut request = meta(&broker, current, id)?;
        request.deadline = broker
            .deadline_after(Duration::from_millis(20))
            .ok_or(ErrorCode::Fault)?;
        broker.submit(generation, request, NativeOperation::Query)?;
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
        assert!(sink.is_closed());
        assert!(matches!(
            broker.register_owner(provider),
            Err(ErrorCode::ProviderLost)
        ));
        Ok(())
    }

    #[test]
    fn shutdown_cancels_and_late_query_is_discarded() -> Result<(), ErrorCode> {
        let (sink, _receiver) = EventSink::bounded(8, || {});
        let current = context();
        let generation = sink.publish_live_contexts(0, &[current])?;
        let broker = sink.native_broker();
        let provider = ProviderInstanceId::FIRST;
        let owner = broker.register_owner(provider)?;
        let id = RequestId::FIRST;
        broker.submit(
            generation,
            meta(&broker, current, id)?,
            NativeOperation::Query,
        )?;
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
        let generation = sink.publish_live_contexts(0, &[current])?;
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
        broker.submit(generation, large(first)?, NativeOperation::Query)?;
        let reserved = broker.reserved_bytes(provider)?;
        assert!(reserved > 3 * 1024 * 1024);
        assert_eq!(
            broker.submit(generation, large(second)?, NativeOperation::Query),
            Err(ErrorCode::Busy)
        );
        broker.cancel(provider, first)?;
        assert_eq!(broker.reserved_bytes(provider)?, reserved);
        assert_eq!(
            broker.take_terminal(provider, first)?,
            Some(RequestTerminal::CancelledBeforeDispatch)
        );
        assert_eq!(broker.reserved_bytes(provider)?, 0);
        broker.submit(generation, large(second)?, NativeOperation::Query)?;
        Ok(())
    }

    #[test]
    fn overdue_inflight_operation_faults_without_reclaiming_owner_slot() -> Result<(), ErrorCode> {
        let (sink, _receiver) = EventSink::bounded(8, || {});
        let current = context();
        let generation = sink.publish_live_contexts(0, &[current])?;
        let broker = sink.native_broker();
        let provider = ProviderInstanceId::FIRST;
        let owner = broker.register_owner(provider)?;
        let id = RequestId::FIRST;
        let mut request = meta(&broker, current, id)?;
        request.deadline = broker
            .deadline_after(Duration::from_millis(35))
            .ok_or(ErrorCode::Fault)?;
        broker.submit(generation, request, NativeOperation::Query)?;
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
    fn editable_context() -> LiveContext {
        let mut current = context();
        let object = ObjectRef {
            scope: ObjectScope {
                session: SessionId::FIRST,
                provider: ProviderInstanceId::FIRST,
                process: ProcessIncarnation::FIRST,
                window: WindowIncarnation::FIRST,
                root: None,
                generation: ObjectGeneration::FIRST,
            },
            token: ObjectToken::FIRST,
        };
        current.resolved.object = Some(object);
        current.resolved.revision = Some(RevisionRef {
            object,
            revision: Revision::FIRST,
        });
        current.resolved.text_revision = Some(TextRevisionRef {
            object,
            revision: TextRevision::FIRST,
        });
        current.editable = Fact::Known(true);
        current
    }

    #[test]
    fn action_revision_advance_preserves_effect_and_retires_old_queries() -> Result<(), ErrorCode> {
        for cancelled in [false, true] {
            let (sink, _receiver) = EventSink::bounded(8, || {});
            let before = editable_context();
            let generation = sink.publish_live_contexts(0, &[before])?;
            let broker = sink.native_broker();
            let provider = ProviderInstanceId::FIRST;
            let owner = broker.register_owner(provider)?;
            let id = RequestId::FIRST;
            let next_id = id.checked_next().ok_or(ErrorCode::Fault)?;
            let target = before.resolved.object.ok_or(ErrorCode::Fault)?;
            let mut request = meta(&broker, before, id)?;
            request.capability = Capability::Edit;
            request.target = RequestTarget::Object(target);
            request.required_match = ScopeMatch::TextRevision;
            request.revision = before.resolved.revision;
            request.text_revision = before.resolved.text_revision;
            broker.submit(generation, request, NativeOperation::TextAction)?;
            broker.submit(
                generation,
                meta(&broker, before, next_id)?,
                NativeOperation::Query,
            )?;
            let mut after = before;
            after.resolved.revision = Some(RevisionRef {
                object: target,
                revision: Revision::FIRST.checked_next().ok_or(ErrorCode::Fault)?,
            });
            after.resolved.text_revision = Some(TextRevisionRef {
                object: target,
                revision: TextRevision::FIRST.checked_next().ok_or(ErrorCode::Fault)?,
            });
            let before_revision = before.resolved.text_revision.ok_or(ErrorCode::Fault)?;
            let after_revision = after.resolved.text_revision.ok_or(ErrorCode::Fault)?;
            let original_range =
                TextRange::numeric(before_revision, OffsetUnit::UnicodeScalar, 1, 2)?;
            let before_view = LegacyTextView {
                revision: before_revision,
                text: "A😀B",
                caret: TextRange::numeric(before_revision, OffsetUnit::UnicodeScalar, 2, 2)?,
                selection: Selection::Range {
                    range: original_range,
                    direction: Fact::Known(SelectionDirection::Forward),
                },
            };
            let after_view = LegacyTextView {
                revision: after_revision,
                text: "AB",
                caret: TextRange::numeric(after_revision, OffsetUnit::UnicodeScalar, 1, 1)?,
                selection: Selection::None,
            };
            let result = owner.text_action(
                id,
                before,
                CapabilityState::Supported,
                ActionAuthorization::Ordinary,
                Composition::Idle,
                |dispatch| {
                    if cancelled {
                        assert_eq!(broker.cancel(provider, id), Ok(()));
                    }
                    let proof = okur_core::editing::verify_observed_replacement(
                        dispatch,
                        &after.resolved,
                        NativeReceipt::ReportedSuccess,
                        EffectEvidence {
                            request: id,
                            target,
                            observed_at: broker.now(),
                            revision: after.resolved.revision,
                            text_revision: after.resolved.text_revision,
                        },
                        okur_core::editing::ObservedReplacement {
                            before: before_view,
                            after: after_view,
                            original_range,
                            replacement: "",
                            sensitivity: Sensitivity::Ordinary,
                        },
                    );
                    (after, Composition::Idle, proof)
                },
            )?;
            if cancelled {
                assert_eq!(
                    result,
                    RequestTerminal::OutcomeUnknown(ErrorCode::Cancelled)
                );
            } else {
                assert!(matches!(result, RequestTerminal::ActionObserved(_)));
            }
            let lease = sink.live_lease(provider).ok_or(ErrorCode::Fault)?;
            assert_eq!(lease.context, after);
            assert_eq!(lease.generation, generation + 1);
            assert_eq!(
                broker.take_terminal(provider, next_id)?,
                Some(RequestTerminal::Rejected(ErrorCode::Stale))
            );
            assert_eq!(broker.take_terminal(provider, id)?, Some(result));
        }
        Ok(())
    }

    #[test]
    fn text_action_requires_original_focus_and_exact_object_before_dispatch(
    ) -> Result<(), ErrorCode> {
        let (sink, _receiver) = EventSink::bounded(8, || {});
        let before = editable_context();
        let generation = sink.publish_live_contexts(0, &[before])?;
        let broker = sink.native_broker();
        let provider = ProviderInstanceId::FIRST;
        let _owner = broker.register_owner(provider)?;
        let mut request = meta(&broker, before, RequestId::FIRST)?;
        let revision = before.resolved.text_revision.ok_or(ErrorCode::Fault)?;
        request.capability = Capability::Edit;
        request.target = RequestTarget::Object(revision.object);
        request.required_match = ScopeMatch::Window;
        request.text_revision = Some(revision);
        assert!(NativeOperation::TextAction.permits(&request));
        request.scope.focus = None;
        assert!(!NativeOperation::TextAction.permits(&request));
        assert!(broker
            .submit(generation, request.clone(), NativeOperation::TextAction)
            .is_err());
        request.scope.focus = before.resolved.scope.focus;
        request.target = RequestTarget::Window;
        assert!(!NativeOperation::TextAction.permits(&request));
        assert!(broker
            .submit(generation, request, NativeOperation::TextAction)
            .is_err());
        assert_eq!(broker.outstanding(provider)?, 0);
        Ok(())
    }

    #[test]
    fn text_action_rejects_metadata_only_and_unowned_composition() -> Result<(), ErrorCode> {
        for (scenario, composition) in [
            (0, Composition::Idle),
            (1, Composition::Active),
            (2, Composition::Unknown),
            (3, Composition::Idle),
            (4, Composition::Idle),
        ] {
            let (sink, _receiver) = EventSink::bounded(8, || {});
            let mut before = editable_context();
            if scenario == 3 {
                before.editable = Fact::Known(false);
            }
            if scenario == 4 {
                before.sensitivity = Sensitivity::Protected;
                // Protected content is ineligible at the earlier C1 lease
                // publication boundary, before a native owner can dispatch.
                assert_eq!(
                    sink.publish_live_contexts(0, &[before]),
                    Err(ErrorCode::Protected)
                );
                assert!(sink.live_lease(ProviderInstanceId::FIRST).is_none());
                continue;
            }
            let generation = sink.publish_live_contexts(0, &[before])?;
            let broker = sink.native_broker();
            let provider = ProviderInstanceId::FIRST;
            let owner = broker.register_owner(provider)?;
            let id = RequestId::FIRST;
            let target = before.resolved.object.ok_or(ErrorCode::Fault)?;
            let mut request = meta(&broker, before, id)?;
            request.capability = Capability::Edit;
            request.target = RequestTarget::Object(target);
            request.required_match = ScopeMatch::TextRevision;
            request.text_revision = before.resolved.text_revision;
            // Protected/read-only may be rejected already by the submit fence.
            let submitted = broker.submit(generation, request, NativeOperation::TextAction);
            if scenario == 3 && submitted.is_err() {
                assert_eq!(broker.outstanding(provider)?, 0);
                continue;
            }
            submitted?;
            let mut invoked = false;
            let raw = owner.action(
                id,
                NativeOperation::TextAction,
                before,
                CapabilityState::Supported,
                ActionAuthorization::Ordinary,
                |_| {
                    invoked = true;
                    (before, NativeReceipt::ReportedSuccess, None)
                },
            );
            assert_eq!(raw, Err(ErrorCode::Unsupported));
            assert!(!invoked);
            let result = owner.text_action(
                id,
                before,
                CapabilityState::Supported,
                ActionAuthorization::Ordinary,
                composition,
                |_| {
                    invoked = true;
                    (before, Composition::Idle, None)
                },
            );
            match scenario {
                0 => {
                    assert!(invoked);
                    assert_eq!(
                        result,
                        Ok(RequestTerminal::OutcomeUnknown(ErrorCode::OutcomeUnknown))
                    );
                }
                1 | 2 => {
                    assert!(!invoked);
                    assert_eq!(result, Err(ErrorCode::Unsupported));
                }
                3 => {
                    assert!(!invoked);
                    assert!(result.is_err());
                }
                _ => return Err(ErrorCode::Fault),
            }
            assert!(broker.take_terminal(provider, id)?.is_some());
            assert_eq!(broker.outstanding(provider)?, 0);
        }
        Ok(())
    }

    #[test]
    fn text_selection_original_receipt_commits_once_only_after_verified_effect(
    ) -> Result<(), ErrorCode> {
        for scenario in 0..5 {
            let (sink, _receiver) = EventSink::bounded(8, || {});
            let before = editable_context();
            let generation = sink.publish_live_contexts(0, &[before])?;
            let broker = sink.native_broker();
            let provider = ProviderInstanceId::FIRST;
            let owner = broker.register_owner(provider)?;
            let id = RequestId::FIRST;
            let target = before.resolved.object.ok_or(ErrorCode::Fault)?;
            let revision = before.resolved.text_revision.ok_or(ErrorCode::Fault)?;
            let mut request = meta(&broker, before, id)?;
            request.capability = Capability::Select;
            request.target = RequestTarget::Object(target);
            request.required_match = ScopeMatch::TextRevision;
            request.revision = before.resolved.revision;
            request.text_revision = Some(revision);
            assert!(!NativeOperation::Action.permits(&request));
            broker.submit(generation, request, NativeOperation::TextAction)?;
            let wanted = TextRange::numeric(revision, OffsetUnit::Utf16, 1, 3)?;
            let caret = TextRange::numeric(revision, OffsetUnit::Utf16, 1, 1)?;
            let old_caret = TextRange::numeric(revision, OffsetUnit::Utf16, 3, 3)?;
            let terminal = owner.text_action(
                id,
                before,
                CapabilityState::Supported,
                ActionAuthorization::Ordinary,
                Composition::Idle,
                |dispatch| {
                    let proof = okur_core::editing::verify_observed_selection(
                        dispatch,
                        &before.resolved,
                        if scenario == 1 {
                            NativeReceipt::DispatchUnknown
                        } else {
                            NativeReceipt::ReportedSuccess
                        },
                        EffectEvidence {
                            request: id,
                            target,
                            observed_at: broker.now(),
                            revision: before.resolved.revision,
                            text_revision: Some(revision),
                        },
                        okur_core::editing::ObservedSelection {
                            before: LegacyTextView {
                                revision,
                                text: "A😀B",
                                caret: old_caret,
                                selection: Selection::None,
                            },
                            after: LegacyTextView {
                                revision,
                                text: if scenario == 2 { "X😀B" } else { "A😀B" },
                                caret,
                                selection: Selection::Range {
                                    range: wanted,
                                    direction: if scenario == 3 {
                                        Fact::Unknown
                                    } else {
                                        Fact::Known(SelectionDirection::Backward)
                                    },
                                },
                            },
                            original_range: wanted,
                            direction: Some(SelectionDirection::Backward),
                            sensitivity: Sensitivity::Ordinary,
                        },
                    );
                    (
                        before,
                        if scenario == 4 {
                            Composition::Active
                        } else {
                            Composition::Idle
                        },
                        proof,
                    )
                },
            )?;
            assert_eq!(
                matches!(terminal, RequestTerminal::ActionObserved(_)),
                scenario == 0
            );
            assert_eq!(broker.take_terminal(provider, id)?, Some(terminal));
            // Consuming the terminal removes the completed ledger entry;
            // a second read of its original ID must be stale, not a receipt.
            assert_eq!(broker.take_terminal(provider, id), Err(ErrorCode::Stale));
            assert_eq!(broker.outstanding(provider)?, 0);
        }
        Ok(())
    }

    #[test]
    fn action_revision_cannot_publish_foreign_focus() -> Result<(), ErrorCode> {
        let (sink, _receiver) = EventSink::bounded(8, || {});
        let before = editable_context();
        let generation = sink.publish_live_contexts(0, &[before])?;
        let mut after = before;
        after.resolved.scope.focus = FocusGeneration::FIRST.checked_next();
        assert_eq!(
            sink.fence_action_result(generation, before, after, |_, _| ()),
            Err(ErrorCode::Stale)
        );
        assert_eq!(
            sink.live_lease(ProviderInstanceId::FIRST)
                .ok_or(ErrorCode::Fault)?
                .context,
            before
        );
        Ok(())
    }
    #[test]
    fn late_action_return_without_watchdog_poll_cannot_report_success() -> Result<(), ErrorCode> {
        let (sink, _receiver) = EventSink::bounded(8, || {});
        let before = editable_context();
        let generation = sink.publish_live_contexts(0, &[before])?;
        let broker = sink.native_broker();
        let provider = ProviderInstanceId::FIRST;
        let owner = broker.register_owner(provider)?;
        let id = RequestId::FIRST;
        let target = before.resolved.object.ok_or(ErrorCode::Fault)?;
        let mut request = meta(&broker, before, id)?;
        request.capability = Capability::Edit;
        request.target = RequestTarget::Object(target);
        request.required_match = ScopeMatch::TextRevision;
        request.revision = before.resolved.revision;
        request.text_revision = before.resolved.text_revision;
        request.deadline = broker
            .deadline_after(Duration::from_millis(35))
            .ok_or(ErrorCode::Fault)?;
        broker.submit(generation, request, NativeOperation::TextAction)?;
        let terminal = owner.text_action(
            id,
            before,
            CapabilityState::Supported,
            ActionAuthorization::Ordinary,
            Composition::Idle,
            |_| {
                thread::sleep(Duration::from_millis(45));
                (before, Composition::Idle, None)
            },
        )?;
        assert_eq!(
            terminal,
            RequestTerminal::OutcomeUnknown(ErrorCode::Deadline)
        );
        assert!(sink.is_closed());
        assert_eq!(broker.take_terminal(provider, id)?, Some(terminal));
        Ok(())
    }
    #[test]
    fn intent_ticket_cannot_be_refreshed_on_return_to_same_scope() -> Result<(), ErrorCode> {
        let (sink, _receiver) = EventSink::bounded(8, || {});
        let current = context();
        let generation = sink.publish_live_contexts(0, &[current])?;
        let broker = sink.native_broker();
        let provider = ProviderInstanceId::FIRST;
        let _owner = broker.register_owner(provider)?;
        let id = RequestId::FIRST;
        let request = meta(&broker, current, id)?;
        let mut other = current;
        other.resolved.scope.provider = provider.checked_next();
        let switched = sink.publish_live_contexts(generation, &[other])?;
        let returned = sink.publish_live_contexts(switched, &[current])?;
        assert_eq!(
            broker.submit(generation, request, NativeOperation::Query),
            Err(ErrorCode::Stale)
        );
        assert_eq!(broker.outstanding(provider)?, 0);
        broker.submit(
            returned,
            meta(&broker, current, id)?,
            NativeOperation::Query,
        )?;
        assert_eq!(broker.outstanding(provider)?, 1);
        Ok(())
    }
    #[test]
    fn owner_drop_retires_only_lost_provider_when_another_survives() -> Result<(), ErrorCode> {
        let (sink, _receiver) = EventSink::bounded(8, || {});
        let current = context();
        let provider = ProviderInstanceId::FIRST;
        let survivor = provider.checked_next().ok_or(ErrorCode::Fault)?;
        let mut second = current;
        second.resolved.scope.provider = Some(survivor);
        let generation = sink.publish_live_contexts(0, &[current, second])?;
        let broker = sink.native_broker();
        let owner = broker.register_owner(provider)?;
        let _surviving_owner = broker.register_owner(survivor)?;
        broker.submit(
            generation,
            meta(&broker, current, RequestId::FIRST)?,
            NativeOperation::Query,
        )?;
        let expiry = sink
            .live_lease(survivor)
            .ok_or(ErrorCode::Fault)?
            .expires_at;
        drop(owner);
        assert!(!sink.is_closed());
        assert!(sink.live_lease(provider).is_none());
        let lease = sink.live_lease(survivor).ok_or(ErrorCode::Fault)?;
        assert_eq!(lease.expires_at, expiry);
        assert_ne!(lease.generation, generation);
        assert_eq!(
            broker.take_terminal(provider, RequestId::FIRST)?,
            Some(RequestTerminal::Rejected(ErrorCode::Stale))
        );
        assert_eq!(
            sink.publish_live_contexts(lease.generation, &[current, second]),
            Err(ErrorCode::Stale)
        );
        Ok(())
    }

    #[test]
    fn query_cannot_publish_when_native_poststate_is_unresolved() -> Result<(), ErrorCode> {
        let (sink, _receiver) = EventSink::bounded(8, || {});
        let current = context();
        let generation = sink.publish_live_contexts(0, &[current])?;
        let broker = sink.native_broker();
        let provider = ProviderInstanceId::FIRST;
        let owner = broker.register_owner(provider)?;
        let id = RequestId::FIRST;
        broker.submit(
            generation,
            meta(&broker, current, id)?,
            NativeOperation::Query,
        )?;
        let mut after = current;
        after.resolved.scope.focus = FocusGeneration::FIRST.checked_next();
        let result = owner.query(id, current, CapabilityState::Supported, |_| {
            (
                after,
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
        assert!(matches!(result, Err(ErrorCode::Stale)));
        assert!(sink.is_closed());
        assert_eq!(
            broker.take_terminal(provider, id)?,
            Some(RequestTerminal::OutcomeUnknown(ErrorCode::Stale))
        );
        Ok(())
    }
    #[tokio::test]
    async fn console_feedback_provenance_is_content_free_and_does_not_drop_app_output(
    ) -> Result<(), ErrorCode> {
        use crate::events::LiveEnvelope;
        use okur_core::event::AccessibilityEvent;
        let (sink, mut rx) = EventSink::bounded(8, || {});
        let current = context();
        let generation = sink.publish_live_contexts(0, &[current])?;
        let provider = ProviderInstanceId::FIRST;
        let broker = sink.native_broker();
        let owner = broker.register_owner(provider)?;
        let scope = current.resolved.scope;
        let source = SourceRef {
            session: scope.session,
            provider: Some(provider),
            source: SourceId::FIRST,
        };
        sink.register_live_source(generation, source)?;
        let metadata = LiveMetadata {
            schema: LIVE_VERSION,
            source,
            source_seq: SourceSequence::FIRST,
            scope,
            matching: ScopeMatch::Focus,
            observed_at: broker.now(),
            enqueued_at: broker.now(),
            causal: None,
            target: None,
            revision: None,
            text_revision: None,
            sensitivity: Sensitivity::Ordinary,
        };
        owner.suppress_reader_console_echo(generation, metadata)?;
        assert_eq!(sink.suppressed_reader_console_echoes(), 1);
        assert_eq!(sink.ingress_bytes().map(|value| value.0), Some(0));
        assert_eq!(
            owner.suppress_reader_console_echo(generation, metadata),
            Err(ErrorCode::Stale)
        );
        let next = LiveMetadata {
            source_seq: metadata.source_seq.checked_next().ok_or(ErrorCode::Fault)?,
            ..metadata
        };
        let event = AccessibilityEvent::ConsoleText("synthetic console output".to_owned());
        assert!(matches!(
            sink.send_live(
                LiveEnvelope::new(generation, next, event.clone())?,
                &current.resolved,
                None
            ),
            Admission::Accepted(_)
        ));
        let item = rx.recv_scoped().await.ok_or(ErrorCode::Fault)?;
        assert_eq!(item.event, event);
        assert_eq!(sink.live_source_gaps(), Some(0));
        assert_eq!(sink.suppressed_reader_console_echoes(), 1);
        Ok(())
    }
}
