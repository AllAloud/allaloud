//! Shared command admission, not an OS suppression acknowledgement.
//! Native owners supply independently observed input authority and keep one
//! InputOwner per stream. No provider query or engine call runs in offer().

use crate::command_lane::CommandLane;
pub use crate::command_lane::{
    CommandId, LaneError, TerminalOutcome, MAX_COMMANDS, MAX_COMMAND_BYTES,
};
use crate::command_profile::{repeatable, BindingContext, CommandProfile};
use crate::events::{LiveLease, ProviderHealth};
use crate::native_requests::{NativeOperation, RequestTerminal};
use crate::EventSink;
use okur_core::command::Command;
use okur_core::input::{Key, KeyEvent};
use okur_core::semantic_contract::{
    CancellationToken, ErrorCode, Fact, Permission, ProviderInstanceId, RequestId, RequestMeta,
    Scope, Sensitivity,
};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

const ARMED: u64 = 1;
const INVALID: u64 = 2;
const STOPPED: u64 = 4;
const GENERATION_STEP: u64 = 8;
const MAX_PAIRS: usize = 256;

mod focus_read;
pub use focus_read::{FocusRead, FocusReadPoll};

/// A native owner must advance this witness on input-context, permission,
/// secure-input, composition and layout transitions before offering keys.
/// Cached document focus alone is not independent input authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeWitness {
    pub input_epoch: u64,
    pub layout_revision: u64,
    pub scope: Scope,
}

pub use crate::command_profile::ReaderMode;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Composition {
    Idle,
    Active,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputAvailability {
    Usable,
    /// Deliberate mute is not a runtime fault. Without another usable
    /// selected modality ordinary command ownership must remain unavailable.
    MutedWithoutAlternative,
    Unavailable,
    Unknown,
}

#[derive(Clone, Copy, Debug)]
pub struct Eligibility {
    /// Monotonic time of independent native observation, not cached focus.
    pub observed_at: Instant,
    pub lease: LiveLease,
    pub native: NativeWitness,
    pub document_epoch: u64,
    pub mode: ReaderMode,
    pub composition: Composition,
    pub output: OutputAvailability,
    pub expires_at: Instant,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Preparation {
    token: u64,
    started_at: Instant,
    pub profile_revision: u64,
    pub binding_revision: u64,
}

impl Preparation {
    pub fn generation(self) -> u64 {
        self.token / GENERATION_STEP
    }
}

#[derive(Clone, Copy, Debug)]
pub struct EligibilitySnapshot {
    pub eligibility: Eligibility,
    pub preparation: Preparation,
}

impl EligibilitySnapshot {
    fn armed_token(self) -> u64 {
        self.preparation.token | ARMED
    }

    fn locally_valid(self) -> bool {
        let e = self.eligibility;
        let scope = e.lease.context.resolved.scope;
        e.observed_at >= self.preparation.started_at
            && e.observed_at <= Instant::now()
            && e.expires_at > e.observed_at
            && e.lease.generation != 0
            && e.native.input_epoch != 0
            && e.native.layout_revision != 0
            && e.native.scope == scope
            && scope.window.is_some()
            && scope.focus.is_some()
            && e.lease.context.permission == Permission::Granted
            && e.lease.context.sensitivity == Sensitivity::Ordinary
            && e.lease.context.health == ProviderHealth::Healthy
            && e.composition == Composition::Idle
            && e.output == OutputAvailability::Usable
            && e.mode != ReaderMode::Unknown
    }

    fn allows_browse(self) -> bool {
        self.eligibility.mode == ReaderMode::BrowseDocument
            && self.eligibility.lease.context.editable == Fact::Known(false)
            && self.eligibility.native.scope.document.is_some()
    }

    fn same_context(self, other: Self) -> bool {
        let a = self.eligibility;
        let b = other.eligibility;
        self.preparation == other.preparation
            && a.lease.generation == b.lease.generation
            && a.lease.context == b.lease.context
            && a.native == b.native
            && a.document_epoch == b.document_epoch
            && a.mode == b.mode
            && a.composition == b.composition
            && a.output == b.output
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActivationState {
    Inactive,
    Preparing,
    Armed,
    Disarmed,
    Stopped,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActivationError {
    Busy,
    Stale,
    InvalidContext,
    InvalidRevision,
    Stopped,
    Exhausted,
    OwnerAlreadyClaimed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeySide {
    Unspecified,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PhysicalKey {
    pub device: Option<u64>,
    pub code: u32,
    pub side: KeySide,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeAuthority {
    Current(NativeWitness),
    Uncertain,
    /// The hook/tap cannot guarantee suppression or paired delivery.
    SuppressionLost,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputOrigin {
    Physical,
    Injected,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SystemGesture {
    Eligible,
    Reserved,
    Unknown,
}

/// Logical text is transient; no KeyEvent is retained in the command lane or
/// exported as diagnostics. Physical identity is kept only for held pairs.
pub struct NativeInput {
    pub physical: PhysicalKey,
    pub logical: KeyEvent,
    pub authority: NativeAuthority,
    pub origin: InputOrigin,
    pub system: SystemGesture,
    pub composition: Composition,
    /// Native owner has classified a context-changing pass-through gesture
    /// (e.g. switching to an editor) independently of delayed AX/UIA events.
    pub context_transition: bool,
    /// Native adapter supports safe standalone/toggle semantics for this
    /// reader modifier. Without that support the modifier is not owned.
    pub modifier_local: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PairId(u64);
impl PairId {
    pub fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PassReason {
    Unbound,
    NotArmed,
    Stale,
    Busy,
    Full,
    NativeOwned,
    Uncertain,
    PairingLost,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputDecision {
    Pass(PassReason),
    ConsumeLocal(PairId),
    ConsumeCommand { command: CommandId, pair: PairId },
}

#[derive(Clone, Copy, Debug)]
pub struct CommandIntent {
    pub command: &'static Command,
    pub snapshot: EligibilitySnapshot,
    pub pair: PairId,
    pub accepted_at: Instant,
    pub repeat: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct TerminalRecord {
    pub id: CommandId,
    pub intent: CommandIntent,
    pub outcome: TerminalOutcome,
    /// Structural native request correlation, never private input or output.
    /// None means no linked native terminal was recorded, not proof of effect.
    pub native: Option<NativeTerminalRecord>,
    /// At most two scalar steps in the first typed route, no content.
    pub scalar_queries: [Option<ScalarQueryRecord>; 2],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScalarQueryOutcome {
    Complete,
    Rejected(ErrorCode),
    CancelledBeforeDispatch,
    Unknown(ErrorCode),
    Unresolved,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScalarQueryRecord {
    pub request: RequestId,
    pub capability: okur_core::semantic_contract::Capability,
    pub source: Option<okur_core::semantic_contract::SourceRef>,
    pub outcome: ScalarQueryOutcome,
}

#[derive(Clone, Copy, Default)]
struct CommandEvidence {
    native: Option<NativeTerminalRecord>,
    scalar_queries: [Option<ScalarQueryRecord>; 2],
}

/// A real C1 terminal, with request identity. Abandoned coordinators may
/// record an unresolved request rather than invent an independently observed
/// effect. This record is internal evidence, not an OS fixture event ID.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeTerminalRecord {
    pub provider: ProviderInstanceId,
    pub request: RequestId,
    pub operation: NativeOperation,
    pub terminal: Option<RequestTerminal>,
}

struct State {
    lane: CommandLane<CommandIntent, CommandEvidence>,
    profile: CommandProfile,
    snapshot: Option<EligibilitySnapshot>,
    last_input_epoch: u64,
}

/// Single coalesced wake bit, not an additional command queue. Registration
/// happens on the reducer; native offers only publish a bit and wake the
/// runtime-owned task. AtomicWaker handles registration/publication races.
struct CommandWake {
    pending: AtomicBool,
    waker: atomic_waker::AtomicWaker,
}

impl CommandWake {
    fn new() -> Self {
        Self {
            pending: AtomicBool::new(false),
            waker: atomic_waker::AtomicWaker::new(),
        }
    }

    fn signal(&self) {
        if !self.pending.swap(true, Ordering::AcqRel) {
            self.waker.wake();
        }
    }

    async fn wait(&self) {
        std::future::poll_fn(|cx| {
            if self.pending.swap(false, Ordering::AcqRel) {
                return std::task::Poll::Ready(());
            }
            self.waker.register(cx.waker());
            if self.pending.swap(false, Ordering::AcqRel) {
                std::task::Poll::Ready(())
            } else {
                std::task::Poll::Pending
            }
        })
        .await
    }
}

struct Inner {
    sink: EventSink,
    state: Mutex<State>,
    activation: AtomicU64,
    owner_claimed: AtomicBool,
    reducer_claimed: AtomicBool,
    pairing_uncertain: AtomicBool,
    wake: CommandWake,
    // The first host executor is explicitly restricted to isolated fixtures.
    fixture_only: bool,
    fixture_ready_generation: AtomicU64,
}

/// Shared handle. Preparation, profile updates and terminal drains are
/// control/reducer operations, never native keyboard callback operations.
#[derive(Clone)]
pub struct CommandAdmission(Arc<Inner>);

#[derive(Clone)]
pub(crate) struct WeakCommandAdmission(std::sync::Weak<Inner>);
impl WeakCommandAdmission {
    pub(crate) fn upgrade(&self) -> Option<CommandAdmission> {
        self.0.upgrade().map(CommandAdmission)
    }
}

/// Original committed command authority carried by C1 requests, never
/// refreshed from a later focus. Weak ownership prevents a session cycle.
#[derive(Clone)]
pub(crate) struct CommandOrigin {
    admission: WeakCommandAdmission,
    snapshot: EligibilitySnapshot,
    command_id: CommandId,
    command: &'static Command,
}
impl CommandOrigin {
    pub(crate) fn current(&self) -> bool {
        self.admission.upgrade().is_some_and(|admission| {
            admission.authority(self.snapshot, self.snapshot.armed_token())
        })
    }
    /// Used only after C1's independently verified action post-state has
    /// been published: that very action may advance the C1 generation.
    pub(crate) fn activation_current(&self) -> bool {
        self.admission.upgrade().is_some_and(|admission| {
            let e = self.snapshot.eligibility;
            let now = Instant::now();
            admission.0.activation.load(Ordering::Acquire) == self.snapshot.armed_token()
                && !admission.0.sink.is_closed()
                && now < e.expires_at
                && now < e.lease.expires_at
        })
    }
    pub(crate) fn command_id(&self) -> CommandId {
        self.command_id
    }
    pub(crate) fn command(&self) -> &'static Command {
        self.command
    }
    pub(crate) fn wake_reducer(&self) {
        if let Some(admission) = self.admission.upgrade() {
            admission.0.wake.signal();
        }
    }
    pub(crate) fn generation(&self) -> u64 {
        self.snapshot.eligibility.lease.generation
    }
    pub(crate) fn scope(&self) -> Scope {
        self.snapshot.eligibility.native.scope
    }
}

impl CommandAdmission {
    pub fn new(sink: EventSink, profile: CommandProfile) -> Result<Self, LaneError> {
        Self::new_with_policy(sink, profile, false)
    }

    pub(crate) fn new_fixture(sink: EventSink, profile: CommandProfile) -> Result<Self, LaneError> {
        Self::new_with_policy(sink, profile, true)
    }

    fn new_with_policy(
        sink: EventSink,
        profile: CommandProfile,
        fixture_only: bool,
    ) -> Result<Self, LaneError> {
        let admission = Self(Arc::new(Inner {
            sink: sink.clone(),
            state: Mutex::new(State {
                lane: CommandLane::new()?,
                profile,
                snapshot: None,
                last_input_epoch: 0,
            }),
            activation: AtomicU64::new(0),
            owner_claimed: AtomicBool::new(false),
            reducer_claimed: AtomicBool::new(false),
            pairing_uncertain: AtomicBool::new(false),
            wake: CommandWake::new(),
            fixture_only,
            fixture_ready_generation: AtomicU64::new(0),
        }));
        if !sink.register_command_admission(WeakCommandAdmission(Arc::downgrade(&admission.0))) {
            return Err(LaneError::AlreadyRegistered);
        }
        Ok(admission)
    }

    pub(crate) fn fixture_ready(&self, generation: u64) {
        let previous = self.0.fixture_ready_generation.load(Ordering::Acquire);
        if previous != 0 && previous != generation {
            // Revocation before publication means a callback already holding
            // a reservation cannot commit against obsolete reducer readiness.
            // A committed physical sequence keeps its paired release.
            self.disarm();
        }
        self.0
            .fixture_ready_generation
            .store(generation, Ordering::Release);
    }

    pub fn activation_state(&self) -> ActivationState {
        let state = self.0.activation.load(Ordering::Acquire);
        if state & STOPPED != 0 {
            ActivationState::Stopped
        } else if self.0.sink.is_closed() || state & INVALID != 0 {
            ActivationState::Disarmed
        } else if state & ARMED != 0 {
            // A published flag alone does not establish current authority:
            // C1 revocation or lease expiry can occur without a key event.
            if self.0.state.try_lock().ok().is_some_and(|guard| {
                guard
                    .snapshot
                    .is_some_and(|snapshot| self.authority(snapshot, state))
            }) {
                ActivationState::Armed
            } else {
                ActivationState::Disarmed
            }
        } else if state == 0 {
            ActivationState::Inactive
        } else {
            ActivationState::Preparing
        }
    }

    /// Independent of every lock, queue, provider and synthesizer. Existing
    /// native-owned pairs remain the input owner's responsibility.
    pub fn disarm(&self) {
        let previous = self.0.activation.fetch_or(INVALID, Ordering::AcqRel);
        if previous & INVALID == 0 {
            self.0.wake.signal();
        }
    }

    pub(crate) async fn wait_for_commands(&self) {
        self.0.wake.wait().await;
    }

    /// Irreversible for this session. The native adapter's independent
    /// external stop/physical restoration path is still required.
    pub fn emergency_stop(&self) {
        let previous = self
            .0
            .activation
            .fetch_or(INVALID | STOPPED, Ordering::AcqRel);
        if previous & STOPPED == 0 {
            self.0.wake.signal();
        }
    }

    pub fn pairing_uncertain(&self) -> bool {
        self.0.pairing_uncertain.load(Ordering::Acquire)
    }

    fn pairing_lost(&self) {
        self.0.pairing_uncertain.store(true, Ordering::Release);
        self.emergency_stop();
    }

    fn lock_state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(|poison| {
            self.emergency_stop();
            poison.into_inner()
        })
    }

    /// Start preparation BEFORE independently resolving new native context.
    /// A disarm arriving during preparation invalidates this exact token.
    pub fn begin_prepare(&self) -> Result<Preparation, ActivationError> {
        let mut state = self.lock_state();
        let old = self.0.activation.load(Ordering::Acquire);
        if old & STOPPED != 0 || self.0.sink.is_closed() || self.pairing_uncertain() {
            return Err(ActivationError::Stopped);
        }
        let token = (old & !(GENERATION_STEP - 1))
            .checked_add(GENERATION_STEP)
            .ok_or(ActivationError::Exhausted)?;
        self.0
            .activation
            .compare_exchange(old, token, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| ActivationError::Stale)?;
        state.snapshot = None;
        Ok(Preparation {
            token,
            started_at: Instant::now(),
            profile_revision: state.profile.revision(),
            binding_revision: state.profile.binding_revision(),
        })
    }

    /// Rejected replacement leaves the previous profile intact. A valid
    /// replacement invalidates old eligibility before publishing new bindings.
    pub fn replace_profile(&self, profile: CommandProfile) -> Result<(), ActivationError> {
        let mut state = self.lock_state();
        if profile.revision() <= state.profile.revision()
            || profile.binding_revision() <= state.profile.binding_revision()
        {
            return Err(ActivationError::InvalidRevision);
        }
        if self.0.activation.load(Ordering::Acquire) & STOPPED != 0 {
            return Err(ActivationError::Stopped);
        }
        self.disarm();
        state.snapshot = None;
        state.profile = profile;
        Ok(())
    }

    /// Publish immutable eligibility from a native owner, outside the callback.
    /// No expired or invalidated activation can be resurrected by renewal.
    pub fn publish(
        &self,
        preparation: Preparation,
        eligibility: Eligibility,
    ) -> Result<(), ActivationError> {
        let mut state = self.lock_state();
        let snapshot = EligibilitySnapshot {
            eligibility,
            preparation,
        };
        if state.profile.revision() != preparation.profile_revision
            || state.profile.binding_revision() != preparation.binding_revision
        {
            return Err(ActivationError::Stale);
        }
        let armed = snapshot.armed_token();
        let current = self.0.activation.load(Ordering::Acquire);
        if current != armed && current != preparation.token {
            return Err(ActivationError::Stale);
        }
        if !snapshot.locally_valid() {
            self.disarm();
            return Err(ActivationError::InvalidContext);
        }
        if current == armed {
            let Some(previous) = state.snapshot else {
                return Err(ActivationError::Stale);
            };
            if !previous.same_context(snapshot)
                || eligibility.observed_at <= previous.eligibility.observed_at
                || !self.authority(previous, armed)
            {
                self.disarm();
                return Err(ActivationError::Stale);
            }
        } else if eligibility.native.input_epoch <= state.last_input_epoch {
            return Err(ActivationError::Stale);
        }
        if !self
            .0
            .sink
            .validate_command_snapshot(snapshot.eligibility.lease)
            || !self.authority(snapshot, current)
        {
            return Err(ActivationError::Stale);
        }
        if current != armed {
            self.0
                .activation
                .compare_exchange(current, armed, Ordering::AcqRel, Ordering::Acquire)
                .map_err(|_| ActivationError::Stale)?;
        }
        state.last_input_epoch = eligibility.native.input_epoch;
        state.snapshot = Some(snapshot);
        Ok(())
    }

    fn authority(&self, snapshot: EligibilitySnapshot, expected: u64) -> bool {
        let e = snapshot.eligibility;
        self.0.sink.command_commit_authority(
            e.lease,
            e.document_epoch,
            &self.0.activation,
            expected,
            e.expires_at,
        )
    }

    pub fn claim_input_owner(&self) -> Result<InputOwner, ActivationError> {
        if self.0.owner_claimed.swap(true, Ordering::AcqRel) {
            return Err(ActivationError::OwnerAlreadyClaimed);
        }
        Ok(InputOwner {
            admission: self.clone(),
            pairs: [None; MAX_PAIRS],
            next_pair: 1,
            witnessed: None,
            #[cfg(test)]
            commit_probe: None,
        })
    }

    fn stale_outcome(&self, snapshot: EligibilitySnapshot) -> Option<TerminalOutcome> {
        if self.0.activation.load(Ordering::Acquire) & STOPPED != 0 {
            Some(TerminalOutcome::CancelledStop)
        } else if !self.authority(snapshot, snapshot.armed_token()) {
            Some(TerminalOutcome::CancelledStale)
        } else {
            None
        }
    }

    /// Exactly one non-cloneable token for the host's existing reducer.
    /// Neither native hooks nor asynchronous native owners may dequeue.
    pub(crate) fn claim_reducer(&self) -> Result<CommandReducer, ActivationError> {
        if self.0.reducer_claimed.swap(true, Ordering::AcqRel) {
            return Err(ActivationError::OwnerAlreadyClaimed);
        }
        Ok(CommandReducer {
            admission: self.clone(),
        })
    }

    fn take_next(&self) -> Option<CommandWork> {
        let mut state = self.lock_state();
        state
            .lane
            .cancel_ready(|intent| self.stale_outcome(intent.snapshot));
        let (id, intent) = state.lane.take_next()?;
        Some(CommandWork {
            admission: self.clone(),
            id,
            intent,
            finished: false,
            dispatched: false,
            native: None,
            query_completed: false,
            evidence: CommandEvidence::default(),
        })
    }

    pub(crate) fn cancel_queued(&self) -> usize {
        let mut state = self.lock_state();
        state
            .lane
            .cancel_ready(|intent| self.stale_outcome(intent.snapshot))
    }

    pub(crate) fn take_terminal(&self) -> Option<TerminalRecord> {
        let (id, intent, outcome, evidence) = self.lock_state().lane.next_terminal()?;
        Some(TerminalRecord {
            id,
            intent,
            outcome,
            native: evidence.native,
            scalar_queries: evidence.scalar_queries,
        })
    }

    pub fn occupied(&self) -> usize {
        self.lock_state().lane.occupied()
    }
    pub fn charged_bytes(&self) -> usize {
        self.lock_state().lane.charged_bytes()
    }
}

/// Owns a running reservation until the actual executor/native coordinator
/// reports a terminal. Dropping an unfinished work token cannot leak capacity.
/// Transfer once into the existing semantic reducer, never into a second
/// engine or native worker. Mutable access serializes dequeuing.
pub(crate) struct CommandReducer {
    admission: CommandAdmission,
}

impl CommandReducer {
    pub(crate) fn revoke_readiness(&self) {
        self.admission.fixture_ready(0);
    }

    pub(crate) fn take_next(&mut self) -> Option<CommandWork> {
        self.admission.take_next()
    }

    pub(crate) fn take_terminal(&mut self) -> Option<TerminalRecord> {
        self.admission.take_terminal()
    }
}

pub struct CommandWork {
    admission: CommandAdmission,
    id: CommandId,
    intent: CommandIntent,
    finished: bool,
    dispatched: bool,
    native: Option<NativeLink>,
    // A query terminal is not a semantic command terminal. The reducer
    // must actually apply current facts before it can finish the command.
    query_completed: bool,
    evidence: CommandEvidence,
}

struct NativeLink {
    provider: ProviderInstanceId,
    id: RequestId,
    operation: NativeOperation,
    cancellation: CancellationToken,
    scalar_step: Option<(usize, okur_core::semantic_contract::Capability)>,
}

impl CommandWork {
    pub fn id(&self) -> CommandId {
        self.id
    }
    pub fn intent(&self) -> CommandIntent {
        self.intent
    }

    pub fn stale_outcome(&self) -> Option<TerminalOutcome> {
        self.admission.stale_outcome(self.intent.snapshot)
    }

    /// Submit one structural request through the existing C1 ledger. The
    /// actual operation must be delivered on the registered native owner.
    /// No native effect is inferred from submission. The work stays charged
    /// until its broker terminal is consumed. Never retry an uncertain action.
    pub fn submit_native(
        &mut self,
        meta: RequestMeta,
        operation: NativeOperation,
    ) -> Result<(), ErrorCode> {
        if self.intent.command == &Command::SayCurrentFocus
            || self.finished
            || self.query_completed
            || self.native.is_some()
            || self.dispatched
            || self.stale_outcome().is_some()
        {
            return Err(ErrorCode::Stale);
        }
        let origin = CommandOrigin {
            admission: WeakCommandAdmission(Arc::downgrade(&self.admission.0)),
            snapshot: self.intent.snapshot,
            command_id: self.id,
            command: self.intent.command,
        };
        let provider = meta.scope.provider.ok_or(ErrorCode::Stale)?;
        let link = NativeLink {
            provider,
            id: meta.id,
            operation,
            cancellation: meta.cancellation.clone(),
            scalar_step: None,
        };
        self.admission
            .0
            .sink
            .native_broker()
            .submit_command(origin, meta, operation)?;
        self.native = Some(link);
        Ok(())
    }

    /// Returns the independently produced C1 terminal once. Action and
    /// rejection terminals settle this command. Successful query terminals
    /// keep the command charged until the reducer explicitly finishes
    /// processing current query facts. A native owner cannot drain the
    /// linked broker terminal through its ordinary request interface.
    pub fn poll_native(&mut self) -> Result<Option<RequestTerminal>, ErrorCode> {
        let link = self.native.as_ref().ok_or(ErrorCode::Stale)?;
        let Some(terminal) = self
            .admission
            .0
            .sink
            .native_broker()
            .take_command_terminal(link.provider, link.id, self.id)?
        else {
            return Ok(None);
        };
        self.evidence.native = Some(NativeTerminalRecord {
            provider: link.provider,
            request: link.id,
            operation: link.operation,
            terminal: Some(terminal),
        });
        if matches!(
            terminal,
            RequestTerminal::QueryComplete | RequestTerminal::QueryPartial
        ) {
            self.native = None;
            self.query_completed = true;
            return Ok(Some(terminal));
        }
        let outcome = match terminal {
            RequestTerminal::QueryComplete | RequestTerminal::QueryPartial => {
                TerminalOutcome::Failed
            }
            RequestTerminal::ActionObserved(_) => TerminalOutcome::Completed,
            RequestTerminal::CancelledBeforeDispatch => self
                .stale_outcome()
                .unwrap_or(TerminalOutcome::CancelledBeforeExecution),
            RequestTerminal::Rejected(ErrorCode::Stale) => self
                .stale_outcome()
                .unwrap_or(TerminalOutcome::CancelledStale),
            RequestTerminal::Rejected(ErrorCode::Unsupported) => TerminalOutcome::Unsupported,
            RequestTerminal::Rejected(_) => TerminalOutcome::Failed,
            RequestTerminal::OutcomeUnknown(_) => TerminalOutcome::OutcomeUnknown,
        };
        self.admission
            .lock_state()
            .lane
            .finish_with_evidence(self.id, outcome, self.evidence)
            .map_err(|_| ErrorCode::Fault)?;
        self.finished = true;
        self.native = None;
        Ok(Some(terminal))
    }

    /// Native coordinator calls this only after actual dispatch. A dropped
    /// in-flight token cannot then imply that the OS did not act.
    #[cfg(test)]
    fn note_native_dispatch(&mut self) {
        self.dispatched = true;
    }

    pub fn finish(mut self, outcome: TerminalOutcome) -> Result<(), LaneError> {
        if self.finished || self.native.is_some() {
            return Err(LaneError::InvalidTransition);
        }
        // Query completion is not permission to apply facts after revocation.
        // Pure semantic reducers must also guard their execution transaction.
        let outcome = if self.query_completed && outcome == TerminalOutcome::Completed {
            self.stale_outcome().unwrap_or(outcome)
        } else {
            outcome
        };
        self.admission
            .lock_state()
            .lane
            .finish_with_evidence(self.id, outcome, self.evidence)?;
        self.finished = true;
        Ok(())
    }
}

impl Drop for CommandWork {
    fn drop(&mut self) {
        if !self.finished {
            // Cancellation is an actual C1 ledger transition. If the
            // request is already dispatched its broker charge survives
            // terminal consumption until the native invocation returns.
            let outcome = if let Some(link) = self.native.take() {
                let result = self.admission.0.sink.native_broker().abandon_command(
                    link.provider,
                    link.id,
                    self.id,
                );
                if result.is_err() {
                    // No broker lock or authoritative terminal available:
                    // stop new dispatch independently, then quarantine.
                    link.cancellation.cancel();
                }
                let terminal = result.ok();
                if let Some((index, capability)) = link.scalar_step {
                    if let Some(slot) = self.evidence.scalar_queries.get_mut(index) {
                        *slot = Some(ScalarQueryRecord {
                            request: link.id,
                            capability,
                            source: None,
                            outcome: focus_read::scalar_outcome(terminal),
                        });
                    }
                }
                self.evidence.native = Some(NativeTerminalRecord {
                    provider: link.provider,
                    request: link.id,
                    operation: link.operation,
                    terminal,
                });
                match terminal {
                    Some(RequestTerminal::CancelledBeforeDispatch) => self
                        .stale_outcome()
                        .unwrap_or(TerminalOutcome::CancelledBeforeExecution),
                    Some(RequestTerminal::Rejected(ErrorCode::Stale)) => self
                        .stale_outcome()
                        .unwrap_or(TerminalOutcome::CancelledStale),
                    Some(RequestTerminal::Rejected(ErrorCode::Unsupported)) => {
                        TerminalOutcome::Unsupported
                    }
                    Some(
                        RequestTerminal::Rejected(_)
                        | RequestTerminal::QueryComplete
                        | RequestTerminal::QueryPartial,
                    ) => TerminalOutcome::Failed,
                    Some(
                        RequestTerminal::ActionObserved(_) | RequestTerminal::OutcomeUnknown(_),
                    )
                    | None => {
                        self.admission
                            .0
                            .sink
                            .fault("command native coordinator abandoned after possible effect");
                        TerminalOutcome::OutcomeUnknown
                    }
                }
            } else if self.dispatched {
                TerminalOutcome::OutcomeUnknown
            } else {
                self.stale_outcome().unwrap_or(TerminalOutcome::Failed)
            };
            let _ = self.admission.lock_state().lane.finish_with_evidence(
                self.id,
                outcome,
                self.evidence,
            );
        }
    }
}

#[derive(Clone, Copy)]
struct Owned {
    pair: PairId,
    snapshot: EligibilitySnapshot,
    command: Option<&'static Command>,
    modifier: Option<Key>,
}

#[derive(Clone, Copy)]
struct Held {
    physical: PhysicalKey,
    owned: Option<Owned>,
}

/// Exclusive, fixed-size physical ledger. No lock is needed to drain already
/// owned pairs, including during lane contention or emergency disarm.
pub struct InputOwner {
    admission: CommandAdmission,
    pairs: [Option<Held>; MAX_PAIRS],
    next_pair: u64,
    // Cached only after matching the immutable published activation. No
    // provider access, allocation, or blocking lock on the input path.
    witnessed: Option<(u64, NativeWitness)>,
    #[cfg(test)]
    commit_probe: Option<Box<dyn FnMut(bool) + Send>>,
}

impl InputOwner {
    pub fn mark_suppression_lost(&self) {
        self.admission.pairing_lost();
    }

    pub fn emergency_stop(&self) {
        self.admission.emergency_stop();
    }

    pub fn held_owned(&self) -> usize {
        self.pairs
            .iter()
            .flatten()
            .filter(|held| held.owned.is_some())
            .count()
    }

    /// Called for each observed physical event, before the native callback
    /// returns. A missing/uncertain witness never authorizes a new owned down.
    pub fn offer(&mut self, event: &NativeInput) -> InputDecision {
        let result = self.offer_inner(event);
        // A passed address shortcut can change the native context even when
        // a reader modifier happened to be held. Disarm before OS delivery.
        if matches!(result, InputDecision::Pass(_))
            && event.logical.is_down
            && address_shortcut(&event.logical)
        {
            self.admission.disarm();
        }
        result
    }

    /// Check every witnessed event, including native-owned releases and
    /// repeats. A different witness invalidates the old activation even
    /// when the reducer holds the admission lock.
    fn observe_witness(&mut self, witness: NativeWitness) {
        let active = self.admission.0.activation.load(Ordering::Acquire);
        if active & (ARMED | INVALID | STOPPED) != ARMED {
            self.witnessed = None;
            return;
        }
        let expected = match self.witnessed {
            Some((token, expected)) if token == active => Some(expected),
            _ => self.admission.0.state.try_lock().ok().and_then(|state| {
                state
                    .snapshot
                    .filter(|snapshot| snapshot.armed_token() == active)
                    .map(|snapshot| snapshot.eligibility.native)
            }),
        };
        if expected == Some(witness) {
            self.witnessed = Some((active, witness));
        } else {
            // Unknown on contention is fail-open, not permission to use
            // the old context. Do not invalidate a newer preparation token.
            if self
                .admission
                .0
                .activation
                .compare_exchange(
                    active,
                    active | INVALID,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_ok()
            {
                self.admission.0.wake.signal();
            }
            self.witnessed = None;
        }
    }

    fn offer_inner(&mut self, event: &NativeInput) -> InputDecision {
        use InputDecision::*;
        if event.authority == NativeAuthority::SuppressionLost {
            self.mark_suppression_lost();
            return Pass(PassReason::PairingLost);
        }
        // Browser address-bar/new-tab shortcuts must invalidate document
        // eligibility even before a delayed focus observation arrives.
        if (event.logical.is_down && event.context_transition)
            || event.composition != Composition::Idle
            || event.authority == NativeAuthority::Uncertain
            || event.system == SystemGesture::Unknown
            || event.origin == InputOrigin::Unknown
        {
            self.admission.disarm();
        }
        if let NativeAuthority::Current(witness) = event.authority {
            self.observe_witness(witness);
        }
        // Injected input must never consume or release a physical pair.
        if event.origin != InputOrigin::Physical {
            if event.origin == InputOrigin::Unknown && self.held_owned() != 0 {
                self.mark_suppression_lost();
            }
            return Pass(PassReason::NativeOwned);
        }
        // Zero is a valid native physical key code (e.g. macOS ANSI A).
        // Unavailable identity must be represented by uncertain origin or
        // suppression loss, never by an invented numeric sentinel.
        if let Some(index) = self
            .pairs
            .iter()
            .position(|slot| slot.is_some_and(|held| held.physical == event.physical))
        {
            let Some(slot) = self.pairs.get_mut(index) else {
                return Pass(PassReason::PairingLost);
            };
            let Some(held) = *slot else {
                return Pass(PassReason::PairingLost);
            };
            if !event.logical.is_down {
                *slot = None;
                return held.owned.map_or(Pass(PassReason::NativeOwned), |owned| {
                    ConsumeLocal(owned.pair)
                });
            }
            if let Some(owned) = held.owned {
                if event.logical.is_repeat {
                    if let Some(command) = owned.command.filter(|c| repeatable(c)) {
                        if let Some(id) = self.repeat(event, owned, command) {
                            return ConsumeCommand {
                                command: id,
                                pair: owned.pair,
                            };
                        }
                    }
                }
                return ConsumeLocal(owned.pair);
            }
            return Pass(PassReason::NativeOwned);
        }

        // An unobserved initial down never acquires reader ownership.
        if !event.logical.is_down || event.logical.is_repeat {
            return Pass(PassReason::NativeOwned);
        }
        let active = self.admission.0.activation.load(Ordering::Acquire);
        let owned_modifier = self
            .pairs
            .iter()
            .flatten()
            .filter_map(|h| h.owned)
            .any(|held| {
                held.snapshot.armed_token() == active
                    && event.authority == NativeAuthority::Current(held.snapshot.eligibility.native)
                    && held
                        .modifier
                        .is_some_and(|key| modifier_held(key, &event.logical))
            });
        let Some(slot) = self.pairs.iter_mut().find(|slot| slot.is_none()) else {
            self.mark_suppression_lost();
            return Pass(PassReason::PairingLost);
        };
        // Record application-owned down even on lock contention/full lane.
        *slot = Some(Held {
            physical: event.physical,
            owned: None,
        });
        if self.admission.pairing_uncertain() {
            return Pass(PassReason::PairingLost);
        }
        if event.system != SystemGesture::Eligible || event.composition != Composition::Idle {
            return Pass(PassReason::NativeOwned);
        }
        let NativeAuthority::Current(witness) = event.authority else {
            self.admission.disarm();
            return Pass(PassReason::Uncertain);
        };
        let Ok(mut state) = self.admission.0.state.try_lock() else {
            return Pass(PassReason::Busy);
        };
        let Some(snapshot) = state.snapshot else {
            return Pass(PassReason::NotArmed);
        };
        if witness != snapshot.eligibility.native {
            self.admission.disarm();
            return Pass(PassReason::Stale);
        }
        if self.admission.0.fixture_only
            && self
                .admission
                .0
                .fixture_ready_generation
                .load(Ordering::Acquire)
                != snapshot.eligibility.lease.generation
        {
            return Pass(PassReason::NotArmed);
        }
        let keyboard = state.profile.keyboard;
        // Normalization clears unconfigured reader-modifier flags. They
        // still belong to the application, not to an ordinary quick key.
        let raw = event.logical.modifiers;
        if (raw.insert && !keyboard.is_okur_key(Key::Insert))
            || (raw.caps_lock && !keyboard.is_okur_key(Key::CapsLock))
            || (raw.scroll_lock && !keyboard.is_okur_key(Key::ScrollLock))
        {
            return Pass(PassReason::NativeOwned);
        }
        let resolved = keyboard.resolve(&event.logical);
        let modifier = keyboard.is_okur_key(event.logical.key);
        let pair = PairId(self.next_pair);
        let Some(next_pair) = self.next_pair.checked_add(1) else {
            self.admission.emergency_stop();
            return Pass(PassReason::Full);
        };
        if modifier {
            if !event.modifier_local || !self.admission.authority(snapshot, snapshot.armed_token())
            {
                return Pass(PassReason::NotArmed);
            }
            *slot = Some(Held {
                physical: event.physical,
                owned: Some(Owned {
                    pair,
                    snapshot,
                    command: None,
                    modifier: Some(event.logical.key),
                }),
            });
            self.next_pair = next_pair;
            return ConsumeLocal(pair);
        }
        let context = if resolved.modifiers.insert {
            if !owned_modifier || active != snapshot.armed_token() {
                return Pass(PassReason::NativeOwned);
            }
            BindingContext::ExplicitReader
        } else {
            if !snapshot.allows_browse() {
                return Pass(PassReason::NativeOwned);
            }
            BindingContext::BrowseDocument
        };
        let Some(command) = state
            .profile
            .resolve(&resolved, context, snapshot.eligibility.mode)
        else {
            return Pass(PassReason::Unbound);
        };
        if self.admission.0.fixture_only && !crate::command_profile::fixture_read_command(command) {
            return Pass(PassReason::Unbound);
        }
        let Ok(reservation) = state.lane.reserve() else {
            return Pass(PassReason::Full);
        };
        // This is the only successful new semantic-down commit decision.
        // The pair slot is exclusively owned, the reservation invisible,
        // and profile/snapshot frozen under this nonblocking state lock.
        #[cfg(test)]
        if let Some(probe) = self.commit_probe.as_mut() {
            probe(false);
        }
        if !self.admission.authority(snapshot, snapshot.armed_token()) {
            return Pass(PassReason::Stale);
        }
        #[cfg(test)]
        if let Some(probe) = self.commit_probe.as_mut() {
            probe(true);
        }
        *slot = Some(Held {
            physical: event.physical,
            owned: Some(Owned {
                pair,
                snapshot,
                command: Some(command),
                modifier: None,
            }),
        });
        self.next_pair = next_pair;
        let id = reservation.commit(CommandIntent {
            command,
            snapshot,
            pair,
            accepted_at: Instant::now(),
            repeat: false,
        });
        drop(state);
        self.admission.0.wake.signal();
        ConsumeCommand { command: id, pair }
    }

    fn repeat(
        &self,
        event: &NativeInput,
        owned: Owned,
        command: &'static Command,
    ) -> Option<CommandId> {
        if event.origin != InputOrigin::Physical
            || event.system != SystemGesture::Eligible
            || event.composition != Composition::Idle
            || event.authority != NativeAuthority::Current(owned.snapshot.eligibility.native)
        {
            return None;
        }
        let mut state = self.admission.0.state.try_lock().ok()?;
        // A repeat is a new semantic intent, not renewal of the original
        // committed command. Permit a fresh heartbeat only in the exact
        // same activation/context; never rebind an old physical pair.
        let snapshot = state.snapshot?;
        if !snapshot.same_context(owned.snapshot)
            || (self.admission.0.fixture_only
                && self
                    .admission
                    .0
                    .fixture_ready_generation
                    .load(Ordering::Acquire)
                    != snapshot.eligibility.lease.generation)
        {
            return None;
        }
        let reservation = state.lane.reserve().ok()?;
        if !self.admission.authority(snapshot, snapshot.armed_token()) {
            return None;
        }
        let id = reservation.commit(CommandIntent {
            command,
            snapshot,
            pair: owned.pair,
            accepted_at: Instant::now(),
            repeat: true,
        });
        drop(state);
        self.admission.0.wake.signal();
        Some(id)
    }
}

impl Drop for InputOwner {
    fn drop(&mut self) {
        if self.held_owned() != 0 {
            self.mark_suppression_lost();
        }
        self.admission.emergency_stop();
    }
}

fn modifier_held(key: Key, event: &KeyEvent) -> bool {
    match key {
        Key::Insert => event.modifiers.insert,
        Key::CapsLock => event.modifiers.caps_lock,
        Key::ScrollLock => event.modifiers.scroll_lock,
        _ => false,
    }
}

fn address_shortcut(event: &KeyEvent) -> bool {
    let m = event.modifiers;
    !m.win
        && !m.shift
        && ((m.ctrl && !m.alt && matches!(event.key, Key::Alpha('L' | 'l' | 'T' | 't')))
            || (m.alt && !m.ctrl && matches!(event.key, Key::Alpha('D' | 'd'))))
}

#[cfg(test)]
mod tests {
    use super::*;

    trait Checked<T> {
        fn checked(self) -> Result<T, String>;
    }
    impl<T, E: std::fmt::Debug> Checked<T> for Result<T, E> {
        #[track_caller]
        fn checked(self) -> Result<T, String> {
            self.map_err(|error| format!("{}: {error:?}", std::panic::Location::caller()))
        }
    }
    impl<T> Checked<T> for Option<T> {
        #[track_caller]
        fn checked(self) -> Result<T, String> {
            let location = std::panic::Location::caller();
            self.ok_or_else(|| format!("{location}: missing test value"))
        }
    }

    use crate::events::{EventReceiver, LiveContext};
    use okur_core::input::Modifiers;
    use okur_core::semantic_contract::*;
    use okur_core::settings::KeyboardSettings;

    struct Fixture {
        sink: EventSink,
        _receiver: EventReceiver,
        admission: CommandAdmission,
        owner: InputOwner,
        reducer: CommandReducer,
        context: LiveContext,
        eligibility: Eligibility,
    }

    fn fixture(editable: Fact<bool>) -> Result<Fixture, String> {
        fixture_with_policy(editable, false)
    }

    fn fixture_with_policy(editable: Fact<bool>, detached: bool) -> Result<Fixture, String> {
        let (sink, receiver) = EventSink::bounded(4, || {});
        let scope = Scope {
            provider: Some(ProviderInstanceId::FIRST),
            process: Some(ProcessIncarnation::FIRST),
            window: Some(WindowIncarnation::FIRST),
            root: Some(RootIncarnation::FIRST),
            document: Some(DocumentGeneration::FIRST),
            focus: Some(FocusGeneration::FIRST),
            ..Scope::session(SessionId::FIRST)
        };
        let context = LiveContext {
            resolved: ScopeState {
                scope,
                object: None,
                revision: None,
                text_revision: None,
            },
            permission: Permission::Granted,
            sensitivity: Sensitivity::Ordinary,
            editable,
            health: ProviderHealth::Healthy,
        };
        let profile = CommandProfile::inherited(1, KeyboardSettings::default()).checked()?;
        let admission = if detached {
            CommandAdmission::new_fixture(sink.clone(), profile)
        } else {
            CommandAdmission::new(sink.clone(), profile)
        }
        .checked()?;
        let owner = admission.claim_input_owner().checked()?;
        let reducer = admission.claim_reducer().checked()?;
        let prep = admission.begin_prepare().checked()?;
        sink.publish_live_contexts(0, &[context]).checked()?;
        let lease = sink.live_lease(ProviderInstanceId::FIRST).checked()?;
        let eligibility = Eligibility {
            observed_at: Instant::now(),
            lease,
            native: NativeWitness {
                input_epoch: 1,
                layout_revision: 1,
                scope,
            },
            document_epoch: sink.document_epoch().current(),
            mode: ReaderMode::BrowseDocument,
            composition: Composition::Idle,
            output: OutputAvailability::Usable,
            expires_at: lease.expires_at,
        };
        admission.publish(prep, eligibility).checked()?;
        Ok(Fixture {
            sink,
            _receiver: receiver,
            admission,
            owner,
            reducer,
            context,
            eligibility,
        })
    }

    fn rearm(f: &mut Fixture) -> Result<(), String> {
        let prep = f.admission.begin_prepare().checked()?;
        f.eligibility.native.input_epoch += 1;
        f.eligibility.observed_at = Instant::now();
        f.admission.publish(prep, f.eligibility).checked()?;
        Ok(())
    }

    fn input(f: &Fixture, key: Key, code: u32, down: bool) -> NativeInput {
        NativeInput {
            physical: PhysicalKey {
                device: Some(1),
                code,
                side: KeySide::Unspecified,
            },
            logical: KeyEvent::new(key, Modifiers::none(), down),
            authority: NativeAuthority::Current(f.eligibility.native),
            origin: InputOrigin::Physical,
            system: SystemGesture::Eligible,
            composition: Composition::Idle,
            context_transition: false,
            modifier_local: true,
        }
    }

    fn committed(decision: InputDecision) -> Result<(CommandId, PairId), String> {
        if let InputDecision::ConsumeCommand { command, pair } = decision {
            Ok((command, pair))
        } else {
            Err(format!("expected commit, got {decision:?}"))
        }
    }

    #[test]
    fn commit_and_disarm_preserve_owned_release_and_terminal() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let down = input(&f, Key::Alpha('H'), 1, true);
        let (id, pair) = committed(f.owner.offer(&down))?;
        assert_eq!(f.admission.occupied(), 1);
        f.admission.emergency_stop();
        let mut repeat = input(&f, Key::Alpha('H'), 1, true);
        repeat.logical.is_repeat = true;
        assert_eq!(f.owner.offer(&repeat), InputDecision::ConsumeLocal(pair));
        let up = input(&f, Key::Alpha('H'), 1, false);
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        assert!(f.reducer.take_next().is_none());
        let terminal = f.admission.take_terminal().checked()?;
        assert_eq!(terminal.id, id);
        assert_eq!(terminal.outcome, TerminalOutcome::CancelledStop);
        assert!(f.admission.take_terminal().is_none());
        assert_eq!(f.admission.occupied(), 0);
        assert!(!f.admission.pairing_uncertain());
        Ok(())
    }

    #[test]
    fn passed_down_remains_passed_during_rearm() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        f.admission.disarm();
        let down = input(&f, Key::Alpha('H'), 1, true);
        assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
        rearm(&mut f)?;
        let mut repeat = input(&f, Key::Alpha('H'), 1, true);
        repeat.logical.is_repeat = true;
        assert!(matches!(f.owner.offer(&repeat), InputDecision::Pass(_)));
        let up = input(&f, Key::Alpha('H'), 1, false);
        assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
        assert_eq!(f.admission.occupied(), 0);
        let down = input(&f, Key::Alpha('H'), 1, true);
        let _ = committed(f.owner.offer(&down))?;
        Ok(())
    }

    #[test]
    fn delayed_address_bar_transition_passes_h123() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let mut shortcut = input(&f, Key::Alpha('L'), 55, true);
        shortcut.logical.modifiers.ctrl = true;
        assert!(matches!(f.owner.offer(&shortcut), InputDecision::Pass(_)));
        assert_eq!(f.admission.activation_state(), ActivationState::Disarmed);
        for (key, code) in [
            (Key::Alpha('H'), 1),
            (Key::Digit(1), 2),
            (Key::Digit(2), 3),
            (Key::Digit(3), 4),
        ] {
            let down = input(&f, key, code, true);
            let up = input(&f, key, code, false);
            assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
            assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
        }
        assert_eq!(f.admission.occupied(), 0);
        // Portable input disposition only, not native browser text evidence.
        Ok(())
    }

    #[test]
    fn unknown_editability_and_composition_never_authorize_quick_key() -> Result<(), String> {
        for editable in [Fact::Unknown, Fact::Known(true)] {
            let mut f = fixture(editable)?;
            let down = input(&f, Key::Alpha('H'), 1, true);
            assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
            assert_eq!(f.admission.occupied(), 0);
        }
        let mut f = fixture(Fact::Known(false))?;
        let mut down = input(&f, Key::Alpha('H'), 1, true);
        down.composition = Composition::Active;
        assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
        assert_eq!(f.admission.activation_state(), ActivationState::Disarmed);
        assert_eq!(f.admission.occupied(), 0);
        Ok(())
    }

    #[test]
    fn c1_generation_change_cancels_pending_without_losing_pair() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let down = input(&f, Key::Alpha('H'), 1, true);
        let (id, pair) = committed(f.owner.offer(&down))?;
        let mut changed = f.context;
        changed.resolved.scope.focus = FocusGeneration::FIRST.checked_next();
        f.sink
            .publish_live_contexts(f.eligibility.lease.generation, &[changed])
            .checked()?;
        assert!(f.reducer.take_next().is_none());
        let terminal = f.admission.take_terminal().checked()?;
        assert_eq!(terminal.id, id);
        assert_eq!(terminal.outcome, TerminalOutcome::CancelledStale);
        let up = input(&f, Key::Alpha('H'), 1, false);
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        let down = input(&f, Key::Alpha('H'), 1, true);
        assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
        assert_eq!(f.admission.occupied(), 0);
        Ok(())
    }

    #[test]
    fn contended_lane_passes_new_down_but_drains_owned_up() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let down = input(&f, Key::Alpha('H'), 1, true);
        let (_, pair) = committed(f.owner.offer(&down))?;
        let other = input(&f, Key::Alpha('H'), 2, true);
        let up = input(&f, Key::Alpha('H'), 1, false);
        let admission = f.admission.clone();
        let _hold = admission.lock_state();
        assert_eq!(f.owner.offer(&other), InputDecision::Pass(PassReason::Busy));
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        admission.emergency_stop();
        assert_eq!(admission.activation_state(), ActivationState::Stopped);
        Ok(())
    }

    #[test]
    fn changed_witness_on_contended_release_revokes_old_authority() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let down = input(&f, Key::Alpha('H'), 0, true);
        let (_, pair) = committed(f.owner.offer(&down))?;
        let mut up = input(&f, Key::Alpha('H'), 0, false);
        let mut changed = f.eligibility.native;
        changed.layout_revision += 1;
        up.authority = NativeAuthority::Current(changed);
        let admission = f.admission.clone();
        let hold = admission.lock_state();
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        assert_eq!(admission.activation_state(), ActivationState::Disarmed);
        drop(hold);
        assert_eq!(admission.cancel_queued(), 1);
        assert_eq!(
            admission.take_terminal().checked()?.outcome,
            TerminalOutcome::CancelledStale
        );
        assert!(!admission.pairing_uncertain());
        assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
        Ok(())
    }

    #[test]
    fn first_witness_under_contention_cannot_leave_unverified_activation_armed(
    ) -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let down = input(&f, Key::Alpha('H'), 1, true);
        let admission = f.admission.clone();
        let hold = admission.lock_state();
        assert_eq!(f.owner.offer(&down), InputDecision::Pass(PassReason::Busy));
        drop(hold);
        assert_eq!(admission.activation_state(), ActivationState::Disarmed);
        assert_eq!(admission.occupied(), 0);
        Ok(())
    }

    #[test]
    fn only_one_reducer_can_claim_command_consumption() -> Result<(), String> {
        let f = fixture(Fact::Known(false))?;
        assert!(matches!(
            f.admission.claim_reducer(),
            Err(ActivationError::OwnerAlreadyClaimed)
        ));
        Ok(())
    }

    #[test]
    fn repeat_uses_renewed_snapshot_without_rebinding_initial_intent() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let down = input(&f, Key::Alpha('H'), 1, true);
        let (_, pair) = committed(f.owner.offer(&down))?;
        let original = f.reducer.take_next().checked()?;
        let prep = original.intent().snapshot.preparation;
        let mut renewed = f.eligibility;
        renewed.observed_at = Instant::now();
        f.admission.publish(prep, renewed).checked()?;
        let mut repeat = input(&f, Key::Alpha('H'), 1, true);
        repeat.logical.is_repeat = true;
        let (_, repeat_pair) = committed(f.owner.offer(&repeat))?;
        assert_eq!(pair, repeat_pair);
        let next = f.reducer.take_next().checked()?;
        assert!(next.intent().repeat);
        assert_eq!(
            next.intent().snapshot.eligibility.observed_at,
            renewed.observed_at
        );
        assert_eq!(
            original.intent().snapshot.eligibility.observed_at,
            f.eligibility.observed_at
        );
        original.finish(TerminalOutcome::Completed).checked()?;
        next.finish(TerminalOutcome::Completed).checked()?;
        let up = input(&f, Key::Alpha('H'), 1, false);
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        Ok(())
    }

    #[test]
    fn reporting_activation_checks_c1_revocation() -> Result<(), String> {
        let f = fixture(Fact::Known(false))?;
        assert_eq!(f.admission.activation_state(), ActivationState::Armed);
        let mut changed = f.context;
        changed.resolved.scope.focus = changed
            .resolved
            .scope
            .focus
            .and_then(|focus| focus.checked_next());
        f.sink
            .publish_live_contexts(f.eligibility.lease.generation, &[changed])
            .checked()?;
        assert_eq!(f.admission.activation_state(), ActivationState::Disarmed);
        Ok(())
    }

    #[test]
    fn full_command_lane_passes_new_down_and_emergency_remains_independent() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        for n in 1..=MAX_COMMANDS as u32 {
            let down = input(&f, Key::Alpha('H'), n, true);
            let up = input(&f, Key::Alpha('H'), n, false);
            let (_, pair) = committed(f.owner.offer(&down))?;
            assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        }
        let down = input(&f, Key::Alpha('H'), 100, true);
        assert_eq!(f.owner.offer(&down), InputDecision::Pass(PassReason::Full));
        f.admission.emergency_stop();
        assert_eq!(f.admission.cancel_queued(), MAX_COMMANDS);
        let mut count = 0;
        while let Some(terminal) = f.admission.take_terminal() {
            assert_eq!(terminal.outcome, TerminalOutcome::CancelledStop);
            count += 1;
        }
        assert_eq!(count, MAX_COMMANDS);
        assert_eq!(f.admission.occupied(), 0);
        Ok(())
    }

    #[test]
    fn failed_rearm_and_forged_extended_lease_rejected() -> Result<(), String> {
        let f = fixture(Fact::Known(false))?;
        let prep = f.admission.begin_prepare().checked()?;
        f.admission.disarm();
        assert_eq!(
            f.admission.publish(prep, f.eligibility),
            Err(ActivationError::Stale)
        );
        let prep = f.admission.begin_prepare().checked()?;
        let mut invalid = f.eligibility;
        invalid.observed_at = Instant::now();
        invalid.native.input_epoch += 1;
        invalid.lease.expires_at += std::time::Duration::from_secs(10);
        assert_eq!(
            f.admission.publish(prep, invalid),
            Err(ActivationError::Stale)
        );
        assert_eq!(f.admission.activation_state(), ActivationState::Preparing);
        Ok(())
    }

    #[test]
    fn injected_release_cannot_clear_physical_pair() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let down = input(&f, Key::Alpha('H'), 1, true);
        let (_, pair) = committed(f.owner.offer(&down))?;
        let mut up = input(&f, Key::Alpha('H'), 1, false);
        up.origin = InputOrigin::Injected;
        assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
        assert_eq!(f.owner.held_owned(), 1);
        up.origin = InputOrigin::Physical;
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        assert_eq!(f.owner.held_owned(), 0);
        Ok(())
    }

    #[test]
    fn abandoned_running_command_has_one_unknown_terminal_after_dispatch() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let down = input(&f, Key::Alpha('H'), 1, true);
        let (id, _) = committed(f.owner.offer(&down))?;
        let mut work = f.reducer.take_next().checked()?;
        work.note_native_dispatch();
        drop(work);
        let terminal = f.admission.take_terminal().checked()?;
        assert_eq!(terminal.id, id);
        assert_eq!(terminal.outcome, TerminalOutcome::OutcomeUnknown);
        assert!(f.admission.take_terminal().is_none());
        Ok(())
    }

    #[test]
    fn profile_change_invalidates_old_modifier_ownership_for_new_chords() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let modifier = input(&f, Key::Insert, 50, true);
        let InputDecision::ConsumeLocal(pair) = f.owner.offer(&modifier) else {
            return Err("expected reader modifier ownership".into());
        };
        f.admission
            .replace_profile(CommandProfile::inherited(2, KeyboardSettings::default()).checked()?)
            .checked()?;
        rearm(&mut f)?;
        let mut down = input(&f, Key::Alpha('T'), 1, true);
        down.logical.modifiers.insert = true;
        assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
        let up = input(&f, Key::Insert, 50, false);
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        Ok(())
    }

    #[test]
    fn exactly_one_lane_per_session() -> Result<(), String> {
        let f = fixture(Fact::Known(false))?;
        assert!(f.sink.command_admission().is_some());
        assert!(matches!(
            CommandAdmission::new(
                f.sink.clone(),
                CommandProfile::inherited(1, KeyboardSettings::default()).checked()?
            ),
            Err(LaneError::AlreadyRegistered)
        ));
        Ok(())
    }

    #[test]
    fn old_capture_cannot_rearm() -> Result<(), String> {
        let f = fixture(Fact::Known(false))?;
        let prep = f.admission.begin_prepare().checked()?;
        let mut old = f.eligibility;
        old.observed_at = Instant::now();
        assert_eq!(f.admission.publish(prep, old), Err(ActivationError::Stale));
        Ok(())
    }

    #[test]
    fn stop_before_commit_aborts_but_after_commit_preserves_pair() -> Result<(), String> {
        for stop_after in [false, true] {
            let mut f = fixture(Fact::Known(false))?;
            let admission = f.admission.clone();
            f.owner.commit_probe = Some(Box::new(move |after| {
                if after == stop_after {
                    admission.emergency_stop();
                }
            }));
            let down = input(&f, Key::Alpha('H'), 1, true);
            let up = input(&f, Key::Alpha('H'), 1, false);
            let result = f.owner.offer(&down);
            if stop_after {
                let (id, pair) = committed(result)?;
                assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
                assert_eq!(f.admission.cancel_queued(), 1);
                assert_eq!(f.admission.take_terminal().checked()?.id, id);
            } else {
                assert!(matches!(result, InputDecision::Pass(_)));
                assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
            }
            assert_eq!(f.admission.occupied(), 0);
            assert!(f.admission.take_terminal().is_none());
        }
        Ok(())
    }

    #[test]
    fn generation_change_during_reservation_aborts() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let sink = f.sink.clone();
        let generation = f.eligibility.lease.generation;
        let mut changed = f.context;
        changed.resolved.scope.focus = FocusGeneration::FIRST.checked_next();
        f.owner.commit_probe = Some(Box::new(move |after| {
            if !after {
                assert!(sink.publish_live_contexts(generation, &[changed]).is_ok());
            }
        }));
        let down = input(&f, Key::Alpha('H'), 1, true);
        assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
        assert_eq!(f.admission.occupied(), 0);
        Ok(())
    }

    fn request_meta(f: &Fixture) -> Result<RequestMeta, String> {
        Ok(RequestMeta {
            id: RequestId::FIRST,
            scope: f.context.resolved.scope,
            target: RequestTarget::Window,
            required_match: ScopeMatch::Focus,
            revision: None,
            text_revision: None,
            deadline: f
                .sink
                .native_broker()
                .deadline_after(std::time::Duration::from_secs(1))
                .checked()?,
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
    fn native_bridge_preserves_original_authority_and_terminal() -> Result<(), String> {
        for revoked in [false, true] {
            let mut f = fixture(Fact::Known(false))?;
            let broker = f.sink.native_broker();
            let owner = broker.register_owner(ProviderInstanceId::FIRST).checked()?;
            let down = input(&f, Key::Alpha('H'), 1, true);
            let (id, _) = committed(f.owner.offer(&down))?;
            let mut work = f.reducer.take_next().checked()?;
            work.submit_native(request_meta(&f)?, NativeOperation::Query)
                .checked()?;
            assert_eq!(f.admission.occupied(), 1);
            assert_eq!(work.poll_native().checked()?, None);
            let result = owner
                .query(
                    RequestId::FIRST,
                    f.context,
                    CapabilityState::Supported,
                    |_| {
                        (
                            f.context,
                            Usage {
                                items: 1,
                                bytes: 4,
                                depth: 1,
                            },
                            QueryResult::Complete {
                                facts: 7u32,
                                revision: None,
                            },
                        )
                    },
                )
                .checked()?;
            assert!(matches!(result, QueryResult::Complete { facts: 7, .. }));
            assert_eq!(
                broker.take_terminal(ProviderInstanceId::FIRST, RequestId::FIRST),
                Err(ErrorCode::Stale)
            );
            assert_eq!(
                work.poll_native().checked()?,
                Some(RequestTerminal::QueryComplete)
            );
            assert_eq!(work.poll_native(), Err(ErrorCode::Stale));
            assert_eq!(f.admission.occupied(), 1);
            assert!(f.admission.take_terminal().is_none());
            assert_eq!(
                work.submit_native(request_meta(&f)?, NativeOperation::Query),
                Err(ErrorCode::Stale)
            );
            if revoked {
                f.admission.disarm();
            }
            work.finish(TerminalOutcome::Completed).checked()?;
            let terminal = f.admission.take_terminal().checked()?;
            assert_eq!(terminal.id, id);
            assert_eq!(
                terminal.native,
                Some(NativeTerminalRecord {
                    provider: ProviderInstanceId::FIRST,
                    request: RequestId::FIRST,
                    operation: NativeOperation::Query,
                    terminal: Some(RequestTerminal::QueryComplete),
                })
            );
            assert_eq!(
                terminal.outcome,
                if revoked {
                    TerminalOutcome::CancelledStale
                } else {
                    TerminalOutcome::Completed
                }
            );
            assert!(f.admission.take_terminal().is_none());
            assert_eq!(broker.outstanding(ProviderInstanceId::FIRST).checked()?, 0);
        }
        Ok(())
    }

    #[test]
    fn native_bridge_disarm_before_dispatch_and_during_query() -> Result<(), String> {
        for during in [false, true] {
            let mut f = fixture(Fact::Known(false))?;
            let broker = f.sink.native_broker();
            let owner = broker.register_owner(ProviderInstanceId::FIRST).checked()?;
            let down = input(&f, Key::Alpha('H'), 1, true);
            let (id, _) = committed(f.owner.offer(&down))?;
            let mut work = f.reducer.take_next().checked()?;
            work.submit_native(request_meta(&f)?, NativeOperation::Query)
                .checked()?;
            if !during {
                f.admission.disarm();
            }
            let mut invoked = false;
            let result = owner.query(
                RequestId::FIRST,
                f.context,
                CapabilityState::Supported,
                |_| {
                    invoked = true;
                    f.admission.disarm();
                    (
                        f.context,
                        Usage {
                            items: 1,
                            bytes: 4,
                            depth: 1,
                        },
                        QueryResult::Complete {
                            facts: 7u32,
                            revision: None,
                        },
                    )
                },
            );
            assert!(result.is_err());
            assert_eq!(invoked, during);
            assert!(work.poll_native().checked()?.is_some());
            let terminal = f.admission.take_terminal().checked()?;
            assert_eq!(terminal.id, id);
            assert_eq!(
                terminal.outcome,
                if during {
                    TerminalOutcome::OutcomeUnknown
                } else {
                    TerminalOutcome::CancelledStale
                }
            );
            assert!(f.admission.take_terminal().is_none());
        }
        Ok(())
    }

    #[test]
    fn abandoned_pending_native_request_retires_without_claiming_effect() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let broker = f.sink.native_broker();
        let _owner = broker.register_owner(ProviderInstanceId::FIRST).checked()?;
        let down = input(&f, Key::Alpha('H'), 1, true);
        let (id, pair) = committed(f.owner.offer(&down))?;
        let mut work = f.reducer.take_next().checked()?;
        work.submit_native(request_meta(&f)?, NativeOperation::Query)
            .checked()?;
        drop(work);
        let terminal = f.reducer.take_terminal().checked()?;
        assert_eq!(terminal.id, id);
        assert_eq!(terminal.outcome, TerminalOutcome::CancelledBeforeExecution);
        assert_eq!(
            terminal.native.and_then(|n| n.terminal),
            Some(RequestTerminal::CancelledBeforeDispatch)
        );
        assert_eq!(broker.outstanding(ProviderInstanceId::FIRST).checked()?, 0);
        assert_eq!(f.admission.occupied(), 0);
        assert!(!f.sink.is_closed());
        let up = input(&f, Key::Alpha('H'), 1, false);
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        Ok(())
    }

    #[test]
    fn abandoned_inflight_request_keeps_broker_charge_until_return() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let broker = f.sink.native_broker();
        let owner = broker.register_owner(ProviderInstanceId::FIRST).checked()?;
        let down = input(&f, Key::Alpha('H'), 1, true);
        let (id, _) = committed(f.owner.offer(&down))?;
        let mut work = f.reducer.take_next().checked()?;
        work.submit_native(request_meta(&f)?, NativeOperation::Query)
            .checked()?;
        let result = owner.query(
            RequestId::FIRST,
            f.context,
            CapabilityState::Supported,
            |_| {
                // Drop the coordinator from a different thread only once the
                // native owner has entered the provider operation.
                assert!(std::thread::spawn(move || drop(work)).join().is_ok());
                assert!(f.sink.is_closed());
                assert_eq!(broker.outstanding(ProviderInstanceId::FIRST), Ok(1));
                assert!(broker
                    .reserved_bytes(ProviderInstanceId::FIRST)
                    .is_ok_and(|n| n > 0));
                (
                    f.context,
                    Usage {
                        items: 1,
                        bytes: 4,
                        depth: 1,
                    },
                    QueryResult::Complete {
                        facts: 7u32,
                        revision: None,
                    },
                )
            },
        );
        assert!(result.is_err());
        let terminal = f.reducer.take_terminal().checked()?;
        assert_eq!(terminal.id, id);
        assert_eq!(terminal.outcome, TerminalOutcome::OutcomeUnknown);
        assert!(matches!(
            terminal.native.and_then(|r| r.terminal),
            Some(RequestTerminal::OutcomeUnknown(_))
        ));
        assert_eq!(broker.outstanding(ProviderInstanceId::FIRST).checked()?, 0);
        assert_eq!(
            broker.reserved_bytes(ProviderInstanceId::FIRST).checked()?,
            0
        );
        assert!(f.reducer.take_terminal().is_none());
        Ok(())
    }

    fn native_focus_fixture() -> Result<(Fixture, SourceRef), String> {
        let mut f = fixture(Fact::Known(false))?;
        f.admission.disarm();
        let scope = f.context.resolved.scope;
        let target = ObjectRef {
            scope: ObjectScope {
                session: scope.session,
                provider: scope.provider.checked()?,
                process: scope.process.checked()?,
                window: scope.window.checked()?,
                root: scope.root,
                generation: ObjectGeneration::FIRST,
            },
            token: ObjectToken::FIRST,
        };
        f.context.resolved.object = Some(target);
        f.context.resolved.revision = Some(RevisionRef {
            object: target,
            revision: Revision::FIRST,
        });
        let generation = f
            .sink
            .publish_live_contexts(f.eligibility.lease.generation, &[f.context])
            .checked()?;
        f.eligibility.lease = f.sink.live_lease(ProviderInstanceId::FIRST).checked()?;
        f.eligibility.expires_at = f.eligibility.lease.expires_at;
        f.eligibility.document_epoch = f.sink.document_epoch().current();
        f.eligibility.mode = ReaderMode::NativeFocus;
        let source = SourceRef {
            session: scope.session,
            provider: scope.provider,
            source: SourceId::FIRST,
        };
        f.sink.register_live_source(generation, source).checked()?;
        rearm(&mut f)?;
        Ok((f, source))
    }

    fn commit_focus(f: &mut Fixture) -> Result<CommandWork, String> {
        let modifier = input(f, Key::Insert, 50, true);
        assert!(matches!(
            f.owner.offer(&modifier),
            InputDecision::ConsumeLocal(_)
        ));
        let mut down = input(f, Key::Tab, 1, true);
        down.logical.modifiers.insert = true;
        let (_, pair) = committed(f.owner.offer(&down))?;
        let up = input(f, Key::Tab, 1, false);
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        let up = input(f, Key::Insert, 50, false);
        assert!(matches!(f.owner.offer(&up), InputDecision::ConsumeLocal(_)));
        let work = f.reducer.take_next().checked()?;
        assert_eq!(work.intent().command, &Command::SayCurrentFocus);
        Ok(work)
    }

    fn typed_role(source: SourceRef) -> crate::native_requests::CommandQueryFacts {
        crate::native_requests::CommandQueryFacts::Role(ProviderFact {
            source,
            provider_kind: ProviderKind::Application,
            capability: Capability::Role,
            fact: Fact::Known(okur_core::Role::Button),
        })
    }

    fn typed_name(source: SourceRef, name: String) -> crate::native_requests::CommandQueryFacts {
        crate::native_requests::CommandQueryFacts::Name(ProviderFact {
            source,
            provider_kind: ProviderKind::Application,
            capability: Capability::Name,
            fact: Fact::Known(name),
        })
    }

    #[test]
    fn typed_focus_route_two_requests_share_original_authority_and_charges() -> Result<(), String> {
        let (mut f, source) = native_focus_fixture()?;
        let broker = f.sink.native_broker();
        let owner = broker.register_owner(ProviderInstanceId::FIRST).checked()?;
        // A pre-existing explicit ID occupies the same high-water mark.
        let mut meta = request_meta(&f)?;
        meta.id = RequestId::FIRST.checked_next().checked()?;
        broker
            .submit(
                f.eligibility.lease.generation,
                meta.clone(),
                NativeOperation::Query,
            )
            .checked()?;
        broker
            .cancel(ProviderInstanceId::FIRST, meta.id)
            .checked()?;
        assert_eq!(
            broker
                .take_terminal(ProviderInstanceId::FIRST, meta.id)
                .checked()?,
            Some(RequestTerminal::CancelledBeforeDispatch)
        );
        let work = commit_focus(&mut f)?;
        let id = work.id();
        let mut route = work.begin_focus_read().checked()?;
        let first = owner.pending_command_request().checked()?.checked()?;
        assert!(first.typed_query);
        assert_eq!(first.command_id, id);
        assert_eq!(first.request.id, meta.id.checked_next().checked()?);
        assert_eq!(first.request.capability, Capability::Role);
        assert_eq!(
            first.request.target,
            RequestTarget::Object(f.context.resolved.object.checked()?)
        );
        assert_eq!(first.request.revision, f.context.resolved.revision);
        assert_eq!(first.original_generation, f.eligibility.lease.generation);
        assert_eq!(
            route.poll(|_, _| Err(ErrorCode::Fault)).checked()?,
            FocusReadPoll::Pending
        );
        // The older generic native query cannot claim this typed request.
        assert!(owner
            .query(
                first.request.id,
                f.context,
                CapabilityState::Supported,
                |_| (
                    f.context,
                    Usage {
                        items: 1,
                        bytes: 4,
                        depth: 1
                    },
                    QueryResult::Complete {
                        facts: 1u32,
                        revision: f.context.resolved.revision
                    }
                )
            )
            .is_err());
        owner
            .query_command(
                first.request.id,
                f.context,
                CapabilityState::Supported,
                |_| {
                    (
                        f.context,
                        Usage {
                            items: 1,
                            bytes: 1024,
                            depth: 1,
                        },
                        QueryResult::Complete {
                            facts: typed_role(source),
                            revision: f.context.resolved.revision,
                        },
                    )
                },
            )
            .checked()?;
        assert!(broker
            .take_terminal(ProviderInstanceId::FIRST, first.request.id)
            .is_err());
        assert_eq!(
            route.poll(|_, _| Err(ErrorCode::Fault)).checked()?,
            FocusReadPoll::Progress
        );
        // First result is still charged while the second is in flight.
        assert_eq!(broker.outstanding(ProviderInstanceId::FIRST).checked()?, 2);
        assert_eq!(f.admission.occupied(), 1);
        let second = owner.pending_command_request().checked()?.checked()?;
        assert_eq!(
            second.request.id,
            first.request.id.checked_next().checked()?
        );
        assert_eq!(second.request.capability, Capability::Name);
        assert_eq!(second.request.target, first.request.target);
        assert_eq!(second.request.scope, first.request.scope);
        assert_eq!(second.request.deadline, first.request.deadline);
        assert_eq!(second.request.revision, first.request.revision);
        owner
            .query_command(
                second.request.id,
                f.context,
                CapabilityState::Supported,
                |_| {
                    (
                        f.context,
                        Usage {
                            items: 1,
                            bytes: 1024,
                            depth: 1,
                        },
                        QueryResult::Complete {
                            facts: typed_name(source, "Fixture button".into()),
                            revision: f.context.resolved.revision,
                        },
                    )
                },
            )
            .checked()?;
        let mut invoked = 0;
        assert_eq!(
            route
                .poll(|role, name| {
                    invoked += 1;
                    assert_eq!(role.fact, Fact::Known(okur_core::Role::Button));
                    assert_eq!(name.fact, Fact::Known("Fixture button".into()));
                    assert_eq!(broker.outstanding(ProviderInstanceId::FIRST), Ok(2));
                    Ok(())
                })
                .checked()?,
            FocusReadPoll::Finished(TerminalOutcome::Completed)
        );
        assert_eq!(invoked, 1);
        assert_eq!(broker.outstanding(ProviderInstanceId::FIRST).checked()?, 0);
        assert_eq!(
            broker.reserved_bytes(ProviderInstanceId::FIRST).checked()?,
            0
        );
        let record = f.reducer.take_terminal().checked()?;
        assert_eq!(record.id, id);
        assert_eq!(
            record.scalar_queries,
            [
                Some(ScalarQueryRecord {
                    request: first.request.id,
                    capability: Capability::Role,
                    source: Some(source),
                    outcome: ScalarQueryOutcome::Complete
                }),
                Some(ScalarQueryRecord {
                    request: second.request.id,
                    capability: Capability::Name,
                    source: Some(source),
                    outcome: ScalarQueryOutcome::Complete
                }),
            ]
        );
        assert_eq!(record.outcome, TerminalOutcome::Completed);
        assert_eq!(f.admission.occupied(), 0);
        assert!(f.reducer.take_terminal().is_none());
        assert!(route.poll(|_, _| Err(ErrorCode::Fault)).is_err());
        Ok(())
    }

    #[test]
    fn typed_focus_route_does_not_deliver_revoked_facts() -> Result<(), String> {
        for before_second in [true, false] {
            let (mut f, source) = native_focus_fixture()?;
            let broker = f.sink.native_broker();
            let owner = broker.register_owner(ProviderInstanceId::FIRST).checked()?;
            let work = commit_focus(&mut f)?;
            let mut route = work.begin_focus_read().checked()?;
            let first = owner.pending_command_request().checked()?.checked()?;
            owner
                .query_command(
                    first.request.id,
                    f.context,
                    CapabilityState::Supported,
                    |_| {
                        (
                            f.context,
                            Usage {
                                items: 1,
                                bytes: 1024,
                                depth: 1,
                            },
                            QueryResult::Complete {
                                facts: typed_role(source),
                                revision: f.context.resolved.revision,
                            },
                        )
                    },
                )
                .checked()?;
            if !before_second {
                assert_eq!(
                    route.poll(|_, _| Err(ErrorCode::Fault)).checked()?,
                    FocusReadPoll::Progress
                );
                let second = owner.pending_command_request().checked()?.checked()?;
                owner
                    .query_command(
                        second.request.id,
                        f.context,
                        CapabilityState::Supported,
                        |_| {
                            (
                                f.context,
                                Usage {
                                    items: 1,
                                    bytes: 1024,
                                    depth: 1,
                                },
                                QueryResult::Complete {
                                    facts: typed_name(source, "Old scope".into()),
                                    revision: f.context.resolved.revision,
                                },
                            )
                        },
                    )
                    .checked()?;
            }
            // Same object token, different focus incarnation. Native result
            // success is historical, never permission for stale delivery.
            let mut changed = f.context;
            changed.resolved.scope.focus = changed
                .resolved
                .scope
                .focus
                .and_then(|focus| focus.checked_next());
            f.sink
                .publish_live_contexts(f.eligibility.lease.generation, &[changed])
                .checked()?;
            let mut invoked = false;
            assert_eq!(
                route
                    .poll(|_, _| {
                        invoked = true;
                        Ok(())
                    })
                    .checked()?,
                FocusReadPoll::Finished(TerminalOutcome::CancelledStale)
            );
            assert!(!invoked);
            assert_eq!(broker.outstanding(ProviderInstanceId::FIRST).checked()?, 0);
            assert_eq!(
                f.reducer.take_terminal().checked()?.outcome,
                TerminalOutcome::CancelledStale
            );
            assert!(!f.sink.is_closed());
        }
        Ok(())
    }

    #[test]
    fn typed_focus_route_rejects_unregistered_source_wrong_fact_and_oversize() -> Result<(), String>
    {
        for scenario in 0..3 {
            let (mut f, source) = native_focus_fixture()?;
            let broker = f.sink.native_broker();
            let owner = broker.register_owner(ProviderInstanceId::FIRST).checked()?;
            let work = commit_focus(&mut f)?;
            let mut route = work.begin_focus_read().checked()?;
            let first = owner.pending_command_request().checked()?.checked()?;
            let fact = match scenario {
                0 => typed_role(SourceRef {
                    source: source.source.checked_next().checked()?,
                    ..source
                }),
                1 => typed_name(source, "Wrong capability".into()),
                _ => crate::native_requests::CommandQueryFacts::Role(ProviderFact {
                    source,
                    provider_kind: ProviderKind::Application,
                    capability: Capability::Role,
                    fact: Fact::Known(okur_core::Role::Landmark {
                        landmark_type: "x".repeat(8192),
                    }),
                }),
            };
            assert!(owner
                .query_command(
                    first.request.id,
                    f.context,
                    CapabilityState::Supported,
                    |_| (
                        f.context,
                        Usage {
                            items: 1,
                            bytes: 1024,
                            depth: 1
                        },
                        QueryResult::Complete {
                            facts: fact,
                            revision: f.context.resolved.revision
                        }
                    )
                )
                .is_err());
            let mut invoked = false;
            let finished = route
                .poll(|_, _| {
                    invoked = true;
                    Ok(())
                })
                .checked()?;
            assert!(matches!(
                finished,
                FocusReadPoll::Finished(TerminalOutcome::CancelledStale | TerminalOutcome::Failed)
            ));
            assert!(!invoked);
            assert_eq!(broker.outstanding(ProviderInstanceId::FIRST).checked()?, 0);
            let record = f.reducer.take_terminal().checked()?;
            assert!(record
                .scalar_queries
                .first()
                .and_then(|step| *step)
                .is_some_and(|step| matches!(step.outcome, ScalarQueryOutcome::Rejected(_))));
            assert!(record.scalar_queries.get(1).is_some_and(Option::is_none));
        }
        Ok(())
    }

    #[test]
    fn abandoned_second_typed_query_releases_first_delivery_and_pending_charge(
    ) -> Result<(), String> {
        let (mut f, source) = native_focus_fixture()?;
        let broker = f.sink.native_broker();
        let owner = broker.register_owner(ProviderInstanceId::FIRST).checked()?;
        let work = commit_focus(&mut f)?;
        let mut route = work.begin_focus_read().checked()?;
        let first = owner.pending_command_request().checked()?.checked()?;
        owner
            .query_command(
                first.request.id,
                f.context,
                CapabilityState::Supported,
                |_| {
                    (
                        f.context,
                        Usage {
                            items: 1,
                            bytes: 1024,
                            depth: 1,
                        },
                        QueryResult::Complete {
                            facts: typed_role(source),
                            revision: f.context.resolved.revision,
                        },
                    )
                },
            )
            .checked()?;
        assert_eq!(
            route.poll(|_, _| Err(ErrorCode::Fault)).checked()?,
            FocusReadPoll::Progress
        );
        assert_eq!(broker.outstanding(ProviderInstanceId::FIRST).checked()?, 2);
        drop(route);
        assert_eq!(broker.outstanding(ProviderInstanceId::FIRST).checked()?, 0);
        let record = f.reducer.take_terminal().checked()?;
        assert_eq!(record.outcome, TerminalOutcome::CancelledBeforeExecution);
        assert!(record
            .scalar_queries
            .first()
            .and_then(|s| *s)
            .is_some_and(|s| s.outcome == ScalarQueryOutcome::Complete));
        assert!(record
            .scalar_queries
            .get(1)
            .and_then(|s| *s)
            .is_some_and(|s| s.outcome == ScalarQueryOutcome::CancelledBeforeDispatch));
        assert!(!f.sink.is_closed());
        Ok(())
    }

    #[tokio::test]
    async fn native_owner_discovers_and_wakes_on_command_terminal() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let broker = f.sink.native_broker();
        let owner = broker.register_owner(ProviderInstanceId::FIRST).checked()?;
        assert!(owner.pending_command_request().checked()?.is_none());
        let down = input(&f, Key::Alpha('H'), 1, true);
        let (id, _) = committed(f.owner.offer(&down))?;
        f.admission.wait_for_commands().await;
        let mut work = f.reducer.take_next().checked()?;
        work.submit_native(request_meta(&f)?, NativeOperation::Query)
            .checked()?;
        let pending = owner.pending_command_request().checked()?.checked()?;
        assert_eq!(pending.command_id, id);
        assert_eq!(pending.command, work.intent().command);
        assert_eq!(pending.original_generation, f.eligibility.lease.generation);
        assert_eq!(pending.request.id, RequestId::FIRST);
        assert_eq!(pending.operation, NativeOperation::Query);
        let admission = f.admission.clone();
        let mut waiting = std::pin::pin!(admission.wait_for_commands());
        tokio::select! {
            biased;
            _ = &mut waiting => return Err("unexpected wake before native terminal".into()),
            _ = std::future::ready(()) => {}
        }
        let result = owner
            .query(
                pending.request.id,
                f.context,
                CapabilityState::Supported,
                |_| {
                    (
                        f.context,
                        Usage {
                            items: 1,
                            bytes: 4,
                            depth: 1,
                        },
                        QueryResult::Complete {
                            facts: 7u32,
                            revision: None,
                        },
                    )
                },
            )
            .checked()?;
        assert!(matches!(result, QueryResult::Complete { facts: 7, .. }));
        tokio::time::timeout(std::time::Duration::from_secs(1), &mut waiting)
            .await
            .checked()?;
        assert!(owner.pending_command_request().checked()?.is_none());
        assert_eq!(
            work.poll_native().checked()?,
            Some(RequestTerminal::QueryComplete)
        );
        work.finish(TerminalOutcome::Completed).checked()?;
        assert_eq!(f.reducer.take_terminal().checked()?.id, id);
        Ok(())
    }

    #[tokio::test]
    async fn coalesced_command_wake_preserves_commit_before_and_after_registration(
    ) -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let down = input(&f, Key::Alpha('H'), 1, true);
        let up = input(&f, Key::Alpha('H'), 1, false);
        // Before the reducer registers its waker.
        for _ in 0..2 {
            let (_, pair) = committed(f.owner.offer(&down))?;
            assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        }
        tokio::time::timeout(
            std::time::Duration::from_secs(1),
            f.admission.wait_for_commands(),
        )
        .await
        .checked()?;
        for _ in 0..2 {
            f.reducer
                .take_next()
                .checked()?
                .finish(TerminalOutcome::Completed)
                .checked()?;
        }
        while f.reducer.take_terminal().is_some() {}
        let admission = f.admission.clone();
        // Poll registration deterministically, then publish a new command.
        let mut waiting = std::pin::pin!(admission.wait_for_commands());
        tokio::select! {
            biased;
            _ = &mut waiting => return Err("unexpected extra wake".into()),
            _ = std::future::ready(()) => {}
        }
        let (_, pair) = committed(f.owner.offer(&down))?;
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        tokio::time::timeout(std::time::Duration::from_secs(1), &mut waiting)
            .await
            .checked()?;
        assert!(f.reducer.take_next().is_some());
        // Independent stop also wakes the reducer, without lane capacity.
        f.admission.emergency_stop();
        tokio::time::timeout(
            std::time::Duration::from_secs(1),
            f.admission.wait_for_commands(),
        )
        .await
        .checked()?;
        Ok(())
    }

    #[test]
    fn action_terminal_requires_independent_effect_evidence() -> Result<(), String> {
        for effect_observed in [false, true] {
            let mut f = fixture(Fact::Known(false))?;
            f.admission.disarm();
            let scope = f.context.resolved.scope;
            let target = ObjectRef {
                scope: ObjectScope {
                    session: scope.session,
                    provider: scope.provider.checked()?,
                    process: scope.process.checked()?,
                    window: scope.window.checked()?,
                    root: scope.root,
                    generation: ObjectGeneration::FIRST,
                },
                token: ObjectToken::FIRST,
            };
            f.context.resolved.object = Some(target);
            f.context.resolved.revision = Some(RevisionRef {
                object: target,
                revision: Revision::FIRST,
            });
            f.sink
                .publish_live_contexts(f.eligibility.lease.generation, &[f.context])
                .checked()?;
            f.eligibility.lease = f.sink.live_lease(ProviderInstanceId::FIRST).checked()?;
            f.eligibility.expires_at = f.eligibility.lease.expires_at;
            f.eligibility.document_epoch = f.sink.document_epoch().current();
            rearm(&mut f)?;
            let modifier = input(&f, Key::Insert, 50, true);
            assert!(matches!(
                f.owner.offer(&modifier),
                InputDecision::ConsumeLocal(_)
            ));
            let mut down = input(&f, Key::Delete, 1, true);
            down.logical.modifiers.insert = true;
            down.logical.modifiers.ctrl = true;
            let (id, pair) = committed(f.owner.offer(&down))?;
            let mut work = f.reducer.take_next().checked()?;
            assert_eq!(work.intent().command, &Command::RoutePcToVirtual);
            let broker = f.sink.native_broker();
            let owner = broker.register_owner(ProviderInstanceId::FIRST).checked()?;
            let mut meta = request_meta(&f)?;
            meta.capability = Capability::Focus;
            meta.target = RequestTarget::Object(target);
            meta.revision = f.context.resolved.revision;
            meta.required_match = ScopeMatch::ObjectRevision;
            work.submit_native(meta, NativeOperation::Action)
                .checked()?;
            let mut after = f.context;
            after.resolved.revision = Some(RevisionRef {
                object: target,
                revision: Revision::FIRST.checked_next().checked()?,
            });
            let terminal = owner
                .action(
                    RequestId::FIRST,
                    NativeOperation::Action,
                    f.context,
                    CapabilityState::Supported,
                    ActionAuthorization::Ordinary,
                    |_| {
                        (
                            after,
                            NativeReceipt::ReportedSuccess,
                            effect_observed.then(|| EffectEvidence {
                                request: RequestId::FIRST,
                                target,
                                observed_at: broker.now(),
                                revision: after.resolved.revision,
                                text_revision: None,
                            }),
                        )
                    },
                )
                .checked()?;
            assert_eq!(work.poll_native().checked()?, Some(terminal));
            assert!(matches!(terminal, RequestTerminal::ActionObserved(_)) == effect_observed);
            let record = f.reducer.take_terminal().checked()?;
            assert_eq!(record.id, id);
            assert_eq!(
                record.outcome,
                if effect_observed {
                    TerminalOutcome::Completed
                } else {
                    TerminalOutcome::OutcomeUnknown
                }
            );
            assert_eq!(
                record.native,
                Some(NativeTerminalRecord {
                    provider: ProviderInstanceId::FIRST,
                    request: RequestId::FIRST,
                    operation: NativeOperation::Action,
                    terminal: Some(terminal)
                })
            );
            assert_eq!(broker.outstanding(ProviderInstanceId::FIRST).checked()?, 0);
            assert!(f.reducer.take_terminal().is_none());
            let up = input(&f, Key::Delete, 1, false);
            assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
            let up = input(&f, Key::Insert, 50, false);
            assert!(matches!(f.owner.offer(&up), InputDecision::ConsumeLocal(_)));
        }
        Ok(())
    }

    #[test]
    fn mixed_actual_admission_100k_offers() -> Result<(), String> {
        stress_offers(100)?;
        Ok(())
    }

    #[test]
    #[ignore = "opt-in extended shared command stress"]
    fn extended_command_admission_soak() -> Result<(), String> {
        // Bound the sample allocation per round; 2 million initial downs.
        for _ in 0..20 {
            stress_offers(100)?;
        }
        Ok(())
    }

    fn stress_offers(sessions: usize) -> Result<(), String> {
        let mut samples = Vec::with_capacity(sessions * 1000);
        let mut accepted = 0usize;
        let mut terminals = 0usize;
        let mut passed = 0usize;
        let mut max_occupied = 0;
        let mut charge = 0;
        for _ in 0..sessions {
            let mut f = fixture(Fact::Known(false))?;
            charge = f.admission.charged_bytes();
            for index in 0..1000 {
                if index % 100 == 0 {
                    f.admission.disarm();
                    rearm(&mut f)?;
                }
                let down = input(&f, Key::Alpha('H'), 1, true);
                let up = input(&f, Key::Alpha('H'), 1, false);
                let start = Instant::now();
                let decision = f.owner.offer(&down);
                samples.push(start.elapsed().as_nanos());
                match decision {
                    InputDecision::ConsumeCommand { .. } => accepted += 1,
                    InputDecision::Pass(_) => passed += 1,
                    _ => return Err("unexpected initial disposition".into()),
                }
                assert_eq!(
                    matches!(f.owner.offer(&up), InputDecision::ConsumeLocal(_)),
                    matches!(decision, InputDecision::ConsumeCommand { .. })
                );
                max_occupied = max_occupied.max(f.admission.occupied());
                // Intentionally saturate the lane for part of each cycle.
                if index % 100 >= 80 {
                    for _ in 0..8 {
                        if let Some(work) = f.reducer.take_next() {
                            work.finish(TerminalOutcome::Completed).checked()?;
                        }
                    }
                    while f.admission.take_terminal().is_some() {
                        terminals += 1;
                    }
                }
            }
            f.admission.emergency_stop();
            f.admission.cancel_queued();
            while f.admission.take_terminal().is_some() {
                terminals += 1;
            }
            assert_eq!(f.admission.occupied(), 0);
            assert_eq!(f.owner.held_owned(), 0);
        }
        assert_eq!(accepted + passed, sessions * 1000);
        assert_eq!(accepted, terminals);
        assert!(accepted > 0 && passed > 0);
        samples.sort_unstable();
        let percentile = |p: usize| {
            samples
                .get((samples.len() - 1) * p / 100)
                .copied()
                .checked()
        };
        println!("actual offer timing ns: p50={} p95={} p99={} max={} accepted={} passed={} terminals={} peak_slots={} lane_bytes={}",
            percentile(50)?, percentile(95)?, percentile(99)?, samples.last().checked()?,
            accepted, passed, terminals, max_occupied, charge);
        Ok(())
    }

    #[test]
    fn protected_and_unavailable_context_cannot_capture_canary() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let prep = f.admission.begin_prepare().checked()?;
        let mut invalid = f.eligibility;
        invalid.observed_at = Instant::now();
        invalid.native.input_epoch += 1;
        invalid.lease.context.sensitivity = Sensitivity::Protected;
        assert_eq!(
            f.admission.publish(prep, invalid),
            Err(ActivationError::InvalidContext)
        );
        let mut down = input(&f, Key::Alpha('H'), 1, true);
        down.logical.text = Some('₪');
        let mut up = input(&f, Key::Alpha('H'), 1, false);
        up.logical.text = Some('₪');
        assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
        assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
        assert_eq!(f.admission.occupied(), 0);
        assert!(f.admission.take_terminal().is_none());
        let prep = f.admission.begin_prepare().checked()?;
        let mut muted = f.eligibility;
        muted.observed_at = Instant::now();
        muted.native.input_epoch += 1;
        muted.output = OutputAvailability::MutedWithoutAlternative;
        assert_eq!(
            f.admission.publish(prep, muted),
            Err(ActivationError::InvalidContext)
        );
        assert!(!f.sink.is_closed());
        Ok(())
    }

    #[test]
    fn ordinary_context_switches_rearm_without_retiring_session() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        for _ in 0..100 {
            let down = input(&f, Key::Alpha('H'), 1, true);
            let (_, pair) = committed(f.owner.offer(&down))?;
            f.admission.disarm();
            let prep = f.admission.begin_prepare().checked()?;
            f.context.resolved.scope.focus = f
                .context
                .resolved
                .scope
                .focus
                .and_then(|focus| focus.checked_next());
            f.sink
                .publish_live_contexts(f.eligibility.lease.generation, &[f.context])
                .checked()?;
            f.eligibility.lease = f.sink.live_lease(ProviderInstanceId::FIRST).checked()?;
            f.eligibility.native.scope = f.context.resolved.scope;
            f.eligibility.native.input_epoch += 1;
            f.eligibility.document_epoch = f.sink.document_epoch().current();
            f.eligibility.expires_at = f.eligibility.lease.expires_at;
            f.eligibility.observed_at = Instant::now();
            f.admission.publish(prep, f.eligibility).checked()?;
            assert_eq!(f.admission.cancel_queued(), 1);
            assert_eq!(
                f.admission.take_terminal().checked()?.outcome,
                TerminalOutcome::CancelledStale
            );
            let up = input(&f, Key::Alpha('H'), 1, false);
            assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
            assert!(!f.sink.is_closed());
        }
        Ok(())
    }

    #[test]
    fn non_reader_modifier_flags_do_not_become_quick_keys() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        for modifiers in [
            Modifiers {
                caps_lock: true,
                ..Modifiers::none()
            },
            Modifiers {
                scroll_lock: true,
                ..Modifiers::none()
            },
        ] {
            let mut down = input(&f, Key::Alpha('H'), 1, true);
            down.logical.modifiers = modifiers;
            let up = input(&f, Key::Alpha('H'), 1, false);
            assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
            assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
        }
        assert_eq!(f.admission.occupied(), 0);
        Ok(())
    }

    #[test]
    fn detached_readiness_loss_invalidates_before_commit() -> Result<(), String> {
        let mut f = fixture_with_policy(Fact::Known(false), true)?;
        f.admission.fixture_ready(f.eligibility.lease.generation);
        let admission = f.admission.clone();
        f.owner.commit_probe = Some(Box::new(move |after| {
            if !after {
                admission.fixture_ready(0);
            }
        }));
        let down = input(&f, Key::Alpha('H'), 1, true);
        let up = input(&f, Key::Alpha('H'), 1, false);
        assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
        assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
        assert_eq!(f.admission.occupied(), 0);
        assert_eq!(f.admission.activation_state(), ActivationState::Disarmed);
        f.owner.commit_probe = None;
        f.admission.fixture_ready(f.eligibility.lease.generation);
        assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
        assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
        rearm(&mut f)?;
        let down = input(&f, Key::Alpha('H'), 1, true);
        let (_, pair) = committed(f.owner.offer(&down))?;
        let up = input(&f, Key::Alpha('H'), 1, false);
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        Ok(())
    }

    #[test]
    fn existing_engine_services_at_most_eight_commands_per_turn() -> Result<(), String> {
        struct Speech;
        impl okur_core::speech::SpeechOutput for Speech {
            fn speak(&mut self, _: &str, _: bool) {}
            fn stop(&mut self) {}
        }
        let mut f = fixture_with_policy(Fact::Known(false), true)?;
        f.admission.fixture_ready(f.eligibility.lease.generation);
        for _ in 0..10 {
            let down = input(&f, Key::Alpha('H'), 1, true);
            let (_, pair) = committed(f.owner.offer(&down))?;
            let up = input(&f, Key::Alpha('H'), 1, false);
            assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        }
        let mut engine = okur_core::ScreenReaderEngine::new(
            okur_core::VirtualCursor::new(okur_core::VirtualBuffer::from_aom(
                &okur_core::AomNode::new(0, okur_core::Role::Document),
            )),
            Box::new(Speech),
        );
        engine.app_mode = okur_core::engine::AppMode::VirtualBuffer;
        let engine = Mutex::new(engine);
        let reduced = Some((
            f.eligibility.lease.generation,
            Some(f.eligibility.document_epoch),
        ));
        assert_eq!(
            crate::host::service_fixture_commands(&mut f.reducer, &f.sink, &engine, reduced),
            8
        );
        assert_eq!(f.admission.occupied(), 2);
        assert_eq!(
            crate::host::service_fixture_commands(&mut f.reducer, &f.sink, &engine, reduced),
            2
        );
        assert_eq!(f.admission.occupied(), 0);
        {
            let mut eng = engine.lock().checked()?;
            assert!(eng.shared_detached_browse_ready());
            let _ = eng.execute(Command::NavigationModeToggle);
            assert!(!eng.shared_detached_browse_ready());
        }
        Ok(())
    }

    #[tokio::test]
    async fn mixed_scoped_observations_and_real_reducer_batches() -> Result<(), String> {
        use crate::host::{
            poll_ordinary_after_batch, service_fixture_commands_with, COMMAND_BATCH_LIMIT,
        };
        use okur_core::event::{AccessibilityEvent, Politeness};
        struct Speech;
        impl okur_core::speech::SpeechOutput for Speech {
            fn speak(&mut self, _: &str, _: bool) {}
            fn stop(&mut self) {}
        }
        let mut f = fixture_with_policy(Fact::Known(false), true)?;
        let mut engine = okur_core::ScreenReaderEngine::new(
            okur_core::VirtualCursor::new(okur_core::VirtualBuffer::from_aom(
                &okur_core::AomNode::new(0, okur_core::Role::Document),
            )),
            Box::new(Speech),
        );
        engine.app_mode = okur_core::engine::AppMode::VirtualBuffer;
        let engine = Mutex::new(engine);
        let source = SourceRef {
            session: f.context.resolved.scope.session,
            provider: f.context.resolved.scope.provider,
            source: SourceId::FIRST,
        };
        let generation = f.eligibility.lease.generation;
        let epoch = f.eligibility.document_epoch;
        f.sink.register_live_source(generation, source).checked()?;
        let reduced = Some((generation, Some(epoch)));
        f.admission.fixture_ready(generation);
        let broker = f.sink.native_broker();
        let mut seq = SourceSequence::FIRST;
        let mut expected = Vec::with_capacity(3 * COMMAND_BATCH_LIMIT);
        let mut observed = Vec::with_capacity(3 * COMMAND_BATCH_LIMIT);
        let mut delivered = 0;
        let mut waits = Vec::with_capacity(24_000);
        let mut batch_times = Vec::with_capacity(3000);
        for round in 0..1000 {
            // Renew before the real lease deadline. Keep the same C1 scope,
            // native input epoch and activation for the whole round.
            f.sink
                .publish_live_contexts(generation, &[f.context])
                .checked()?;
            f.eligibility.lease = f.sink.live_lease(ProviderInstanceId::FIRST).checked()?;
            f.eligibility.expires_at = f.eligibility.lease.expires_at;
            f.admission.disarm();
            rearm(&mut f)?;
            for _ in 0..3 * COMMAND_BATCH_LIMIT {
                let down = input(&f, Key::Alpha('H'), 1, true);
                let up = input(&f, Key::Alpha('H'), 1, false);
                let (id, pair) = committed(f.owner.offer(&down))?;
                expected.push(id);
                assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
            }
            for i in 0..3 {
                let metadata = LiveMetadata {
                    schema: LIVE_VERSION,
                    source,
                    source_seq: seq,
                    scope: f.context.resolved.scope,
                    matching: ScopeMatch::Window,
                    observed_at: broker.now(),
                    enqueued_at: broker.now(),
                    causal: None,
                    target: None,
                    revision: None,
                    text_revision: None,
                    sensitivity: Sensitivity::Ordinary,
                };
                seq = seq.checked_next().checked()?;
                let envelope = crate::events::LiveEnvelope::new(
                    generation,
                    metadata,
                    AccessibilityEvent::AppNotification {
                        text: format!("{round}:{i}"),
                        politeness: Politeness::Assertive,
                        app: Some("synthetic fixture".into()),
                    },
                )
                .checked()?;
                assert!(matches!(
                    f.sink.send_live(envelope, &f.context.resolved, Some(epoch)),
                    Admission::Accepted(_)
                ));
            }
            for i in 0..3 {
                let start = Instant::now();
                let serviced = service_fixture_commands_with(
                    &mut f.reducer,
                    &f.sink,
                    &engine,
                    reduced,
                    |terminal| {
                        assert_eq!(terminal.outcome, TerminalOutcome::Completed);
                        assert!(terminal.native.is_none());
                        observed.push(terminal.id);
                        waits.push(terminal.intent.accepted_at.elapsed().as_nanos());
                    },
                );
                batch_times.push(start.elapsed().as_nanos());
                assert_eq!(serviced, COMMAND_BATCH_LIMIT);
                let item = poll_ordinary_after_batch(serviced, &mut f._receiver)
                    .await
                    .flatten()
                    .checked()?;
                assert_eq!(item.live_generation, Some(generation));
                assert!(
                    matches!(item.event, AccessibilityEvent::AppNotification { text, .. } if text == format!("{round}:{i}"))
                );
                delivered += 1;
            }
            assert_eq!(expected, observed);
            assert_eq!(f.admission.occupied(), 0);
            assert_eq!(f.sink.ingress_bytes().map(|v| v.0), Some(0));
            assert!(
                poll_ordinary_after_batch(COMMAND_BATCH_LIMIT, &mut f._receiver)
                    .await
                    .is_none()
            );
            expected.clear();
            observed.clear();
        }
        assert_eq!(delivered, 3000);
        assert_eq!(waits.len(), 24_000);
        assert!(!f.sink.is_closed());
        waits.sort_unstable();
        batch_times.sort_unstable();
        let stats = |values: &[u128]| -> Result<[u128; 4], String> {
            let at = |p| values.get((values.len() - 1) * p / 100).copied().checked();
            Ok([at(50)?, at(95)?, at(99)?, at(100)?])
        };
        println!("mixed 24000 commands / 3000 typed observations: acceptance-to-terminal-drain ns {:?}; 8-command batch ns {:?}", stats(&waits)?, stats(&batch_times)?);
        Ok(())
    }

    #[test]
    fn lost_suppression_is_not_claimed_as_successful_pairing() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let down = input(&f, Key::Alpha('H'), 1, true);
        let _ = committed(f.owner.offer(&down))?;
        let mut up = input(&f, Key::Alpha('H'), 1, false);
        up.authority = NativeAuthority::SuppressionLost;
        assert_eq!(
            f.owner.offer(&up),
            InputDecision::Pass(PassReason::PairingLost)
        );
        assert!(f.admission.pairing_uncertain());
        assert!(matches!(
            f.admission.begin_prepare(),
            Err(ActivationError::Stopped)
        ));
        Ok(())
    }
}
