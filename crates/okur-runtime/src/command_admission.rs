//! Shared command admission, not an OS suppression acknowledgement.
//! Native owners supply independently observed input authority and keep one
//! InputOwner per stream. No provider query or engine call runs in offer().

use crate::command_lane::CommandLane;
pub use crate::command_lane::{
    CommandAccounting, CommandId, LaneError, RunningPhase, TerminalOutcome, MAX_COMMANDS,
    MAX_COMMAND_BYTES,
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
mod lab_evidence;
pub use focus_read::{FocusRead, FocusReadPoll};
pub use lab_evidence::{LabCommandEvidence, LabEvidenceError};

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

/// W2-selected feedback epoch, not a speech receipt. The epoch must
/// strictly increase for every modality/availability transition.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OutputState {
    pub epoch: u64,
    pub availability: OutputAvailability,
}
impl OutputState {
    fn word(self) -> Option<u64> {
        if self.epoch == 0 || self.epoch > u64::MAX >> 2 {
            return None;
        }
        let state = match self.availability {
            OutputAvailability::Usable => 0,
            OutputAvailability::MutedWithoutAlternative => 1,
            OutputAvailability::Unavailable => 2,
            OutputAvailability::Unknown => 3,
        };
        Some((self.epoch << 2) | state)
    }
    fn from_word(word: u64) -> Self {
        Self {
            epoch: word >> 2,
            availability: match word & 3 {
                0 => OutputAvailability::Usable,
                1 => OutputAvailability::MutedWithoutAlternative,
                2 => OutputAvailability::Unavailable,
                _ => OutputAvailability::Unknown,
            },
        }
    }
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
    /// Independent owner attestation that the original ordinary focused
    /// object supports the scalar role/name query route. Not an effect.
    pub focus_read_supported: bool,
    /// Independently attested ordinary focused-object default action.
    /// Does not authorize ordinary Space/Enter or arbitrary native mutation.
    pub native_activate_supported: bool,
    pub expires_at: Instant,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Preparation {
    token: u64,
    started_at: Instant,
    pub profile_revision: u64,
    pub binding_revision: u64,
    output_word: u64,
    resync_word: u64,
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
            && a.focus_read_supported == b.focus_read_supported
            && a.native_activate_supported == b.native_activate_supported
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActivationState {
    Inactive,
    Preparing,
    Armed,
    Disarmed,
    Faulted,
    Sleeping,
    Stopped,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActivationError {
    Busy,
    Stale,
    InvalidContext,
    InvalidRevision,
    Stopped,
    Sleeping,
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
    Bypass,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputDecision {
    Pass(PassReason),
    ConsumeLocal(PairId),
    ConsumeCommand { command: CommandId, pair: PairId },
}

impl InputDecision {
    /// Native suppression is still an OS effect, not proved by this value.
    pub fn key_action(self) -> okur_core::input::KeyAction {
        match self {
            Self::Pass(_) => okur_core::input::KeyAction::PassThrough,
            _ => okur_core::input::KeyAction::Consume,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ModifierUse {
    Standalone,
    Repeated,
    ReaderChord,
    NativeChord,
    Revoked,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ModifierRelease {
    pub pair: PairId,
    pub logical_modifier: Key,
    pub usage: ModifierUse,
}

#[derive(Clone, Copy, Debug)]
pub struct CommandIntent {
    pub command: &'static Command,
    pub snapshot: EligibilitySnapshot,
    pub pair: PairId,
    pub accepted_at: Instant,
    pub repeat: bool,
    // Captured only at the original semantic-down/repeat commitment.
    reading_generation: u64,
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

/// An unresolved-at-shutdown observation, not a terminal. A later real
/// completion is still published exactly once. No content is retained.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeShutdownProgress {
    Pending,
    OwnerInFlight {
        dispatch: okur_core::semantic_contract::DispatchProgress,
        terminal: Option<RequestTerminal>,
    },
    Terminal(RequestTerminal),
    Unresolved,
}

#[derive(Clone, Copy, Debug)]
pub struct UnresolvedCommand {
    pub id: CommandId,
    pub intent: CommandIntent,
    pub phase: RunningPhase,
    pub native: Option<NativeShutdownProgress>,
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
    output_word: AtomicU64,
    reading_generation: AtomicU64,
    output_owner_claimed: AtomicBool,
    output_cancel_waker: atomic_waker::AtomicWaker,
    output_health_clock: Instant,
    output_health_epoch: AtomicU64,
    output_health_deadline: AtomicU64,
    sleeping: AtomicBool,
    resync_word: AtomicU64,
    resync_owner: Mutex<()>,
    reduction_paused: AtomicBool,
    owner_claimed: AtomicBool,
    reducer_claimed: AtomicBool,
    pairing_uncertain: AtomicBool,
    wake: CommandWake,
    // The first host executor is explicitly restricted to isolated fixtures.
    routes: ExecutionRoutes,
    fixture_ready_generation: AtomicU64,
    // A local settings transition never revives reader input in this
    // session, even if an old native readiness publisher is still live.
    preview_settings_cut: AtomicBool,
    fixture_browse_ready: AtomicBool,
    fixture_clock_ready: AtomicBool,
    emergency_exit: std::sync::OnceLock<crate::host::ExitSender>,
    terminal_observer: std::sync::OnceLock<Arc<TerminalObserver>>,
    shutdown_accounting: AtomicBool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ExecutionRoutes {
    /// No qualified reducer/output contract: observe only, never own input.
    Passive,
    DetachedFixture,
    TypedFocus,
    /// Explicit host reading qualification only; never selected by legacy run.
    TypedReading,
    /// Explicit one-way private reader-to-settings preview. No additional
    /// native edit, focus acquisition, or ordinary gesture authority.
    TypedPreview,
    #[cfg(test)]
    ContractTest,
}

impl ExecutionRoutes {
    fn permits(self, command: &Command, snapshot: EligibilitySnapshot) -> bool {
        match self {
            Self::Passive => false,
            Self::DetachedFixture => {
                command == &Command::PassKeyThrough
                    || crate::command_profile::fixture_read_command(command)
            }
            Self::TypedPreview if command == &Command::SettingsCenter => {
                Self::reading_eligible(snapshot) || Self::focus_eligible(snapshot)
            }
            Self::TypedReading | Self::TypedPreview if Self::reading_eligible(snapshot) => {
                matches!(command, Command::SayAll | Command::PassKeyThrough)
            }
            Self::TypedFocus | Self::TypedReading | Self::TypedPreview => {
                Self::focus_eligible(snapshot)
                    && match command {
                        Command::SayCurrentFocus => snapshot.eligibility.focus_read_supported,
                        Command::Activate => snapshot.eligibility.native_activate_supported,
                        Command::PassKeyThrough => true,
                        _ => false,
                    }
            }
            #[cfg(test)]
            Self::ContractTest => true,
        }
    }

    fn reading_eligible(snapshot: EligibilitySnapshot) -> bool {
        let resolved = snapshot.eligibility.lease.context.resolved;
        snapshot.allows_browse()
            && resolved.scope.root.is_some()
            && resolved.object.is_some()
            && resolved
                .revision
                .is_some_and(|r| Some(r.object) == resolved.object)
    }

    fn focus_eligible(snapshot: EligibilitySnapshot) -> bool {
        let e = snapshot.eligibility;
        let resolved = e.lease.context.resolved;
        e.mode == ReaderMode::NativeFocus
            && (e.focus_read_supported || e.native_activate_supported)
            && e.lease.context.editable == Fact::Known(false)
            && resolved.object.is_some()
            && resolved
                .revision
                .is_some_and(|r| Some(r.object) == resolved.object)
    }

    fn ready(self, generation: u64, reducer_generation: u64) -> bool {
        match self {
            Self::Passive => false,
            Self::DetachedFixture | Self::TypedFocus | Self::TypedReading | Self::TypedPreview => {
                generation == reducer_generation
            }
            #[cfg(test)]
            Self::ContractTest => true,
        }
    }
}

/// Structural reducer-side diagnostics only. Must return promptly and
/// must not perform native work or retain an unbounded inventory.
pub type TerminalObserver = dyn Fn(&TerminalRecord) + Send + Sync;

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
    reading_generation: u64,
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
                && !admission.0.sleeping.load(Ordering::Acquire)
                && self.snapshot.preparation.resync_word & 1 == 0
                && admission.0.resync_word.load(Ordering::Acquire)
                    == self.snapshot.preparation.resync_word
                && admission.0.output_word.load(Ordering::Acquire)
                    == self.snapshot.preparation.output_word
                && admission
                    .output_health_covers(self.snapshot.preparation.output_word, e.expires_at)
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
    /// Exact registered lane identity for the proposed document reading
    /// binding. Scope equality is not runtime-instance equality.
    pub(crate) fn same_instance(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// Unattached runtime is deliberately passive. Only the host may
    /// install a qualified execution policy; an adapter cannot grant it.
    pub fn new(sink: EventSink, profile: CommandProfile) -> Result<Self, LaneError> {
        Self::new_with_policy(sink, profile, ExecutionRoutes::Passive)
    }

    pub(crate) fn new_fixture(sink: EventSink, profile: CommandProfile) -> Result<Self, LaneError> {
        Self::new_with_policy(sink, profile, ExecutionRoutes::DetachedFixture)
    }

    #[cfg(test)]
    fn new_contract_test(sink: EventSink, profile: CommandProfile) -> Result<Self, LaneError> {
        Self::new_with_policy(sink, profile, ExecutionRoutes::ContractTest)
    }

    pub(crate) fn new_typed_focus(
        sink: EventSink,
        profile: CommandProfile,
    ) -> Result<Self, LaneError> {
        Self::new_with_policy(sink, profile, ExecutionRoutes::TypedFocus)
    }

    pub(crate) fn new_typed_reading(
        sink: EventSink,
        profile: CommandProfile,
    ) -> Result<Self, LaneError> {
        Self::new_with_policy(sink, profile, ExecutionRoutes::TypedReading)
    }

    pub(crate) fn new_typed_preview(
        sink: EventSink,
        profile: CommandProfile,
    ) -> Result<Self, LaneError> {
        Self::new_with_policy(sink, profile, ExecutionRoutes::TypedPreview)
    }

    pub(crate) fn typed_preview(&self) -> bool {
        self.0.routes == ExecutionRoutes::TypedPreview
    }

    #[cfg(any(test, feature = "native-refetch-qualification"))]
    pub(crate) fn preview_input_retired(&self) -> bool {
        self.typed_preview()
            && self.0.preview_settings_cut.load(Ordering::Acquire)
            && self.0.activation.load(Ordering::Acquire) & STOPPED == 0
    }

    pub(crate) fn typed_focus(&self) -> bool {
        matches!(
            self.0.routes,
            ExecutionRoutes::TypedFocus
                | ExecutionRoutes::TypedReading
                | ExecutionRoutes::TypedPreview
        )
    }

    fn native_route_eligible(&self, snapshot: EligibilitySnapshot) -> bool {
        ExecutionRoutes::focus_eligible(snapshot)
            || (matches!(
                self.0.routes,
                ExecutionRoutes::TypedReading | ExecutionRoutes::TypedPreview
            ) && self.0.fixture_browse_ready.load(Ordering::Acquire)
                && ExecutionRoutes::reading_eligible(snapshot))
    }

    pub(crate) fn connect_emergency_exit(&self, exit: crate::host::ExitSender) {
        let _ = self.0.emergency_exit.set(exit);
    }

    fn new_with_policy(
        sink: EventSink,
        profile: CommandProfile,
        routes: ExecutionRoutes,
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
            // Only isolated fixture policies have a synthetic usable
            // output epoch. Production unattached admission is passive.
            output_word: AtomicU64::new(
                if matches!(
                    routes,
                    ExecutionRoutes::Passive
                        | ExecutionRoutes::TypedFocus
                        | ExecutionRoutes::TypedReading
                        | ExecutionRoutes::TypedPreview
                ) {
                    3
                } else {
                    4
                },
            ),
            reading_generation: AtomicU64::new(1),
            output_owner_claimed: AtomicBool::new(false),
            output_cancel_waker: atomic_waker::AtomicWaker::new(),
            output_health_clock: Instant::now(),
            output_health_epoch: AtomicU64::new(0),
            output_health_deadline: AtomicU64::new(0),
            sleeping: AtomicBool::new(false),
            resync_word: AtomicU64::new(0),
            resync_owner: Mutex::new(()),
            reduction_paused: AtomicBool::new(false),
            owner_claimed: AtomicBool::new(false),
            reducer_claimed: AtomicBool::new(false),
            pairing_uncertain: AtomicBool::new(false),
            wake: CommandWake::new(),
            routes,
            fixture_ready_generation: AtomicU64::new(0),
            preview_settings_cut: AtomicBool::new(false),
            fixture_browse_ready: AtomicBool::new(false),
            fixture_clock_ready: AtomicBool::new(false),
            emergency_exit: std::sync::OnceLock::new(),
            terminal_observer: std::sync::OnceLock::new(),
            shutdown_accounting: AtomicBool::new(false),
        }));
        if !sink.register_command_admission(WeakCommandAdmission(Arc::downgrade(&admission.0))) {
            return Err(LaneError::AlreadyRegistered);
        }
        Ok(admission)
    }

    pub(crate) fn fixture_ready(&self, generation: u64) {
        self.publish_fixture_readiness(generation, generation != 0);
    }

    pub(crate) fn publish_fixture_readiness(&self, generation: u64, browse: bool) {
        let (generation, browse) = if self.0.preview_settings_cut.load(Ordering::Acquire) {
            (0, false)
        } else {
            (generation, browse)
        };
        let previous = self.0.fixture_ready_generation.load(Ordering::Acquire);
        let was_browse = self.0.fixture_browse_ready.load(Ordering::Acquire);
        if previous == generation && was_browse == browse {
            return;
        }
        // Close the route before updating either field. An old reservation
        // can only win before this revocation, and remains paired.
        self.0.fixture_ready_generation.store(0, Ordering::Release);
        if previous != 0 {
            self.disarm();
        }
        self.0.fixture_browse_ready.store(browse, Ordering::Release);
        self.0
            .fixture_ready_generation
            .store(generation, Ordering::Release);
    }

    /// One-way input retirement, not emergency stop or native drain.
    /// Original paired key releases remain owned by the input owner.
    fn cut_preview_settings_input(&self, snapshot: EligibilitySnapshot) -> Result<(), ErrorCode> {
        // Serialize the exact old activation cut with preparation, publish
        // and invisible key reservations. Independent disarm/stop still
        // wins through the original activation CAS, without this mutex.
        let _state = self.lock_state();
        let expected = snapshot.armed_token();
        if !self.typed_preview()
            || self.0.preview_settings_cut.load(Ordering::Acquire)
            || !self.authority(snapshot, expected)
        {
            return Err(ErrorCode::Stale);
        }
        self.0
            .activation
            .compare_exchange(
                expected,
                expected | INVALID,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .map_err(|_| ErrorCode::Stale)?;
        self.0.preview_settings_cut.store(true, Ordering::Release);
        self.publish_fixture_readiness(0, false);
        self.0.wake.signal();
        Ok(())
    }

    /// Immutable fixture setup capability, set by host before hook start.
    pub(crate) fn set_fixture_clock_ready(&self, ready: bool) {
        if self.0.fixture_clock_ready.swap(ready, Ordering::AcqRel) != ready {
            self.disarm();
        }
    }

    fn command_route_ready(&self, command: &Command, snapshot: EligibilitySnapshot) -> bool {
        (self.0.routes != ExecutionRoutes::DetachedFixture
            || command.migration_plan().route
                != okur_core::command::migration::SharedRoute::DetachedStatus
            || self.0.fixture_clock_ready.load(Ordering::Acquire))
            && self.0.routes.permits(command, snapshot)
            && (!matches!(
                self.0.routes,
                ExecutionRoutes::TypedReading | ExecutionRoutes::TypedPreview
            ) || !ExecutionRoutes::reading_eligible(snapshot)
                || self.0.fixture_browse_ready.load(Ordering::Acquire))
            && self.ready_for_generation(snapshot.eligibility.lease.generation)
            && (self.0.routes != ExecutionRoutes::DetachedFixture
                || command.migration_plan().route
                    != okur_core::command::migration::SharedRoute::DetachedDocument
                || self.0.fixture_browse_ready.load(Ordering::Acquire))
    }

    /// Informational only; the callback must still commit through offer.
    pub fn ready_for_generation(&self, generation: u64) -> bool {
        generation != 0
            && !self.0.preview_settings_cut.load(Ordering::Acquire)
            && !self.0.reduction_paused.load(Ordering::Acquire)
            && self.0.resync_word.load(Ordering::Acquire) & 1 == 0
            && self.0.routes.ready(
                generation,
                self.0.fixture_ready_generation.load(Ordering::Acquire),
            )
    }

    pub fn activation_state(&self) -> ActivationState {
        let state = self.0.activation.load(Ordering::Acquire);
        if state & STOPPED != 0 {
            ActivationState::Stopped
        } else if self.0.sink.is_closed() {
            ActivationState::Faulted
        } else if self.0.sleeping.load(Ordering::Acquire) {
            ActivationState::Sleeping
        } else if state & INVALID != 0 || self.0.routes == ExecutionRoutes::Passive {
            ActivationState::Disarmed
        } else if state & ARMED != 0 {
            // A published flag alone does not establish current authority:
            // C1 revocation or lease expiry can occur without a key event.
            if self.0.state.try_lock().ok().is_some_and(|guard| {
                guard.snapshot.is_some_and(|snapshot| {
                    self.ready_for_generation(snapshot.eligibility.lease.generation)
                        && self.authority(snapshot, state)
                })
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
            // Invalidate the original output epoch even when the emergency
            // path originated in C1/W1, not in W2's adapter.
            loop {
                let expected = self.output_state();
                match self.advance_output_state(expected, OutputAvailability::Unavailable) {
                    Err(ActivationError::Stale) => continue,
                    _ => break,
                }
            }
            self.0.output_cancel_waker.wake();
            // The dedicated exit lane is independent of semantic capacity.
            if let Some(exit) = self.0.emergency_exit.get() {
                exit.send(crate::host::ExitReason::EmergencyStop);
            }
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
        if self.0.sleeping.load(Ordering::Acquire) {
            return Err(ActivationError::Sleeping);
        }
        if self.0.preview_settings_cut.load(Ordering::Acquire) {
            return Err(ActivationError::InvalidContext);
        }
        if self.0.resync_word.load(Ordering::Acquire) & 1 != 0 {
            return Err(ActivationError::Busy);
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
            output_word: self.0.output_word.load(Ordering::Acquire),
            resync_word: self.0.resync_word.load(Ordering::Acquire),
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
        if !snapshot.locally_valid()
            || self.0.routes == ExecutionRoutes::Passive
            || (self.typed_focus()
                && (!self.ready_for_generation(eligibility.lease.generation)
                    || !self.native_route_eligible(snapshot)
                    || !eligibility.native.scope.provider.is_some_and(|provider| {
                        self.0.sink.native_broker().command_owner_ready(provider)
                    })))
            || OutputState::from_word(preparation.output_word).availability != eligibility.output
            || self.0.output_word.load(Ordering::Acquire) != preparation.output_word
        {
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
        ) && !self.0.sleeping.load(Ordering::Acquire)
            && snapshot.preparation.resync_word & 1 == 0
            && self.0.resync_word.load(Ordering::Acquire) == snapshot.preparation.resync_word
            && self.output_health_covers(snapshot.preparation.output_word, e.expires_at)
            && self.0.output_word.load(Ordering::Acquire) == snapshot.preparation.output_word
            && self.0.activation.load(Ordering::Acquire) == expected
    }

    /// Ordinary foreground transition, not a terminal C1 retirement.
    /// The one native foreground resolver calls this off-hook, with fresh
    /// independently acquired complete context. On Busy, keep capture
    /// paused, W2 old output invalidated, reacquire and retry; do not
    /// reuse a stale snapshot or rearm the prior C1 authority.
    ///
    /// This only serializes new C1 publication against old reducer work.
    /// It cannot revoke untagged legacy speech already in progress, so
    /// live migration requires W2's complete output/capture integration.
    pub fn resynchronize_foreground(
        &self,
        expected: u64,
        contexts: &[crate::events::LiveContext],
    ) -> Result<u64, ErrorCode> {
        if self.0.sink.is_closed() || self.0.activation.load(Ordering::Acquire) & STOPPED != 0 {
            return Err(ErrorCode::ProviderLost);
        }
        // Only routine ordinary transitions can wait for quiescence.
        // Permission, protection and provider loss retain the immediate
        // terminal lifecycle path even when an old reducer is blocked.
        for context in contexts {
            let (reason, error) = if context.permission != Permission::Granted {
                (
                    crate::events::LiveInvalidation::PermissionLost,
                    ErrorCode::PermissionDenied,
                )
            } else if context.sensitivity != Sensitivity::Ordinary {
                (
                    crate::events::LiveInvalidation::ProtectedFocus,
                    ErrorCode::Protected,
                )
            } else if context.health != ProviderHealth::Healthy {
                (
                    crate::events::LiveInvalidation::ProviderRetired,
                    ErrorCode::ProviderLost,
                )
            } else {
                continue;
            };
            self.disarm();
            self.0.sink.invalidate_live(reason);
            return Err(error);
        }
        // Each attempt revokes independently, even on owner contention.
        // Clearing is conditional on this exact ticket; an older publisher
        // cannot clear a newer observed transition.
        let previous = self
            .0
            .resync_word
            .try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                (old & !1).checked_add(2).map(|value| value | 1)
            })
            .map_err(|_| {
                self.emergency_stop();
                ErrorCode::Fault
            })?;
        let ticket = ((previous & !1) + 2) | 1;
        self.disarm();
        let _owner = self
            .0
            .resync_owner
            .try_lock()
            .map_err(|_| ErrorCode::Busy)?;
        let generation = self
            .0
            .sink
            .publish_quiescent_live_contexts(expected, contexts)?;
        // A changed authority is required for a real transition. A late
        // A-B-A capture must not masquerade as an unchanged heartbeat.
        if generation == expected {
            return Err(ErrorCode::Stale);
        }
        self.0
            .resync_word
            .compare_exchange(ticket, ticket & !1, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| ErrorCode::Stale)?;
        Ok(generation)
    }

    pub(crate) fn pause_reduction(&self) -> ReductionPause<'_> {
        self.0.reduction_paused.store(true, Ordering::Release);
        ReductionPause(self)
    }

    /// Distinct from emergency stop. Existing pairs drain, new input is
    /// native-owned, and queued work loses its activation ticket.
    pub fn sleep(&self) {
        self.0.sleeping.store(true, Ordering::Release);
        self.disarm();
        self.revoke_output_for_lifecycle(OutputAvailability::Unknown);
    }

    /// Clears only the sleep flag; a new preparation and independent
    /// native observation are still required before any ownership.
    pub fn resume_from_sleep(&self) -> Result<(), ActivationError> {
        if self.0.sink.is_closed() || self.0.activation.load(Ordering::Acquire) & STOPPED != 0 {
            return Err(ActivationError::Stopped);
        }
        self.disarm();
        self.0.sleeping.store(false, Ordering::Release);
        Ok(())
    }

    pub fn output_state(&self) -> OutputState {
        OutputState::from_word(self.0.output_word.load(Ordering::Acquire))
    }

    /// W2 owner publishes a monotonic modality epoch. Loss, deliberate
    /// mute and recovery all revoke old command/output origin authority.
    /// This path does not wait for the engine, queue or native provider.
    /// An equal/stale epoch cannot revive output or input; rearm still
    /// requires fresh independent context and a new preparation.
    pub fn publish_output_state(&self, next: OutputState) -> Result<(), ActivationError> {
        let word = next.word().ok_or(ActivationError::InvalidRevision)?;
        if self.0.activation.load(Ordering::Acquire) & STOPPED != 0 || self.0.sink.is_closed() {
            return Err(ActivationError::Stopped);
        }
        let mut old = self.0.output_word.load(Ordering::Acquire);
        loop {
            if next.epoch <= old >> 2 {
                return Err(ActivationError::InvalidRevision);
            }
            match self.0.output_word.compare_exchange_weak(
                old,
                word,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    self.disarm();
                    self.0.output_cancel_waker.wake();
                    return Ok(());
                }
                Err(changed) => old = changed,
            }
        }
    }

    fn output_ticks(&self, time: Instant) -> Option<u64> {
        u64::try_from(
            time.checked_duration_since(self.0.output_health_clock)?
                .as_nanos(),
        )
        .ok()
    }

    /// Single W2 writer under its bounded ledger. The epoch is published
    /// after the deadline; readers also recheck the monotonic output word.
    pub(crate) fn record_output_health_deadline(
        &self,
        expected: OutputState,
        deadline: Instant,
    ) -> Result<(), ActivationError> {
        if expected.availability != OutputAvailability::Usable
            || self.output_state() != expected
            || !self.output_session_alive()
            || deadline <= Instant::now()
        {
            return Err(ActivationError::Stale);
        }
        let ticks = self
            .output_ticks(deadline)
            .ok_or(ActivationError::Exhausted)?;
        if self.0.output_health_epoch.load(Ordering::Acquire) == expected.epoch {
            // Same-epoch renewal must win against the independent expiry
            // owner. Zero means that owner has already retired the proof.
            // A lease gap cannot be repaired by a late heartbeat.
            let previous = self.0.output_health_deadline.load(Ordering::Acquire);
            let now = self
                .output_ticks(Instant::now())
                .ok_or(ActivationError::Exhausted)?;
            if previous <= now || ticks <= previous {
                return Err(ActivationError::Stale);
            }
            self.0
                .output_health_deadline
                .compare_exchange(previous, ticks, Ordering::AcqRel, Ordering::Acquire)
                .map_err(|_| ActivationError::Stale)?;
        } else {
            // W2 is the sole proof writer and holds the bounded ledger.
            // A new epoch cannot dispatch until both proof fields publish.
            self.0
                .output_health_deadline
                .store(ticks, Ordering::Release);
            self.0
                .output_health_epoch
                .store(expected.epoch, Ordering::Release);
        }
        if self.output_state() != expected || !self.output_session_alive() {
            return Err(ActivationError::Stale);
        }
        Ok(())
    }

    fn output_health_covers(&self, expected_word: u64, requested_deadline: Instant) -> bool {
        if !self.0.output_owner_claimed.load(Ordering::Acquire) {
            // Historical detached/contract fixtures retain their qualified
            // synthetic epochs. Production W2 claims this owner at attach.
            return true;
        }
        let epoch = expected_word >> 2;
        let health_epoch = self.0.output_health_epoch.load(Ordering::Acquire);
        let deadline = self.0.output_health_deadline.load(Ordering::Acquire);
        health_epoch == epoch
            && self
                .output_ticks(requested_deadline)
                .is_some_and(|ticks| ticks <= deadline)
            && self
                .output_ticks(Instant::now())
                .is_some_and(|now| now < deadline)
            && self.0.output_word.load(Ordering::Acquire) == expected_word
    }

    /// A native owner can test the exact route proof without the
    /// scheduler ledger. Expired proof is never physical silence.
    pub(crate) fn output_health_current(&self, epoch: u64) -> bool {
        let state = self.output_state();
        state.epoch == epoch
            && state.availability == OutputAvailability::Usable
            && self.output_session_alive()
            && self.output_health_covers(state.word().unwrap_or(3), Instant::now())
    }

    /// Independent selected-route timer. Claim the exact expired proof
    /// with a CAS before revoking its epoch. Same-epoch renewal and expiry
    /// cannot both win. Never revoke a replacement route on a stale tick.
    pub(crate) fn expire_output_health(&self) -> Result<bool, ActivationError> {
        let expected = self.output_state();
        if expected.availability != OutputAvailability::Usable
            || self.0.output_health_epoch.load(Ordering::Acquire) != expected.epoch
        {
            return Ok(false);
        }
        let previous = self.0.output_health_deadline.load(Ordering::Acquire);
        let now = self
            .output_ticks(Instant::now())
            .ok_or(ActivationError::Exhausted)?;
        if previous == 0 || now < previous || self.output_state() != expected {
            return Ok(false);
        }
        if self
            .0
            .output_health_deadline
            .compare_exchange(previous, 0, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Ok(false);
        }
        match self.advance_output_state(expected, OutputAvailability::Unknown) {
            Ok(_) => Ok(true),
            Err(ActivationError::Stale) => Ok(false),
            Err(error) => {
                self.emergency_stop();
                Err(error)
            }
        }
    }

    /// The one selective-reading watermark. Only the claimed W2
    /// output owner writes it under its exclusive publication ledger.
    /// Keyboard commitment only performs bounded atomic reads.
    pub(crate) fn reading_generation(&self) -> u64 {
        self.0.reading_generation.load(Ordering::Acquire)
    }

    pub(crate) fn commit_reading_cut(&self, next: u64) {
        self.0.reading_generation.store(next, Ordering::Release);
    }

    pub(crate) fn output_session_alive(&self) -> bool {
        self.0.activation.load(Ordering::Acquire) & STOPPED == 0 && !self.0.sink.is_closed()
    }

    /// C1 lifecycle authority loss also revokes selected native output
    /// independently of queue or engine progress. Keep the existing exit
    /// reason: this is cancellation, not a competing session stop.
    pub(crate) fn revoke_output_for_lifecycle(&self, availability: OutputAvailability) {
        if !self.0.output_owner_claimed.load(Ordering::Acquire) {
            return;
        }
        loop {
            let expected = self.output_state();
            if expected.availability == availability {
                break;
            }
            match self.advance_output_state(expected, availability) {
                Err(ActivationError::Stale) => continue,
                _ => break,
            }
        }
    }

    pub(crate) fn claim_output_owner(&self) -> bool {
        !self.0.output_owner_claimed.swap(true, Ordering::AcqRel)
    }

    pub(crate) fn register_output_cancel_waker(&self, waker: &std::task::Waker) {
        self.0.output_cancel_waker.register(waker);
        self.0
            .sink
            .document_epoch()
            .register_output_cancel_waker(waker);
    }

    pub(crate) fn output_receipt_belongs(
        &self,
        receipt: &crate::events::AdmittedObservation,
    ) -> bool {
        receipt.belongs_to(&self.0.sink)
    }

    pub(crate) fn output_document_current(&self, expected: u64) -> bool {
        self.0.sink.document_epoch().accepts(Some(expected))
    }

    /// Proposed W2 checkpoint: compare-and-advance the one shared output
    /// epoch. A stale health result cannot overwrite a concurrent stop.
    /// Non-usable transitions remain possible after terminal stop so that
    /// the independent native cancellation lane can still revoke callbacks.
    pub(crate) fn advance_output_state(
        &self,
        expected: OutputState,
        availability: OutputAvailability,
    ) -> Result<OutputState, ActivationError> {
        if availability == OutputAvailability::Usable
            && (self.0.activation.load(Ordering::Acquire) & STOPPED != 0 || self.0.sink.is_closed())
        {
            return Err(ActivationError::Stopped);
        }
        let old = expected.word().unwrap_or(3);
        let next = OutputState {
            epoch: expected
                .epoch
                .checked_add(1)
                .ok_or(ActivationError::Exhausted)?,
            availability,
        };
        let word = next.word().ok_or(ActivationError::Exhausted)?;
        self.0
            .output_word
            .compare_exchange(old, word, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| ActivationError::Stale)?;
        self.disarm();
        self.0.output_cancel_waker.wake();
        Ok(next)
    }

    /// The output owner already holds its invisible reservation and
    /// exclusive publication ledger. This first epoch read is the logical
    /// commit point *if* the subsequent monotonic C1/W1 checks all succeed.
    /// Nothing fallible may intervene before making the reservation visible.
    /// A later revocation cancels that original identity, never retags it.
    pub(crate) fn output_commit_command(&self, original: &CommandOutputOrigin, epoch: u64) -> bool {
        let word = self.0.output_word.load(Ordering::Acquire);
        let state = OutputState::from_word(word);
        state.epoch == epoch
            && state.availability == OutputAvailability::Usable
            && original.output_epoch() == epoch
            && original.origin.admission.upgrade().is_some_and(|owner| {
                Arc::ptr_eq(&self.0, &owner.0)
                    && owner.authority(
                        original.origin.snapshot,
                        original.origin.snapshot.armed_token(),
                    )
            })
    }

    /// Same commitment rule for C1-acquired observations (not keyboard
    /// commands). A passive observation need not possess an armed key token.
    pub(crate) fn output_commit_observation(
        &self,
        lease: LiveLease,
        document_epoch: u64,
        epoch: u64,
    ) -> bool {
        let state = OutputState::from_word(self.0.output_word.load(Ordering::Acquire));
        state.epoch == epoch
            && state.availability == OutputAvailability::Usable
            && self.0.activation.load(Ordering::Acquire) & STOPPED == 0
            && !self.0.sleeping.load(Ordering::Acquire)
            && self
                .0
                .sink
                .output_observation_authority(lease, document_epoch)
            && self.output_state() == state
    }

    /// Ongoing reading is not a renewed command. Require the independently
    /// refreshed C1 lease for the exact original generation/context and
    /// document epoch, and the original selected output epoch. No input
    /// activation or old command deadline is extended.
    pub(crate) fn reading_session_authority(
        &self,
        original: &CommandOutputOrigin,
    ) -> Result<bool, ErrorCode> {
        let state = self.output_state();
        let context = original.live_context();
        // Definite invalidations win even if a C1 writer is contended.
        if state.epoch != original.output_epoch()
            || state.availability != OutputAvailability::Usable
            || !self.output_session_alive()
            || !self.output_document_current(original.document_epoch())
            || self.0.sleeping.load(Ordering::Acquire)
            || self.0.resync_word.load(Ordering::Acquire) & 1 != 0
        {
            return Ok(false);
        }
        let Some(provider) = context.resolved.scope.provider else {
            return Ok(false);
        };
        let lease = self.0.sink.reading_live_lease(provider)?;
        Ok(lease.is_some_and(|lease| {
            lease.generation == original.generation()
                && lease.context == context
                && self
                    .0
                    .sink
                    .output_observation_authority(lease, original.document_epoch())
        }) && self.output_state() == state)
    }

    pub(crate) fn output_capture_lease(
        &self,
        source: okur_core::semantic_contract::SourceRef,
    ) -> Option<(LiveLease, u64)> {
        let document_epoch = self.0.sink.document_epoch().current();
        let lease = self.0.sink.live_lease(source.provider?)?;
        (lease.context.resolved.scope.session == source.session
            && lease.context.sensitivity == Sensitivity::Ordinary
            && self.0.sink.registered_query_source(source, lease.context)
            && self
                .0
                .sink
                .output_observation_authority(lease, document_epoch))
        .then_some((lease, document_epoch))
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
            modifier_release: None,
            bypass: BypassState::Idle,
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

    /// Called after emergency stop/retirement, even if reducer abort timed
    /// out. Ready entries cancel; running entries retain their charge and
    /// receive an explicit nonterminal inventory record. The existing
    /// Work token remains the only terminal authority.
    pub(crate) fn shutdown_inventory(&self) -> Vec<UnresolvedCommand> {
        self.emergency_stop();
        self.0.shutdown_accounting.store(true, Ordering::Release);
        self.cancel_queued();
        let running: Vec<_> = self.lock_state().lane.running().collect();
        let broker = self.0.sink.native_broker();
        let unresolved = running
            .into_iter()
            .map(|(id, intent, phase)| {
                let native = match phase {
                    RunningPhase::NativeLinked {
                        provider, request, ..
                    } => Some(broker.command_shutdown_progress(provider, request, id)),
                    RunningPhase::NativeSubmitting => Some(NativeShutdownProgress::Unresolved),
                    _ => None,
                };
                UnresolvedCommand {
                    id,
                    intent,
                    phase,
                    native,
                }
            })
            .collect();
        self.drain_shutdown_terminals();
        tracing::warn!(accounting = ?self.accounting(), "shared shutdown command inventory");
        unresolved
    }

    pub fn accounting(&self) -> CommandAccounting {
        self.lock_state().lane.accounting()
    }

    fn drain_shutdown_terminals(&self) {
        while let Some(terminal) = self.take_terminal() {
            tracing::warn!(command_id = terminal.id.get(), ?terminal.outcome,
                native = ?terminal.native, "shared shutdown command terminal");
        }
    }

    fn settle_work(
        &self,
        id: CommandId,
        outcome: TerminalOutcome,
        evidence: CommandEvidence,
    ) -> Result<(), LaneError> {
        self.lock_state()
            .lane
            .finish_with_evidence(id, outcome, evidence)?;
        if self.0.shutdown_accounting.load(Ordering::Acquire) {
            self.drain_shutdown_terminals();
        }
        Ok(())
    }

    /// Install one bounded terminal diagnostics consumer before activation.
    /// Observers receive content-free records only after lane consumption
    /// and outside the mutex. This does not establish fixture evidence.
    pub fn register_terminal_observer(
        &self,
        observer: Arc<TerminalObserver>,
    ) -> Result<(), ActivationError> {
        self.0
            .terminal_observer
            .set(observer)
            .map_err(|_| ActivationError::OwnerAlreadyClaimed)
    }

    pub(crate) fn take_terminal(&self) -> Option<TerminalRecord> {
        let (id, intent, outcome, evidence) = self.lock_state().lane.next_terminal()?;
        let record = TerminalRecord {
            id,
            intent,
            outcome,
            native: evidence.native,
            scalar_queries: evidence.scalar_queries,
        };
        if let Some(observer) = self.0.terminal_observer.get() {
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| observer(&record))).is_err()
            {
                self.0.sink.fault("command diagnostics consumer failed");
            }
        }
        Some(record)
    }

    pub fn occupied(&self) -> usize {
        self.lock_state().lane.occupied()
    }
    pub fn charged_bytes(&self) -> usize {
        self.lock_state().lane.charged_bytes()
    }
}

/// Only the existing reducer owns this short-lived pause. It is not a
/// new activation epoch and never blocks the callback.
pub(crate) struct ReductionPause<'a>(&'a CommandAdmission);
impl Drop for ReductionPause<'_> {
    fn drop(&mut self) {
        self.0 .0.reduction_paused.store(false, Ordering::Release);
    }
}

/// Independent recovery gesture/control-pipe capability. A native adapter
/// must still acknowledge physical removal/drain independently.
#[derive(Clone)]
pub struct EmergencyControl(CommandAdmission);
impl EmergencyControl {
    pub fn stop(&self) {
        self.0.emergency_stop();
    }
    pub fn state(&self) -> ActivationState {
        self.0.activation_state()
    }
    pub fn sleep(&self) {
        self.0.sleep();
    }
    pub fn resume(&self) -> Result<(), ActivationError> {
        self.0.resume_from_sleep()
    }
}

impl CommandAdmission {
    pub fn emergency_control(&self) -> EmergencyControl {
        EmergencyControl(self.clone())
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
    pub(crate) fn admission_handle(&self) -> CommandAdmission {
        self.admission.clone()
    }

    pub(crate) fn revoke_readiness(&self) {
        self.admission.disarm();
        self.admission.fixture_ready(0);
    }

    pub(crate) fn take_next(&mut self) -> Option<CommandWork> {
        self.admission.take_next()
    }

    pub(crate) fn take_terminal(&mut self) -> Option<TerminalRecord> {
        self.admission.take_terminal()
    }
}

/// W2 gets structural command origin and an invalidation check, never
/// permission to speak merely because a command was accepted. Final
/// publication, cancellation and acoustic evidence remain W2 obligations.
#[derive(Clone)]
pub struct CommandOutputOrigin {
    origin: CommandOrigin,
}
impl CommandOutputOrigin {
    pub fn command_id(&self) -> CommandId {
        self.origin.command_id()
    }
    pub fn scope(&self) -> Scope {
        self.origin.scope()
    }
    pub fn generation(&self) -> u64 {
        self.origin.generation()
    }
    pub fn output_epoch(&self) -> u64 {
        OutputState::from_word(self.origin.snapshot.preparation.output_word).epoch
    }
    pub(crate) fn reading_generation(&self) -> u64 {
        self.origin.reading_generation
    }
    pub(crate) fn is_say_all(&self) -> bool {
        self.origin.command.output_policy_intent()
            == Some(okur_core::command::migration::OutputPolicyIntent::StartContinuousRead)
    }
    pub(crate) fn speaks_on_demand(&self) -> bool {
        self.origin.command.speaks_on_demand()
    }
    pub(crate) fn document_epoch(&self) -> u64 {
        self.origin.snapshot.eligibility.document_epoch
    }
    pub(crate) fn live_context(&self) -> crate::events::LiveContext {
        self.origin.snapshot.eligibility.lease.context
    }
    pub fn is_current(&self) -> bool {
        self.origin.current()
    }
    pub fn scope_state(&self) -> okur_core::semantic_contract::ScopeState {
        self.origin.snapshot.eligibility.lease.context.resolved
    }

    pub fn expires_at(&self) -> Instant {
        self.origin
            .snapshot
            .eligibility
            .expires_at
            .min(self.origin.snapshot.eligibility.lease.expires_at)
    }

    pub fn sensitivity(&self) -> Sensitivity {
        self.origin.snapshot.eligibility.lease.context.sensitivity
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
    pub(crate) fn mark_phase(&self, phase: RunningPhase) -> Result<(), LaneError> {
        self.admission
            .lock_state()
            .lane
            .set_running_phase(self.id, phase)
    }

    fn mark_native_link(&self) -> Result<(), ErrorCode> {
        let link = self.native.as_ref().ok_or(ErrorCode::Stale)?;
        self.mark_phase(RunningPhase::NativeLinked {
            provider: link.provider,
            request: link.id,
            operation: link.operation,
        })
        .map_err(|_| ErrorCode::Fault)
    }

    pub fn id(&self) -> CommandId {
        self.id
    }
    pub fn intent(&self) -> CommandIntent {
        self.intent
    }

    pub fn output_origin(&self) -> CommandOutputOrigin {
        CommandOutputOrigin {
            origin: CommandOrigin {
                admission: WeakCommandAdmission(Arc::downgrade(&self.admission.0)),
                snapshot: self.intent.snapshot,
                command_id: self.id,
                command: self.intent.command,
                reading_generation: self.intent.reading_generation,
            },
        }
    }

    pub fn stale_outcome(&self) -> Option<TerminalOutcome> {
        self.admission.stale_outcome(self.intent.snapshot)
    }

    /// Only the exact running preview settings command can commit the
    /// one-way cut. No later activation or unrelated command may do so.
    pub(crate) fn cut_preview_settings_input(&self) -> Result<(), ErrorCode> {
        if self.intent.command != &Command::SettingsCenter {
            return Err(ErrorCode::Unsupported);
        }
        self.admission
            .cut_preview_settings_input(self.intent.snapshot)
    }

    /// Submit one structural request through the existing C1 ledger. The
    /// actual operation must be delivered on the registered native owner.
    /// No native effect is inferred from submission. The work stays charged
    /// until its broker terminal is consumed. Never retry an uncertain action.
    #[cfg(test)]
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
            reading_generation: self.intent.reading_generation,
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
        self.mark_native_link()?;
        Ok(())
    }

    /// One explicitly bound Activate command, restricted to the original
    /// noneditable ordinary focused object and exact original revision.
    /// No retry or target re-resolution by the reducer. The native owner
    /// independently resolves the target and reports actual postconditions.
    pub(crate) fn begin_native_activation(mut self) -> Result<Self, ErrorCode> {
        use okur_core::semantic_contract::*;
        let snapshot = self.intent.snapshot;
        let e = snapshot.eligibility;
        let result = (|| {
            if self.intent.command != &Command::Activate
                || !e.native_activate_supported
                || !ExecutionRoutes::focus_eligible(snapshot)
            {
                return Err(ErrorCode::Unsupported);
            }
            if self.stale_outcome().is_some() {
                return Err(ErrorCode::Stale);
            }
            let resolved = e.lease.context.resolved;
            let provider = resolved.scope.provider.ok_or(ErrorCode::Stale)?;
            let target = resolved.object.ok_or(ErrorCode::Stale)?;
            let revision = resolved
                .revision
                .filter(|r| r.object == target)
                .ok_or(ErrorCode::Stale)?;
            let remaining = e
                .expires_at
                .min(e.lease.expires_at)
                .saturating_duration_since(Instant::now());
            let broker = self.admission.0.sink.native_broker();
            let deadline = broker
                .deadline_after(remaining.min(std::time::Duration::from_millis(75)))
                .ok_or(ErrorCode::Deadline)?;
            let cancellation = CancellationToken::new();
            let meta = RequestMeta {
                id: RequestId::FIRST,
                scope: resolved.scope,
                target: RequestTarget::Object(target),
                required_match: ScopeMatch::ObjectRevision,
                revision: Some(revision),
                text_revision: None,
                deadline,
                budget: Budget {
                    max_items: 1,
                    max_bytes: 1024,
                    max_depth: 1,
                },
                cancellation: cancellation.clone(),
                capability: Capability::Activate,
            };
            let origin = CommandOrigin {
                admission: WeakCommandAdmission(Arc::downgrade(&self.admission.0)),
                snapshot,
                command_id: self.id,
                command: self.intent.command,
                reading_generation: self.intent.reading_generation,
            };
            self.mark_phase(RunningPhase::NativeSubmitting)
                .map_err(|_| ErrorCode::Fault)?;
            let id = broker.submit_planned_activation(origin, meta)?;
            self.native = Some(NativeLink {
                provider,
                id,
                operation: NativeOperation::Action,
                cancellation,
                scalar_step: None,
            });
            self.mark_native_link()?;
            Ok(())
        })();
        if let Err(code) = result {
            let outcome = self.stale_outcome().unwrap_or(match code {
                ErrorCode::Unsupported => TerminalOutcome::Unsupported,
                ErrorCode::Stale => TerminalOutcome::CancelledStale,
                _ => TerminalOutcome::Failed,
            });
            self.finish(outcome).map_err(|_| ErrorCode::Fault)?;
            return Err(code);
        }
        Ok(self)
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
            .settle_work(self.id, outcome, self.evidence)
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
            .settle_work(self.id, outcome, self.evidence)?;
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
                    Some(RequestTerminal::ActionObserved(_)) => TerminalOutcome::Completed,
                    Some(RequestTerminal::OutcomeUnknown(_)) | None => {
                        self.admission
                            .0
                            .sink
                            .fault("command native coordinator abandoned after possible effect");
                        TerminalOutcome::OutcomeUnknown
                    }
                }
            } else if self.dispatched
                || self.admission.lock_state().lane.running_phase(self.id)
                    == Some(RunningPhase::SemanticExecuting)
            {
                TerminalOutcome::OutcomeUnknown
            } else {
                self.stale_outcome().unwrap_or(TerminalOutcome::Failed)
            };
            if self
                .admission
                .settle_work(self.id, outcome, self.evidence)
                .is_err()
            {
                self.admission
                    .0
                    .sink
                    .fault("running command lost its terminal slot");
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Owned {
    pair: PairId,
    snapshot: EligibilitySnapshot,
    command: Option<&'static Command>,
    modifier: Option<Key>,
    modifier_use: ModifierUse,
}

#[derive(Clone, Copy)]
struct Held {
    physical: PhysicalKey,
    owned: Option<Owned>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BypassState {
    Idle,
    WaitingForClear,
    Armed,
    Passing,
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
    modifier_release: Option<ModifierRelease>,
    bypass: BypassState,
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

    /// Adapter calls this on an actual native observation that a requested
    /// suppression could not be applied. No late callback may turn a
    /// committed intent into Pass or manufacture a matching key-up.
    pub fn suppression_failed(&self, decision: InputDecision) {
        if !matches!(decision, InputDecision::Pass(_)) {
            self.mark_suppression_lost();
        }
    }

    pub fn held_owned(&self) -> usize {
        self.pairs
            .iter()
            .flatten()
            .filter(|held| held.owned.is_some())
            .count()
    }

    /// Native control owner requests a one-shot bypass, independent of
    /// command capacity. Wait until all existing held pairs have drained;
    /// then the next complete physical chord is application-owned. No
    /// synthetic replay or attempt to recover a swallowed modifier.
    pub fn pass_next_gesture(&mut self) -> Result<(), ActivationError> {
        if self.admission.pairing_uncertain()
            || self.admission.0.activation.load(Ordering::Acquire) & STOPPED != 0
        {
            return Err(ActivationError::Stopped);
        }
        if self.bypass != BypassState::Idle {
            return Err(ActivationError::Busy);
        }
        self.bypass = if self.pairs.iter().all(Option::is_none) {
            BypassState::Armed
        } else {
            BypassState::WaitingForClear
        };
        Ok(())
    }

    pub fn bypass_state(&self) -> BypassState {
        self.bypass
    }

    /// Called for each observed physical event, before the native callback
    /// returns. A missing/uncertain witness never authorizes a new owned down.
    pub fn offer(&mut self, event: &NativeInput) -> InputDecision {
        self.modifier_release = None;
        if self.bypass == BypassState::Armed
            && event.origin == InputOrigin::Physical
            && event.logical.is_down
            && !event.logical.is_repeat
        {
            self.bypass = BypassState::Passing;
        }
        let result = self.offer_inner(event);
        if self.bypass != BypassState::Idle && self.pairs.iter().all(Option::is_none) {
            self.bypass = match self.bypass {
                BypassState::WaitingForClear => BypassState::Armed,
                BypassState::Passing => BypassState::Idle,
                other => other,
            };
        }
        if event.origin == InputOrigin::Physical && event.logical.is_down {
            // Track use only for already held local modifiers, with no
            // content or native reinjection. A passed chord precludes a
            // standalone-toggle interpretation even if flags were missing.
            for held in self.pairs.iter_mut().flatten() {
                let Some(owned) = held.owned.as_mut() else {
                    continue;
                };
                if owned.modifier.is_none() {
                    continue;
                }
                if held.physical == event.physical {
                    if event.logical.is_repeat && owned.modifier_use == ModifierUse::Standalone {
                        owned.modifier_use = ModifierUse::Repeated;
                    }
                } else {
                    match result {
                        InputDecision::ConsumeCommand { .. }
                            if owned.modifier_use != ModifierUse::NativeChord =>
                        {
                            owned.modifier_use = ModifierUse::ReaderChord;
                        }
                        _ => owned.modifier_use = ModifierUse::NativeChord,
                    }
                }
            }
        }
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

    /// Inspect immediately after the matching native modifier up. A local
    /// standalone release is not permission to synthesize a native event.
    /// An adapter may apply a separately qualified OS-specific toggle only
    /// when its physical/local semantics are known. Revoked means no toggle.
    pub fn take_modifier_release(&mut self) -> Option<ModifierRelease> {
        self.modifier_release.take()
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
                if let Some(owned) = held.owned {
                    if let Some(logical_modifier) = owned.modifier {
                        let usage = if self
                            .admission
                            .authority(owned.snapshot, owned.snapshot.armed_token())
                            && event.authority
                                == NativeAuthority::Current(owned.snapshot.eligibility.native)
                        {
                            owned.modifier_use
                        } else {
                            ModifierUse::Revoked
                        };
                        self.modifier_release = Some(ModifierRelease {
                            pair: owned.pair,
                            logical_modifier,
                            usage,
                        });
                    }
                }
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
        if matches!(
            self.bypass,
            BypassState::Passing | BypassState::WaitingForClear
        ) {
            return Pass(PassReason::Bypass);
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
        if !self
            .admission
            .ready_for_generation(snapshot.eligibility.lease.generation)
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
            if !event.modifier_local
                || !self
                    .admission
                    .ready_for_generation(snapshot.eligibility.lease.generation)
                || !self.admission.authority(snapshot, snapshot.armed_token())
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
                    modifier_use: ModifierUse::Standalone,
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
        let Some(command) = state.profile.resolve_in(
            &resolved,
            context,
            snapshot.eligibility.mode,
            Some(snapshot.eligibility.native.scope),
        ) else {
            return Pass(PassReason::Unbound);
        };
        if !self.admission.command_route_ready(command, snapshot) {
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
        let reading_generation = self.admission.reading_generation();
        if !self.admission.command_route_ready(command, snapshot)
            || !self.admission.authority(snapshot, snapshot.armed_token())
            || self.admission.reading_generation() != reading_generation
        {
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
                modifier_use: ModifierUse::Standalone,
            }),
        });
        self.next_pair = next_pair;
        let intent = CommandIntent {
            command,
            snapshot,
            pair,
            accepted_at: Instant::now(),
            repeat: false,
            reading_generation,
        };
        let id = if command == &Command::PassKeyThrough {
            // The triggering chord is still held. No subsequent initial
            // down may become reader-owned until it has drained and the
            // next full physical gesture has passed.
            self.bypass = BypassState::WaitingForClear;
            reservation.commit_terminal(
                intent,
                TerminalOutcome::Completed,
                CommandEvidence::default(),
            )
        } else {
            reservation.commit(intent)
        };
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
            || !self.admission.0.routes.ready(
                snapshot.eligibility.lease.generation,
                self.admission
                    .0
                    .fixture_ready_generation
                    .load(Ordering::Acquire),
            )
            || !self.admission.command_route_ready(command, snapshot)
        {
            return None;
        }
        let reservation = state.lane.reserve().ok()?;
        let reading_generation = self.admission.reading_generation();
        if !self.admission.command_route_ready(command, snapshot)
            || !self.admission.authority(snapshot, snapshot.armed_token())
            || self.admission.reading_generation() != reading_generation
        {
            return None;
        }
        let id = reservation.commit(CommandIntent {
            command,
            snapshot,
            pair: owned.pair,
            accepted_at: Instant::now(),
            repeat: true,
            reading_generation,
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
pub(crate) mod tests {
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

    pub(crate) struct Fixture {
        pub(crate) sink: EventSink,
        _receiver: EventReceiver,
        admission: CommandAdmission,
        owner: Box<InputOwner>,
        pub(crate) reducer: CommandReducer,
        pub(crate) context: LiveContext,
        pub(crate) eligibility: Eligibility,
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
            CommandAdmission::new_contract_test(sink.clone(), profile)
        }
        .checked()?;
        // Keep the fixed production inventory in place across test fixture
        // construction; do not repeatedly move it through returned tuples.
        let owner = Box::new(admission.claim_input_owner().checked()?);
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
            focus_read_supported: true,
            native_activate_supported: false,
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

    pub(crate) fn rearm(f: &mut Fixture) -> Result<(), String> {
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
    fn unattached_production_lane_cannot_capture_any_key() -> Result<(), String> {
        let (sink, _receiver) = EventSink::bounded(4, || {});
        let profile = CommandProfile::inherited(1, KeyboardSettings::default()).checked()?;
        let admission = CommandAdmission::new(sink.clone(), profile).checked()?;
        let mut owner = admission.claim_input_owner().checked()?;
        let reference = fixture(Fact::Known(false))?;
        let generation = sink
            .publish_live_contexts(0, &[reference.context])
            .checked()?;
        let lease = sink.live_lease(ProviderInstanceId::FIRST).checked()?;
        admission
            .publish_output_state(OutputState {
                epoch: 1,
                availability: OutputAvailability::Usable,
            })
            .checked()?;
        let prep = admission.begin_prepare().checked()?;
        let eligibility = Eligibility {
            observed_at: Instant::now(),
            lease,
            document_epoch: sink.document_epoch().current(),
            expires_at: lease.expires_at,
            ..reference.eligibility
        };
        assert_eq!(generation, lease.generation);
        assert_eq!(
            admission.publish(prep, eligibility),
            Err(ActivationError::InvalidContext)
        );
        for (key, code) in [(Key::Insert, 50), (Key::Alpha('H'), 1), (Key::Tab, 2)] {
            let down = input(&reference, key, code, true);
            let up = input(&reference, key, code, false);
            assert!(matches!(owner.offer(&down), InputDecision::Pass(_)));
            assert!(matches!(owner.offer(&up), InputDecision::Pass(_)));
        }
        assert_eq!(admission.occupied(), 0);
        assert_eq!(owner.held_owned(), 0);
        Ok(())
    }

    #[test]
    fn inherited_pass_key_command_commits_local_terminal_once() -> Result<(), String> {
        let mut f = fixture_with_policy(Fact::Known(false), true)?;
        f.admission.fixture_ready(f.eligibility.lease.generation);
        let observer_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = observer_count.clone();
        // Observer runs after the lane slot is freed; it may safely inspect
        // accounting without re-entering the native input path.
        let inspect = WeakCommandAdmission(Arc::downgrade(&f.admission.0));
        f.admission
            .register_terminal_observer(Arc::new(move |record| {
                assert_eq!(record.intent.command, &Command::PassKeyThrough);
                assert_eq!(inspect.upgrade().map(|a| a.occupied()), Some(0));
                count.fetch_add(1, Ordering::Relaxed);
            }))
            .checked()?;
        let modifier = input(&f, Key::Insert, 50, true);
        assert!(matches!(
            f.owner.offer(&modifier),
            InputDecision::ConsumeLocal(_)
        ));
        let mut down = input(&f, Key::Digit(3), 1, true);
        down.logical.modifiers.insert = true;
        let (id, pair) = committed(f.owner.offer(&down))?;
        assert!(f.reducer.take_next().is_none());
        let record = f.reducer.take_terminal().checked()?;
        assert_eq!(record.id, id);
        assert_eq!(record.outcome, TerminalOutcome::Completed);
        assert!(record.native.is_none());
        assert_eq!(observer_count.load(Ordering::Relaxed), 1);
        assert!(f.reducer.take_terminal().is_none());
        let up = input(&f, Key::Digit(3), 1, false);
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        let up = input(&f, Key::Insert, 50, false);
        assert!(matches!(f.owner.offer(&up), InputDecision::ConsumeLocal(_)));
        assert_eq!(f.owner.bypass_state(), BypassState::Armed);
        let down = input(&f, Key::Alpha('H'), 1, true);
        let up = input(&f, Key::Alpha('H'), 1, false);
        assert_eq!(
            f.owner.offer(&down),
            InputDecision::Pass(PassReason::Bypass)
        );
        assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
        assert_eq!(f.owner.bypass_state(), BypassState::Idle);
        Ok(())
    }

    #[test]
    fn one_shot_bypass_waits_for_held_reader_modifier_and_passes_complete_next_chord(
    ) -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let modifier = input(&f, Key::Insert, 50, true);
        let InputDecision::ConsumeLocal(pair) = f.owner.offer(&modifier) else {
            return Err("modifier missing".into());
        };
        f.owner.pass_next_gesture().checked()?;
        assert_eq!(f.owner.bypass_state(), BypassState::WaitingForClear);
        let up = input(&f, Key::Insert, 50, false);
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        assert_eq!(f.owner.bypass_state(), BypassState::Armed);
        let modifier = input(&f, Key::Insert, 50, true);
        assert_eq!(
            f.owner.offer(&modifier),
            InputDecision::Pass(PassReason::Bypass)
        );
        let mut down = input(&f, Key::Tab, 1, true);
        down.logical.modifiers.insert = true;
        assert_eq!(
            f.owner.offer(&down),
            InputDecision::Pass(PassReason::Bypass)
        );
        down.logical.is_repeat = true;
        assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
        let up = input(&f, Key::Tab, 1, false);
        assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
        assert_eq!(f.owner.bypass_state(), BypassState::Passing);
        let up = input(&f, Key::Insert, 50, false);
        assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
        assert_eq!(f.owner.bypass_state(), BypassState::Idle);
        assert_eq!(f.admission.occupied(), 0);
        let down = input(&f, Key::Alpha('H'), 1, true);
        let up = input(&f, Key::Alpha('H'), 1, false);
        let (_, pair) = committed(f.owner.offer(&down))?;
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        Ok(())
    }

    #[test]
    fn sleep_is_recoverable_but_emergency_is_not() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let down = input(&f, Key::Alpha('H'), 1, true);
        let up = input(&f, Key::Alpha('H'), 1, false);
        let (_, pair) = committed(f.owner.offer(&down))?;
        let control = f.admission.emergency_control();
        control.sleep();
        assert_eq!(control.state(), ActivationState::Sleeping);
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
        assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
        assert_eq!(f.admission.begin_prepare(), Err(ActivationError::Sleeping));
        assert_eq!(f.admission.cancel_queued(), 1);
        assert_eq!(
            f.reducer.take_terminal().checked()?.outcome,
            TerminalOutcome::CancelledStale
        );
        control.resume().checked()?;
        assert_eq!(control.state(), ActivationState::Disarmed);
        assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
        assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
        rearm(&mut f)?;
        let down = input(&f, Key::Alpha('H'), 1, true);
        let up = input(&f, Key::Alpha('H'), 1, false);
        let (_, pair) = committed(f.owner.offer(&down))?;
        control.stop();
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        assert_eq!(control.resume(), Err(ActivationError::Stopped));
        Ok(())
    }

    #[test]
    fn reader_modifier_release_distinguishes_standalone_chord_repeat_and_revocation(
    ) -> Result<(), String> {
        for expected in [
            ModifierUse::Standalone,
            ModifierUse::Repeated,
            ModifierUse::ReaderChord,
            ModifierUse::NativeChord,
            ModifierUse::Revoked,
        ] {
            let mut f = fixture(Fact::Known(false))?;
            let modifier = input(&f, Key::Insert, 50, true);
            let InputDecision::ConsumeLocal(pair) = f.owner.offer(&modifier) else {
                return Err("modifier not captured".into());
            };
            match expected {
                ModifierUse::Standalone => {}
                ModifierUse::Repeated => {
                    let mut repeat = input(&f, Key::Insert, 50, true);
                    repeat.logical.is_repeat = true;
                    assert_eq!(f.owner.offer(&repeat), InputDecision::ConsumeLocal(pair));
                }
                ModifierUse::ReaderChord => {
                    let mut down = input(&f, Key::Tab, 1, true);
                    down.logical.modifiers.insert = true;
                    let (_, command_pair) = committed(f.owner.offer(&down))?;
                    let up = input(&f, Key::Tab, 1, false);
                    assert_eq!(
                        f.owner.offer(&up),
                        InputDecision::ConsumeLocal(command_pair)
                    );
                }
                ModifierUse::NativeChord => {
                    let mut down = input(&f, Key::Alpha('Z'), 1, true);
                    down.system = SystemGesture::Reserved;
                    down.logical.modifiers.insert = true;
                    assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
                    let up = input(&f, Key::Alpha('Z'), 1, false);
                    assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
                }
                ModifierUse::Revoked => f.admission.disarm(),
            }
            let up = input(&f, Key::Insert, 50, false);
            assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
            assert_eq!(
                f.owner.take_modifier_release(),
                Some(ModifierRelease {
                    pair,
                    logical_modifier: Key::Insert,
                    usage: expected
                })
            );
            assert!(f.owner.take_modifier_release().is_none());
        }
        Ok(())
    }

    #[test]
    fn output_epoch_revokes_commit_and_original_w2_ticket_without_runtime_fault(
    ) -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let down = input(&f, Key::Alpha('H'), 1, true);
        let up = input(&f, Key::Alpha('H'), 1, false);
        let (_, pair) = committed(f.owner.offer(&down))?;
        let work = f.reducer.take_next().checked()?;
        let origin = work.output_origin();
        assert_eq!(origin.output_epoch(), 1);
        assert!(origin.is_current());
        let admission = f.admission.clone();
        let hold = admission.lock_state();
        admission
            .publish_output_state(OutputState {
                epoch: 2,
                availability: OutputAvailability::MutedWithoutAlternative,
            })
            .checked()?;
        assert!(!origin.is_current());
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        assert_eq!(
            admission.output_state().availability,
            OutputAvailability::MutedWithoutAlternative
        );
        assert!(!f.sink.is_closed());
        drop(hold);
        work.finish(TerminalOutcome::CancelledStale).checked()?;
        assert_eq!(
            f.reducer.take_terminal().checked()?.outcome,
            TerminalOutcome::CancelledStale
        );
        assert_eq!(
            admission.publish_output_state(OutputState {
                epoch: 1,
                availability: OutputAvailability::Usable
            }),
            Err(ActivationError::InvalidRevision)
        );
        assert!(rearm(&mut f).is_err());
        admission
            .publish_output_state(OutputState {
                epoch: 3,
                availability: OutputAvailability::Usable,
            })
            .checked()?;
        rearm(&mut f)?;
        let down = input(&f, Key::Alpha('H'), 1, true);
        let up = input(&f, Key::Alpha('H'), 1, false);
        let (_, pair) = committed(f.owner.offer(&down))?;
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        let new = f.reducer.take_next().checked()?;
        assert_eq!(new.output_origin().output_epoch(), 3);
        assert!(new.output_origin().is_current());
        assert!(!origin.is_current());
        new.finish(TerminalOutcome::Completed).checked()?;
        Ok(())
    }

    #[test]
    fn output_revocation_between_reservation_and_commit_passes_input() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let admission = f.admission.clone();
        f.owner.commit_probe = Some(Box::new(move |after| {
            if !after {
                assert_eq!(
                    admission.publish_output_state(OutputState {
                        epoch: 2,
                        availability: OutputAvailability::Unavailable
                    }),
                    Ok(())
                );
            }
        }));
        let down = input(&f, Key::Alpha('H'), 1, true);
        let up = input(&f, Key::Alpha('H'), 1, false);
        assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
        assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
        assert_eq!(f.admission.occupied(), 0);
        Ok(())
    }

    #[test]
    fn independent_emergency_exit_bypasses_full_command_and_event_lanes() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let mut exits = crate::host::Exits::new();
        f.admission.connect_emergency_exit(exits.sender());
        for _ in 0..MAX_COMMANDS {
            let down = input(&f, Key::Alpha('H'), 1, true);
            let up = input(&f, Key::Alpha('H'), 1, false);
            let (_, pair) = committed(f.owner.offer(&down))?;
            assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        }
        // All ordinary capacity is held, but no fault is induced by an extra
        // event. The stop must not acquire either the lane or an engine lock.
        for _ in 0..4 {
            assert!(f.sink.send(okur_core::AccessibilityEvent::Focus(
                okur_core::event::FocusEvent::new(okur_core::Role::Button)
            )));
        }
        let emergency = f.admission.emergency_control();
        let hold = f.admission.lock_state();
        emergency.stop();
        emergency.stop();
        assert_eq!(
            exits.try_reason(),
            Some(crate::host::ExitReason::EmergencyStop)
        );
        assert_eq!(exits.try_reason(), None);
        assert_eq!(emergency.state(), ActivationState::Stopped);
        drop(hold);
        assert_eq!(f.admission.cancel_queued(), MAX_COMMANDS);
        let mut count = 0;
        while let Some(record) = f.reducer.take_terminal() {
            assert_eq!(record.outcome, TerminalOutcome::CancelledStop);
            count += 1;
        }
        assert_eq!(count, MAX_COMMANDS);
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

    pub(crate) fn reading_fixture(
    ) -> Result<(Fixture, crate::speech::output_port::OutputPort), String> {
        use crate::speech::output_port::{HealthEvidence, OutputPort, Route};
        let (mut f, _) = native_focus_fixture()?;
        let port = OutputPort::new(
            f.admission.clone(),
            f.context.resolved.scope.session,
            Route {
                backend_revision: 1,
                settings_revision: 1,
            },
        )
        .checked()?;
        let ticket = port.health_ticket().checked()?;
        port.report_health(
            ticket,
            HealthEvidence::SelectedUsable {
                observed_at: Instant::now(),
            },
        )
        .checked()?;
        f.eligibility.mode = ReaderMode::BrowseDocument;
        f.eligibility.lease = f.sink.live_lease(ProviderInstanceId::FIRST).checked()?;
        f.eligibility.expires_at = f
            .eligibility
            .lease
            .expires_at
            .min(port.health_deadline().checked()?);
        rearm(&mut f)?;
        Ok((f, port))
    }

    pub(crate) fn typed_reading_fixture() -> Result<
        (
            Fixture,
            crate::speech::output_port::FocusOutput,
            crate::speech::output_port::OutputConnection,
            crate::native_requests::NativeOwner,
        ),
        String,
    > {
        typed_reading_fixture_with_policy(false)
    }

    pub(crate) fn typed_reading_fixture_with_policy(
        preview: bool,
    ) -> Result<
        (
            Fixture,
            crate::speech::output_port::FocusOutput,
            crate::speech::output_port::OutputConnection,
            crate::native_requests::NativeOwner,
        ),
        String,
    > {
        use crate::host::SharedFocusOutput;
        use crate::speech::output_port::{FocusOutput, HealthEvidence, Route};
        let (reference, source) = native_focus_fixture()?;
        let (sink, receiver) = EventSink::bounded(256, || {});
        let generation = sink
            .publish_live_contexts(0, &[reference.context])
            .checked()?;
        sink.register_live_source(generation, source).checked()?;
        let profile = CommandProfile::inherited(1, KeyboardSettings::default()).checked()?;
        let admission = if preview {
            CommandAdmission::new_typed_preview(sink.clone(), profile)
        } else {
            CommandAdmission::new_typed_reading(sink.clone(), profile)
        }
        .checked()?;
        let owner = Box::new(admission.claim_input_owner().checked()?);
        let reducer = admission.claim_reducer().checked()?;
        let native = sink
            .native_broker()
            .register_owner(ProviderInstanceId::FIRST)
            .checked()?;
        native
            .register_command_waker(std::task::Waker::noop())
            .checked()?;
        let (mut output, connection) = FocusOutput::new(
            reference.context.resolved.scope.session,
            Route {
                backend_revision: 1,
                settings_revision: 1,
            },
        );
        output.attach(&admission).checked()?;
        let port = connection.port().checked()?;
        let ticket = port.health_ticket().checked()?;
        port.report_health(
            ticket,
            HealthEvidence::SelectedUsable {
                observed_at: Instant::now(),
            },
        )
        .checked()?;
        let lease = sink.live_lease(ProviderInstanceId::FIRST).checked()?;
        let document_epoch = sink.document_epoch().current();
        let expires_at = lease.expires_at.min(port.health_deadline().checked()?);
        let mut f = Fixture {
            sink,
            _receiver: receiver,
            admission,
            owner,
            reducer,
            context: reference.context,
            eligibility: Eligibility {
                lease,
                document_epoch,
                expires_at,
                mode: ReaderMode::BrowseDocument,
                ..reference.eligibility
            },
        };
        // Neither usable output nor registered native owner suffices
        // without an actual original document and host readiness.
        assert!(rearm(&mut f).is_err());
        Ok((f, output, connection, native))
    }

    pub(crate) fn queue_reading(f: &mut Fixture) -> Result<CommandId, String> {
        let modifier = input(f, Key::Insert, 50, true);
        assert!(matches!(
            f.owner.offer(&modifier),
            InputDecision::ConsumeLocal(_)
        ));
        let mut down = input(f, Key::DownArrow, 1, true);
        down.logical.modifiers.insert = true;
        let (id, pair) = committed(f.owner.offer(&down))?;
        let up = input(f, Key::DownArrow, 1, false);
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        let up = input(f, Key::Insert, 50, false);
        assert!(matches!(f.owner.offer(&up), InputDecision::ConsumeLocal(_)));
        Ok(id)
    }

    #[test]
    fn selected_profile_preview_settings_is_explicit_and_cut_cannot_rearm() -> Result<(), String> {
        for preview in [false, true] {
            let (mut f, _output, _connection, _native) =
                typed_reading_fixture_with_policy(preview)?;
            let generation = f.eligibility.lease.generation;
            f.eligibility.mode = ReaderMode::NativeFocus;
            f.admission.publish_fixture_readiness(generation, false);
            rearm(&mut f)?;
            let modifier = input(&f, Key::Insert, 50, true);
            assert!(matches!(
                f.owner.offer(&modifier),
                InputDecision::ConsumeLocal(_)
            ));
            let mut down = input(&f, Key::Digit(6), 7, true);
            down.logical.modifiers.insert = true;
            let decision = f.owner.offer(&down);
            if preview {
                let (id, pair) = committed(decision)?;
                let work = f.reducer.take_next().checked()?;
                assert_eq!(work.id(), id);
                assert_eq!(work.intent().command, &Command::SettingsCenter);
                work.cut_preview_settings_input().checked()?;
                let up = input(&f, Key::Digit(6), 7, false);
                assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
                work.finish(TerminalOutcome::CancelledBeforeExecution)
                    .checked()?;
                f.admission.publish_fixture_readiness(generation, true);
                assert!(!f.admission.ready_for_generation(generation));
                assert!(rearm(&mut f).is_err());
            } else {
                assert!(!matches!(decision, InputDecision::ConsumeCommand { .. }));
                let up = input(&f, Key::Digit(6), 7, false);
                let _ = f.owner.offer(&up);
                assert!(f.reducer.take_next().is_none());
                assert!(!f.admission.0.preview_settings_cut.load(Ordering::Acquire));
            }
            let up = input(&f, Key::Insert, 50, false);
            assert!(matches!(f.owner.offer(&up), InputDecision::ConsumeLocal(_)));
        }
        Ok(())
    }

    #[test]
    fn selected_profile_preview_second_preparation_requires_fresh_epoch() -> Result<(), String> {
        let (mut f, _output, _connection, _native) = typed_reading_fixture_with_policy(true)?;
        let generation = f.eligibility.lease.generation;
        // Exercise the actual C1 publication and paired settings command.
        // A second preparation in the original scope cannot reuse an epoch.
        f.eligibility.mode = ReaderMode::NativeFocus;
        f.admission.publish_fixture_readiness(generation, false);
        rearm(&mut f)?;
        let first = f.eligibility.native;
        let stale_preparation = f.admission.begin_prepare().checked()?;
        f.eligibility.observed_at = Instant::now();
        assert_eq!(
            f.admission.publish(stale_preparation, f.eligibility),
            Err(ActivationError::Stale)
        );
        rearm(&mut f)?;
        assert_eq!(f.eligibility.native.input_epoch, first.input_epoch + 1);
        assert_eq!(f.eligibility.native.scope, first.scope);
        let id = queue_preview_settings(&mut f)?;
        let work = f.reducer.take_next().checked()?;
        assert_eq!(work.id(), id);
        assert_eq!(work.intent().command, &Command::SettingsCenter);
        work.cut_preview_settings_input().checked()?;
        work.finish(TerminalOutcome::CancelledBeforeExecution)
            .checked()?;
        assert!(!f.admission.ready_for_generation(generation));
        assert!(rearm(&mut f).is_err());
        Ok(())
    }

    #[test]
    fn selected_profile_preview_provider_retirement_is_explicit_and_one_way() -> Result<(), String>
    {
        let (mut f, _output, _connection, mut native) = typed_reading_fixture_with_policy(true)?;
        let generation = f.eligibility.lease.generation;
        let epoch = f.eligibility.document_epoch;
        let context = f.eligibility.lease.context;
        let provider = context.resolved.scope.provider.checked()?;
        f.eligibility.mode = ReaderMode::NativeFocus;
        f.admission.publish_fixture_readiness(generation, false);
        rearm(&mut f)?;
        // No cut, no intentional retirement.
        assert_eq!(
            native.retire_for_preview_settings(generation, epoch, context),
            Err(ErrorCode::Stale)
        );
        assert!(!f.sink.is_closed());
        let broker = f.sink.native_broker();
        broker
            .submit(
                generation,
                request_meta(&f)?,
                crate::native_requests::NativeOperation::Query,
            )
            .checked()?;
        let id = queue_preview_settings(&mut f)?;
        let work = f.reducer.take_next().checked()?;
        assert_eq!(work.id(), id);
        work.cut_preview_settings_input().checked()?;
        // A pending native reservation must not be discarded by retirement.
        assert_eq!(
            native.retire_for_preview_settings(generation, epoch, context),
            Err(ErrorCode::Busy)
        );
        broker.cancel(provider, RequestId::FIRST).checked()?;
        assert_eq!(
            native.retire_for_preview_settings(generation, epoch, context),
            Err(ErrorCode::Busy)
        );
        assert!(broker
            .take_terminal(provider, RequestId::FIRST)
            .checked()?
            .is_some());
        assert_eq!(broker.outstanding(provider).checked()?, 0);
        let guard = f.sink.begin_reduction(generation, Some(epoch)).checked()?;
        // Never advance the document epoch during an active reducer.
        assert_eq!(
            native.retire_for_preview_settings(generation, epoch, context),
            Err(ErrorCode::Busy)
        );
        drop(guard);
        assert_eq!(
            native.retire_for_preview_settings(generation, epoch + 1, context),
            Err(ErrorCode::Stale)
        );
        native
            .retire_for_preview_settings(generation, epoch, context)
            .checked()?;
        assert_eq!(
            native.retire_for_preview_settings(generation, epoch, context),
            Err(ErrorCode::Stale)
        );
        drop(native);
        assert!(!f.sink.is_closed());
        assert!(f.sink.live_lease(provider).is_none());
        assert_ne!(f.sink.document_epoch().current(), epoch);
        assert_eq!(f.sink.current_live_generation(), Ok(None));
        assert_eq!(
            f.sink.publish_live_contexts(generation + 1, &[context]),
            Err(ErrorCode::Stale)
        );
        let mut replacement = context;
        replacement.resolved.scope.provider = provider.checked_next();
        assert_eq!(
            f.sink.publish_live_contexts(generation + 1, &[replacement]),
            Err(ErrorCode::Stale)
        );
        assert!(!f.admission.ready_for_generation(generation));
        assert!(rearm(&mut f).is_err());
        work.finish(TerminalOutcome::CancelledBeforeExecution)
            .checked()?;
        // Unplanned last-provider loss remains a fault even in preview.
        for cut in [false, true] {
            let (mut ordinary, _output, _connection, native) =
                typed_reading_fixture_with_policy(true)?;
            let generation = ordinary.eligibility.lease.generation;
            ordinary.eligibility.mode = ReaderMode::NativeFocus;
            ordinary
                .admission
                .publish_fixture_readiness(generation, false);
            rearm(&mut ordinary)?;
            if cut {
                let id = queue_preview_settings(&mut ordinary)?;
                let work = ordinary.reducer.take_next().checked()?;
                assert_eq!(work.id(), id);
                work.cut_preview_settings_input().checked()?;
                work.finish(TerminalOutcome::CancelledBeforeExecution)
                    .checked()?;
            }
            drop(native);
            assert!(ordinary.sink.is_closed());
        }
        Ok(())
    }

    #[test]
    fn selected_profile_preview_stale_command_cannot_cut_replacement() -> Result<(), String> {
        let (mut f, _output, _connection, _native) = typed_reading_fixture_with_policy(true)?;
        let generation = f.eligibility.lease.generation;
        f.eligibility.mode = ReaderMode::NativeFocus;
        f.admission.publish_fixture_readiness(generation, false);
        rearm(&mut f)?;
        let id = queue_preview_settings(&mut f)?;
        let original = f.reducer.take_next().checked()?;
        assert_eq!(original.id(), id);
        f.admission.disarm();
        rearm(&mut f)?;
        assert_eq!(original.cut_preview_settings_input(), Err(ErrorCode::Stale));
        assert!(!f.admission.0.preview_settings_cut.load(Ordering::Acquire));
        assert_eq!(f.admission.activation_state(), ActivationState::Armed);
        original.finish(TerminalOutcome::CancelledStale).checked()?;
        let replacement_id = queue_preview_settings(&mut f)?;
        let replacement = f.reducer.take_next().checked()?;
        assert_eq!(replacement.id(), replacement_id);
        replacement.cut_preview_settings_input().checked()?;
        assert!(!f.admission.ready_for_generation(generation));
        replacement
            .finish(TerminalOutcome::CancelledBeforeExecution)
            .checked()?;
        Ok(())
    }

    pub(crate) fn queue_preview_settings(f: &mut Fixture) -> Result<CommandId, String> {
        let modifier = input(f, Key::Insert, 50, true);
        assert!(matches!(
            f.owner.offer(&modifier),
            InputDecision::ConsumeLocal(_)
        ));
        let mut down = input(f, Key::Digit(6), 7, true);
        down.logical.modifiers.insert = true;
        let (id, pair) = committed(f.owner.offer(&down))?;
        let up = input(f, Key::Digit(6), 7, false);
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        let up = input(f, Key::Insert, 50, false);
        assert!(matches!(f.owner.offer(&up), InputDecision::ConsumeLocal(_)));
        Ok(id)
    }

    pub(crate) fn commit_reading(f: &mut Fixture) -> Result<CommandWork, String> {
        let id = queue_reading(f)?;
        let work = f.reducer.take_next().checked()?;
        assert_eq!(work.id(), id);
        assert_eq!(work.intent().command, &Command::SayAll);
        Ok(work)
    }

    #[test]
    fn reading_cut_original_command_commit_order_and_rederivation() -> Result<(), String> {
        use crate::speech::output_port::Priority;
        for after in [false, true] {
            let (mut f, port) = reading_fixture()?;
            let first = commit_reading(&mut f)?;
            let original = first.output_origin();
            let feedback = port.command_origin(&original).checked()?;
            first.finish(TerminalOutcome::Completed).checked()?;
            let cut = port.clone();
            f.owner.commit_probe = Some(Box::new(move |committed| {
                if committed == after {
                    assert!(cut
                        .submit_interrupting_reading(
                            &feedback,
                            Priority::Interactive,
                            "synthetic cut"
                        )
                        .is_ok());
                }
            }));
            let work = commit_reading(&mut f)?;
            let command = work.output_origin();
            let derived = port.command_origin(&command).checked()?;
            let again = port.command_origin(&command).checked()?;
            assert_eq!(
                command.reading_generation() == f.admission.reading_generation(),
                !after
            );
            assert!(!port.reading_is_current(&derived).checked()?);
            assert!(!port.reading_is_current(&again).checked()?);
            assert_eq!(
                port.submit(&derived, Priority::Reading, "no session"),
                Err(ErrorCode::Stale)
            );
            let root = f.context.resolved.revision.checked()?;
            if after {
                assert!(matches!(
                    port.start_reading(&command, root, root.object),
                    Err(ErrorCode::Stale)
                ));
            } else {
                let session = port.start_reading(&command, root, root.object).checked()?;
                assert!(port.reading_session_current(&session).checked()?);
            }
            work.finish(TerminalOutcome::Completed).checked()?;
            assert!(!port
                .reading_is_current(&port.command_origin(&original).checked()?)
                .checked()?);
        }
        Ok(())
    }

    #[test]
    fn reading_session_single_use_survives_command_deadline_and_cancels_exact_inventory(
    ) -> Result<(), String> {
        use crate::speech::output_port::{CallbackDisposition, NativeEvent, SpeechMark};
        let (mut f, port) = reading_fixture()?;
        // Short original command authorization, independently fresh C1
        // and selected-route health continue to cover the reading session.
        f.admission.disarm();
        f.eligibility.expires_at = Instant::now() + std::time::Duration::from_millis(50);
        rearm(&mut f)?;
        let work = commit_reading(&mut f)?;
        let command = work.output_origin();
        let root = f.context.resolved.revision.checked()?;
        let reading = port.start_reading(&command, root, root.object).checked()?;
        work.finish(TerminalOutcome::Completed).checked()?;
        assert_eq!(reading.root(), root);
        assert_eq!(reading.anchor(), root.object);
        let epoch = port.control().epoch();
        let started = Instant::now();
        for _ in 0..5 {
            std::thread::sleep(std::time::Duration::from_millis(60));
            f.sink
                .publish_live_contexts(f.eligibility.lease.generation, &[f.context])
                .checked()?;
            let ticket = port.health_ticket().checked()?;
            port.report_health(
                ticket,
                crate::speech::output_port::HealthEvidence::SelectedUsable {
                    observed_at: Instant::now(),
                },
            )
            .checked()?;
            assert_eq!(port.control().epoch(), epoch);
            assert!(port.reading_session_current(&reading).checked()?);
        }
        assert!(started.elapsed() > crate::speech::output_port::OUTPUT_HEALTH_LEASE);
        assert!(!command.is_current());
        assert!(port.reading_session_current(&reading).checked()?);
        let marks = [SpeechMark {
            id: 1,
            byte_offset: 0,
        }];
        let tag = port
            .submit_reading(&reading, "synthetic reading", &marks)
            .checked()?;
        let prepared = port.take_dispatch().checked()?.checked()?;
        let native = port.begin_native_call(&prepared).checked()?;
        assert_eq!(
            port.callback(tag, NativeEvent::Started).checked()?,
            CallbackDisposition::Current
        );
        assert_eq!(
            port.callback(tag, NativeEvent::Mark(1)).checked()?,
            CallbackDisposition::Current
        );
        for _ in 0..3 {
            port.submit_reading(&reading, "ahead", &[]).checked()?;
        }
        assert_eq!(
            port.submit_reading(&reading, "overflow", &[]),
            Err(ErrorCode::Busy)
        );
        reading.cancel();
        assert!(port.control().cancellation_requested(tag));
        assert_eq!(
            port.callback(tag, NativeEvent::Mark(1)).checked()?,
            CallbackDisposition::Stale
        );
        assert_eq!(
            port.submit_reading(&reading, "stale", &[]),
            Err(ErrorCode::Stale)
        );
        assert_eq!(port.accounting().checked()?.entries, 1);
        drop(native);
        assert_eq!(
            port.callback(tag, NativeEvent::Cancelled).checked()?,
            CallbackDisposition::StaleRetired
        );
        assert_eq!(port.accounting().checked()?.charged_bytes, 0);
        assert!(matches!(
            port.start_reading(&command, root, root.object),
            Err(ErrorCode::Stale)
        ));
        Ok(())
    }

    #[test]
    fn reading_cancel_before_short_deadline_cannot_be_rederived() -> Result<(), String> {
        use crate::speech::output_port::{CallbackDisposition, NativeEvent, Priority};
        let (mut f, port) = reading_fixture()?;
        let work = commit_reading(&mut f)?;
        let command = work.output_origin();
        let root = f.context.resolved.revision.checked()?;
        let reading = port.start_reading(&command, root, root.object).checked()?;
        work.finish(TerminalOutcome::Completed).checked()?;
        let tag = port.submit_reading(&reading, "old", &[]).checked()?;
        let prepared = port.take_dispatch().checked()?.checked()?;
        let native = port.begin_native_call(&prepared).checked()?;
        reading.cancel();
        assert!(command.is_current());
        assert!(matches!(
            port.start_reading(&command, root, root.object),
            Err(ErrorCode::Stale)
        ));
        let rederived = port.command_origin(&command).checked()?;
        assert_eq!(
            port.submit(&rederived, Priority::Reading, "rederived"),
            Err(ErrorCode::Stale)
        );
        let next = commit_reading(&mut f)?;
        let fresh = next.output_origin();
        let replacement = port.start_reading(&fresh, root, root.object).checked()?;
        next.finish(TerminalOutcome::Completed).checked()?;
        drop(reading);
        assert!(port.reading_session_current(&replacement).checked()?);
        assert!(port.control().cancellation_requested(tag));
        let new_tag = port.submit_reading(&replacement, "new", &[]).checked()?;
        assert!(port.take_dispatch().checked()?.is_none());
        drop(native);
        assert_eq!(
            port.callback(tag, NativeEvent::Cancelled).checked()?,
            CallbackDisposition::StaleRetired
        );
        let prepared = port.take_dispatch().checked()?.checked()?;
        assert_eq!(prepared.tag(), new_tag);
        let native = port.begin_native_call(&prepared).checked()?;
        assert!(!port.control().cancellation_requested(new_tag));
        drop(native);
        assert_eq!(
            port.callback(new_tag, NativeEvent::Completed).checked()?,
            CallbackDisposition::Current
        );
        Ok(())
    }

    #[test]
    fn reading_session_lifecycle_contention_is_retry_not_retirement() -> Result<(), String> {
        use crate::speech::output_port::{CallbackDisposition, NativeEvent, Priority, SpeechMark};
        let (mut f, port) = reading_fixture()?;
        let work = commit_reading(&mut f)?;
        let command = work.output_origin();
        let root = f.context.resolved.revision.checked()?;
        let reading = port.start_reading(&command, root, root.object).checked()?;
        work.finish(TerminalOutcome::Completed).checked()?;
        let marks = [SpeechMark {
            id: 1,
            byte_offset: 0,
        }];
        let tag = port
            .submit_reading(&reading, "retained", &marks)
            .checked()?;
        let before = port.accounting().checked()?;
        let feedback = port.command_origin(&command).checked()?;
        let prepared = f
            .sink
            .with_live_write_held(|| -> Result<_, String> {
                assert_eq!(port.reading_session_current(&reading), Err(ErrorCode::Busy));
                assert_eq!(
                    port.submit_reading(&reading, "busy", &[]),
                    Err(ErrorCode::Busy)
                );
                assert_eq!(port.accounting().checked()?, before);
                let prepared = port.take_dispatch().checked()?.checked()?;
                assert_eq!(prepared.tag(), tag);
                assert!(matches!(
                    port.begin_native_call(&prepared),
                    Err(ErrorCode::Busy)
                ));
                // A Busy reading lease does not block admission of unrelated
                // non-reading feedback or destroy the reading inventory.
                port.submit(&feedback, Priority::Interactive, "independent")
                    .checked()?;
                Ok(prepared)
            })
            .checked()??;
        let native = port.begin_native_call(&prepared).checked()?;
        assert_eq!(native.text(), "retained");
        assert_eq!(
            port.callback(tag, NativeEvent::Started).checked()?,
            CallbackDisposition::Current
        );
        f.sink
            .with_live_write_held(|| -> Result<(), String> {
                assert_eq!(
                    port.callback(tag, NativeEvent::Mark(1)),
                    Err(ErrorCode::Busy)
                );
                Ok(())
            })
            .checked()??;
        assert_eq!(
            port.callback(tag, NativeEvent::Mark(1)).checked()?,
            CallbackDisposition::Current
        );
        drop(native);
        f.sink
            .with_live_write_held(|| -> Result<(), String> {
                // Terminal can be retried exactly; independent cancellation
                // must override the contention, with no stale semantic effect.
                assert_eq!(
                    port.callback(tag, NativeEvent::Completed),
                    Err(ErrorCode::Busy)
                );
                reading.cancel();
                assert_eq!(
                    port.callback(tag, NativeEvent::Completed).checked()?,
                    CallbackDisposition::StaleRetired
                );
                assert_eq!(port.accounting().checked()?.entries, 1);
                Ok(())
            })
            .checked()??;
        let next = port.take_dispatch().checked()?.checked()?;
        let native = port.begin_native_call(&next).checked()?;
        let independent = native.tag();
        drop(native);
        assert_eq!(
            port.callback(independent, NativeEvent::Completed)
                .checked()?,
            CallbackDisposition::Current
        );
        assert_eq!(port.accounting().checked()?.charged_bytes, 0);
        Ok(())
    }

    fn semantic_reading_cursor() -> okur_core::VirtualCursor {
        use okur_core::{AomNode, Role, VirtualBuffer, VirtualCursor};
        let page = AomNode::new(1, Role::Document).with_children(
            (0..8)
                .map(|i| {
                    AomNode::new(i + 2, Role::Paragraph).with_children(vec![AomNode::new(
                        i + 20,
                        Role::Text,
                    )
                    .with_text(format!("Logical line {} שלום😀", i + 1))])
                })
                .collect(),
        );
        VirtualCursor::new(VirtualBuffer::from_aom_owned(page))
    }

    #[test]
    fn on_demand_uses_original_explicit_reading_intent_and_mode_epoch() -> Result<(), String> {
        use crate::speech::output_port::{CallbackDisposition, HealthEvidence, NativeEvent};
        use okur_core::settings::{LessSpeech, SpeechMode};
        let (mut f, port) = reading_fixture()?;
        let previous = commit_reading(&mut f)?;
        let old = previous.output_origin();
        previous.finish(TerminalOutcome::Completed).checked()?;
        port.set_speech_mode(SpeechMode::Less, LessSpeech::OnDemand)
            .checked()?;
        let ticket = port.health_ticket().checked()?;
        port.report_health(
            ticket,
            HealthEvidence::SelectedUsable {
                observed_at: Instant::now(),
            },
        )
        .checked()?;
        assert!(port.command_origin(&old).is_err());
        f.eligibility.lease = f.sink.live_lease(ProviderInstanceId::FIRST).checked()?;
        f.eligibility.expires_at = f
            .eligibility
            .lease
            .expires_at
            .min(port.health_deadline().checked()?);
        rearm(&mut f)?;
        let work = commit_reading(&mut f)?;
        let command = work.output_origin();
        let root = f.context.resolved.revision.checked()?;
        let session = port.start_reading(&command, root, root.object).checked()?;
        work.finish(TerminalOutcome::Completed).checked()?;
        let tag = port
            .submit_reading(&session, "explicit on demand", &[])
            .checked()?;
        let prepared = port.take_dispatch().checked()?.checked()?;
        let native = port.begin_native_call(&prepared).checked()?;
        drop(native);
        assert_eq!(
            port.callback(tag, NativeEvent::Completed).checked()?,
            CallbackDisposition::Current
        );
        port.set_speech_mode(SpeechMode::Full, LessSpeech::OnDemand)
            .checked()?;
        assert!(!port.reading_session_current(&session).checked()?);
        assert_eq!(
            port.submit_reading(&session, "old mode", &[]),
            Err(ErrorCode::Stale)
        );
        Ok(())
    }

    #[test]
    fn actual_tts_owner_fixture_uses_bounded_renderer_exact_call_and_cursor_fence(
    ) -> Result<(), String> {
        use crate::speech::output_port::{
            CallbackDisposition, NativeProgress, NativeTerminal, Priority, Route,
        };
        use crate::speech::{SilentSynthesizers, TtsManager};
        use crate::synthesizer::{TtsEngine, TtsError, VoiceInfo};
        use okur_core::settings::{Punctuation, SayAllUnit, Synthesizer, VoiceSettings};
        use okur_core::speech::SpeechOutput;
        use std::sync::Mutex;

        #[derive(Debug, PartialEq, Eq)]
        struct Call {
            text: String,
            marker: Option<u64>,
            pitch: i32,
            interrupt: bool,
        }
        struct FixtureEngine {
            calls: Arc<Mutex<Vec<Call>>>,
            fail: bool,
            stops: Arc<std::sync::atomic::AtomicUsize>,
        }
        impl FixtureEngine {
            fn record(
                &self,
                text: &str,
                marker: Option<u64>,
                pitch: i32,
                interrupt: bool,
            ) -> Result<(), TtsError> {
                self.calls
                    .lock()
                    .map_err(|_| TtsError::InitFailed("fixture".into()))?
                    .push(Call {
                        text: text.to_owned(),
                        marker,
                        pitch,
                        interrupt,
                    });
                if self.fail {
                    Err(TtsError::SynthesisFailed("synthetic uncertain call".into()))
                } else {
                    Ok(())
                }
            }
        }
        impl TtsEngine for FixtureEngine {
            fn name(&self) -> &str {
                "Synthetic native owner"
            }
            fn speak(&mut self, text: &str, interrupt: bool) -> Result<(), TtsError> {
                self.record(text, None, 0, interrupt)
            }
            fn speak_pitched(
                &mut self,
                text: &str,
                pitch: i32,
                interrupt: bool,
            ) -> Result<(), TtsError> {
                self.record(text, None, pitch, interrupt)
            }
            fn speak_marked(
                &mut self,
                text: &str,
                mark: u64,
                pitch: i32,
                interrupt: bool,
            ) -> Result<(), TtsError> {
                self.record(text, Some(mark), pitch, interrupt)
            }
            fn follows_marks(&self) -> bool {
                true
            }
            fn stop(&mut self) -> Result<(), TtsError> {
                self.stops
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                Ok(())
            }
            fn pause(&mut self) -> Result<(), TtsError> {
                Ok(())
            }
            fn resume(&mut self) -> Result<(), TtsError> {
                Ok(())
            }
            fn set_rate(&mut self, _: i32) -> Result<(), TtsError> {
                Ok(())
            }
            fn get_rate(&self) -> i32 {
                0
            }
            fn set_volume(&mut self, _: u16) -> Result<(), TtsError> {
                Ok(())
            }
            fn get_volume(&self) -> u16 {
                100
            }
            fn is_speaking(&self) -> bool {
                false
            }
            fn get_voices(&self) -> Vec<VoiceInfo> {
                Vec::new()
            }
            fn set_voice(&mut self, _: &str) -> Result<(), TtsError> {
                Ok(())
            }
            fn wait_until_done(&mut self, _: u32) -> Result<(), TtsError> {
                Ok(())
            }
        }
        let stops = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let make = |calls: Arc<Mutex<Vec<Call>>>, fail| {
            TtsManager::with_engine(
                Arc::new(SilentSynthesizers),
                Box::new(FixtureEngine {
                    calls,
                    fail,
                    stops: stops.clone(),
                }),
                Synthesizer::Auto,
            )
        };

        for (unit, fail) in [
            (SayAllUnit::Line, false),
            (SayAllUnit::Paragraph, false),
            (SayAllUnit::Sentence, false),
            (SayAllUnit::Line, true),
        ] {
            let (mut f, port) = reading_fixture()?;
            let work = commit_reading(&mut f)?;
            let command = work.output_origin();
            let feedback = port.command_origin(&command).checked()?;
            let root = f.context.resolved.revision.checked()?;
            let session = port.start_reading(&command, root, root.object).checked()?;
            work.finish(TerminalOutcome::Completed).checked()?;
            let route = Route {
                backend_revision: 1,
                settings_revision: 1,
            };
            let calls = Arc::new(Mutex::new(Vec::new()));
            let mut owner = make(calls.clone(), fail);
            let mut wrong_owner = make(calls.clone(), false);
            let dictionary = [okur_core::dictionary::DictionaryEntry::new(
                "Logical", "Semantic",
            )];
            let profile = VoiceSettings {
                punctuation: Punctuation::All,
                pitch: 3,
                ..VoiceSettings::default()
            };
            SpeechOutput::configure(&mut owner, &profile);
            SpeechOutput::set_dictionary(&mut owner, &dictionary);
            let mut cursor = semantic_reading_cursor();
            let expected = match unit {
                SayAllUnit::Line => cursor
                    .buffer
                    .lines
                    .iter()
                    .map(|line| (line.start_offset, line.speech.clone()))
                    .collect(),
                _ => cursor.say_all_units(unit).checked()?,
            };
            let start = expected
                .iter()
                .position(|(_, text)| text.contains("Logical line 1"))
                .checked()?;
            let (initial, first) = expected.get(start).checked()?;
            cursor.move_to(*initial);
            let mut reading = port
                .bind_page_reading_unit(session, &mut cursor, unit)
                .checked()?;
            let next_line = reading.next_line();
            assert_eq!(
                owner.queue_fenced_page_unit(&port, route, &mut reading, 1),
                Err(ErrorCode::InvalidBudget)
            );
            assert_eq!(reading.next_line(), next_line);
            assert_eq!(port.accounting().checked()?.charged_bytes, 0);
            if !fail {
                // A charged detached ordinary preparation owns no TTS
                // manager borrow. The SAME owner can prepare and invoke
                // essential feedback before that job returns.
                let ordinary = owner
                    .prepare_fenced_page_unit(&port, route, &mut reading, 512)
                    .checked()?;
                let occupied = port.accounting().checked()?;
                assert_eq!((occupied.rendering, occupied.committed), (1, 0));
                let urgent = owner
                    .prepare_fenced_speech(
                        &port,
                        route,
                        &feedback,
                        Priority::Critical,
                        "urgent!",
                        &[],
                        512,
                    )
                    .checked()?;
                assert_eq!(port.accounting().checked()?.rendering, 2);
                let urgent = std::thread::scope(|scope| scope.spawn(move || urgent.run()).join())
                    .map_err(|_| "worker")?
                    .checked()?;
                let ready = port.take_dispatch().checked()?.checked()?;
                assert_eq!(ready.tag(), urgent);
                let mut native = port.begin_native_call(&ready).checked()?;
                owner
                    .invoke_fenced_speech(&port, route, &mut native)
                    .checked()?;
                let mut release = native.release(NativeTerminal::Completed);
                assert_eq!(
                    release.acknowledge(&port).checked()?,
                    CallbackDisposition::Current
                );
                assert_eq!(
                    port.accounting().checked()?.charged_bytes,
                    occupied.charged_bytes
                );
                assert_eq!(calls.lock().checked()?.len(), 1);
                calls.lock().checked()?.clear();
                drop(ordinary);
                assert_eq!(reading.next_line(), next_line);
                assert_eq!(reading.cursor_offset(), *initial);
                assert_eq!(port.accounting().checked()?.charged_bytes, 0);
            }
            let job = owner
                .prepare_fenced_page_unit(&port, route, &mut reading, 512)
                .checked()?;
            let tag = std::thread::scope(|scope| scope.spawn(move || job.run()).join())
                .map_err(|_| "worker")?
                .checked()?;
            assert_eq!(reading.cursor_offset(), *initial);
            assert_eq!(
                wrong_owner.queue_fenced_speech(
                    &port,
                    route,
                    &feedback,
                    Priority::Interactive,
                    "wrong owner",
                    &[],
                    512
                ),
                Err(ErrorCode::Stale)
            );
            let prepared = port.take_dispatch().checked()?.checked()?;
            let mut native = port.begin_native_call(&prepared).checked()?;
            let spoken = okur_core::pronounce::spoken_in(
                first,
                profile.punctuation,
                profile.text,
                &dictionary,
            );
            assert_eq!(native.text(), spoken);
            assert!(native.logical_start_mark(tag.id()).is_none());
            assert_eq!(
                wrong_owner.invoke_fenced_speech(&port, route, &mut native),
                Err(ErrorCode::Stale)
            );
            let other_route = Route {
                settings_revision: 2,
                ..route
            };
            assert_eq!(
                owner.invoke_fenced_speech(&port, other_route, &mut native),
                Err(ErrorCode::Stale)
            );
            f.sink
                .with_live_write_held(|| {
                    assert_eq!(
                        owner.invoke_fenced_speech(&port, route, &mut native),
                        Err(ErrorCode::Busy)
                    );
                })
                .checked()?;
            assert!(calls.lock().checked()?.is_empty());
            let result = owner.invoke_fenced_speech(&port, route, &mut native);
            assert_eq!(
                result,
                if fail {
                    Err(ErrorCode::OutcomeUnknown)
                } else {
                    Ok(())
                }
            );
            assert_eq!(
                owner.invoke_fenced_speech(&port, route, &mut native),
                Err(ErrorCode::Stale)
            );
            assert_eq!(
                &*calls.lock().checked()?,
                &[Call {
                    text: spoken,
                    marker: Some(tag.id()),
                    pitch: 3,
                    interrupt: false
                }]
            );
            assert_eq!(port.accounting().checked()?.accepted, 0);
            assert_eq!(port.accounting().checked()?.started, 0);
            assert!(native.logical_start_mark(tag.id() + 1).is_none());
            let mark = native.logical_start_mark(tag.id()).checked()?;
            if fail {
                assert!(port.control().cancellation_requested(tag));
                let previous = stops.load(std::sync::atomic::Ordering::Relaxed);
                assert_eq!(
                    wrong_owner.cancel_fenced_speech(&port, route, &mut native),
                    Err(ErrorCode::Stale)
                );
                assert_eq!(
                    owner.cancel_fenced_speech(&port, route, &mut native),
                    Ok(())
                );
                assert_eq!(
                    owner.cancel_fenced_speech(&port, route, &mut native),
                    Err(ErrorCode::Stale)
                );
                assert_eq!(
                    stops.load(std::sync::atomic::Ordering::Relaxed),
                    previous + 1
                );
                assert_eq!(
                    port.commit_page_line_progress(&mut reading, tag, mark)
                        .checked()?,
                    CallbackDisposition::InvalidOrder
                );
                let mut release = native.release(NativeTerminal::Unknown);
                assert_eq!(
                    release.acknowledge(&port).checked()?,
                    CallbackDisposition::StaleRetired
                );
                assert_eq!(
                    owner.queue_fenced_page_unit(&port, route, &mut reading, 512),
                    Err(ErrorCode::Stale)
                );
            } else {
                // The controlled native owner independently supplies
                // these fixture observations; method return alone did not.
                let mut started = native.retain_progress(NativeProgress::Started).checked()?;
                assert_eq!(
                    started.acknowledge(&port).checked()?,
                    CallbackDisposition::Current
                );
                let mut progress = native
                    .retain_progress(NativeProgress::Mark(mark))
                    .checked()?;
                f.sink
                    .with_live_write_held(|| {
                        assert_eq!(
                            progress.acknowledge_page(&port, &mut reading),
                            Err(ErrorCode::Busy)
                        );
                        assert_eq!(reading.cursor_offset(), *initial);
                    })
                    .checked()?;
                let mut release = native.release(NativeTerminal::Completed);
                assert_eq!(release.acknowledge(&port), Err(ErrorCode::Busy));
                assert_eq!(
                    progress.acknowledge_page(&port, &mut reading).checked()?,
                    CallbackDisposition::Current
                );

                assert_eq!(
                    release.acknowledge(&port).checked()?,
                    CallbackDisposition::Current
                );
                // A later profile mutation cannot silently reuse the
                // original route binding or advance a reading unit.
                let stale_job = owner
                    .prepare_fenced_speech(
                        &port,
                        route,
                        &feedback,
                        Priority::Interactive,
                        "old profile",
                        &[],
                        512,
                    )
                    .checked()?;
                assert_eq!(port.accounting().checked()?.rendering, 1);
                owner.set_rate(4).checked()?;
                assert_eq!(stale_job.run(), Err(ErrorCode::Stale));
                assert_eq!(port.accounting().checked()?.charged_bytes, 0);
                let next = reading.next_line();
                assert_eq!(
                    owner.queue_fenced_page_unit(&port, route, &mut reading, 512),
                    Err(ErrorCode::Stale)
                );
                assert_eq!(reading.next_line(), next);
            }
            assert_eq!(reading.cursor_offset(), *initial);
            assert_eq!(port.accounting().checked()?.charged_bytes, 0);
        }
        Ok(())
    }

    #[test]
    fn original_document_fence_retires_reading_without_revoking_independent_feedback(
    ) -> Result<(), String> {
        use crate::speech::output_port::{
            CallbackDisposition, NativeEvent, NativeTerminal, Priority, ReadingDocumentFence,
        };
        use std::sync::atomic::{AtomicU8, Ordering};
        struct Fence(AtomicU8);
        impl ReadingDocumentFence for Fence {
            fn current(&self, _: &CommandAdmission) -> Result<bool, ErrorCode> {
                match self.0.load(Ordering::Acquire) {
                    0 => Ok(true),
                    1 => Err(ErrorCode::Busy),
                    _ => Ok(false),
                }
            }
        }
        let (mut f, port) = reading_fixture()?;
        let work = commit_reading(&mut f)?;
        let command = work.output_origin();
        let independent = port.command_origin(&command).checked()?;
        let root = f.context.resolved.revision.checked()?;
        let session = port.start_reading(&command, root, root.object).checked()?;
        let revocation = session.revocation();
        let fence = Arc::new(Fence(AtomicU8::new(0)));
        port.attach_reading_document(&session, fence.clone(), false)
            .checked()?;
        assert_eq!(
            port.attach_reading_document(&session, fence.clone(), false),
            Err(ErrorCode::Busy)
        );
        work.finish(TerminalOutcome::Completed).checked()?;
        let mut cursor = semantic_reading_cursor();
        let initial = cursor.offset;
        let mut reading = port.bind_page_reading(session, &mut cursor).checked()?;
        let tag = port.submit_next_page_line(&mut reading).checked()?;
        let prepared = port.take_dispatch().checked()?.checked()?;
        let native = port.begin_native_call(&prepared).checked()?;
        let mark = native.marks().first().checked()?.id;
        assert_eq!(
            port.callback(tag, NativeEvent::Started).checked()?,
            CallbackDisposition::Current
        );
        let alert = port
            .submit(&independent, Priority::Interactive, "independent feedback")
            .checked()?;
        let state = port.control().epoch();
        fence.0.store(1, Ordering::Release);
        assert_eq!(
            port.commit_page_line_progress(&mut reading, tag, mark),
            Err(ErrorCode::Busy)
        );
        assert_eq!(reading.cursor_offset(), initial);
        // Exact document retirement at final cursor commitment, not
        // a refreshed epoch or a successful native marker alone.
        assert_eq!(
            port.commit_page_line_at_boundary(&mut reading, tag, mark, || {
                fence.0.store(2, Ordering::Release);
            })
            .checked()?,
            CallbackDisposition::Stale
        );
        assert_eq!(reading.cursor_offset(), initial);
        assert!(port.control().cancellation_requested(tag));
        assert!(!revocation.cancel());
        assert_eq!(port.control().epoch(), state);
        assert_eq!(
            port.submit_next_page_line(&mut reading),
            Err(ErrorCode::Stale)
        );
        let mut receipt = native.release(NativeTerminal::Cancelled);
        assert_eq!(
            receipt.acknowledge(&port).checked()?,
            CallbackDisposition::StaleRetired
        );
        let prepared = port.take_dispatch().checked()?.checked()?;
        assert_eq!(prepared.tag(), alert);
        let native = port.begin_native_call(&prepared).checked()?;
        let mut receipt = native.release(NativeTerminal::Completed);
        assert_eq!(
            receipt.acknowledge(&port).checked()?,
            CallbackDisposition::Current
        );
        drop(reading);
        assert_eq!(port.accounting().checked()?.charged_bytes, 0);
        assert_eq!(Arc::strong_count(&fence), 1);
        // A late original transfer notification cannot cancel a new
        // independently committed reading session of the same root.
        rearm(&mut f)?;
        let replacement = commit_reading(&mut f)?;
        let new = replacement.output_origin();
        let new_session = port.start_reading(&new, root, root.object).checked()?;
        replacement.finish(TerminalOutcome::Completed).checked()?;
        assert!(!revocation.cancel());
        assert!(port.reading_session_current(&new_session).checked()?);
        port.submit_reading(&new_session, "new original unit", &[])
            .checked()?;
        let prepared = port.take_dispatch().checked()?.checked()?;
        let native = port.begin_native_call(&prepared).checked()?;
        let mut receipt = native.release(NativeTerminal::Completed);
        assert_eq!(
            receipt.acknowledge(&port).checked()?,
            CallbackDisposition::Current
        );
        let new_fence = Arc::new(Fence(AtomicU8::new(0)));
        assert_eq!(
            port.attach_reading_document(&new_session, new_fence, false),
            Err(ErrorCode::Busy)
        );
        let tag = port
            .submit_reading(&new_session, "next original unit", &[])
            .checked()?;
        let prepared = port.take_dispatch().checked()?.checked()?;
        let native = port.begin_native_call(&prepared).checked()?;
        let handle = new_session.revocation();
        f.sink
            .with_live_write_held(|| {
                assert!(handle.cancel());
                assert!(port.control().cancellation_requested(tag));
            })
            .checked()?;
        assert!(!port.reading_session_current(&new_session).checked()?);
        let mut receipt = native.release(NativeTerminal::Cancelled);
        assert_eq!(
            receipt.acknowledge(&port).checked()?,
            CallbackDisposition::StaleRetired
        );
        assert_eq!(port.accounting().checked()?.charged_bytes, 0);
        Ok(())
    }

    #[test]
    fn page_reading_continues_existing_cursor_only_on_exact_committed_marks() -> Result<(), String>
    {
        use crate::speech::output_port::{CallbackDisposition, NativeEvent};
        let (mut f, port) = reading_fixture()?;
        let work = commit_reading(&mut f)?;
        let command = work.output_origin();
        let root = f.context.resolved.revision.checked()?;
        let session = port.start_reading(&command, root, root.object).checked()?;
        work.finish(TerminalOutcome::Completed).checked()?;
        let mut cursor = semantic_reading_cursor();
        // Begin on an actual existing line with stored speech, not page title.
        let start = cursor
            .buffer
            .lines
            .iter()
            .position(|line| line.text.contains("Logical line 1"))
            .checked()?;
        cursor.move_to_line(start);
        let expected: Vec<_> = cursor
            .buffer
            .lines
            .iter()
            .skip(start)
            .take(5)
            .map(|line| (line.start_offset, line.speech.clone()))
            .collect();
        assert_eq!(expected.len(), 5);
        let initial = cursor.offset;
        {
            let mut reading = port.bind_page_reading(session, &mut cursor).checked()?;
            assert_eq!(reading.root(), root);
            assert_eq!(reading.next_line(), start);
            let mut tags = Vec::new();
            for _ in 0..4 {
                tags.push(port.submit_next_page_line(&mut reading).checked()?);
            }
            assert_eq!(reading.next_line(), start + 4);
            assert_eq!(reading.cursor_offset(), initial);
            assert_eq!(
                port.submit_next_page_line(&mut reading),
                Err(ErrorCode::Busy)
            );
            assert_eq!(reading.next_line(), start + 4);
            for (i, (offset, text)) in expected.iter().enumerate() {
                let prepared = port.take_dispatch().checked()?.checked()?;
                let native = port.begin_native_call(&prepared).checked()?;
                let tag = *tags.get(i).checked()?;
                assert_eq!(native.tag(), tag);
                assert_eq!(native.text(), text);
                let mark = native.marks().first().checked()?.id;
                assert_eq!(
                    port.commit_page_line_progress(&mut reading, tag, mark)
                        .checked()?,
                    CallbackDisposition::InvalidOrder
                );
                assert_eq!(
                    port.callback(tag, NativeEvent::Started).checked()?,
                    CallbackDisposition::Current
                );
                assert_eq!(
                    port.callback(tag, NativeEvent::Mark(mark)),
                    Err(ErrorCode::Unsupported)
                );
                assert_eq!(
                    port.commit_page_line_progress(&mut reading, tag, mark + 100)
                        .checked()?,
                    CallbackDisposition::InvalidOrder
                );
                f.sink
                    .with_live_write_held(|| {
                        assert_eq!(
                            port.commit_page_line_progress(&mut reading, tag, mark),
                            Err(ErrorCode::Busy)
                        );
                    })
                    .checked()?;
                assert_eq!(
                    port.commit_page_line_progress(&mut reading, tag, mark)
                        .checked()?,
                    CallbackDisposition::Current
                );
                assert_eq!(reading.cursor_offset(), *offset);
                assert_eq!(
                    port.commit_page_line_progress(&mut reading, tag, mark)
                        .checked()?,
                    CallbackDisposition::InvalidOrder
                );
                drop(native);
                assert_eq!(
                    port.callback(tag, NativeEvent::Completed).checked()?,
                    CallbackDisposition::Current
                );
                if i == 0 {
                    tags.push(port.submit_next_page_line(&mut reading).checked()?);
                }
            }
            reading.cancel();
        }
        assert_eq!(cursor.offset, expected.last().checked()?.0);
        assert_eq!(port.accounting().checked()?.charged_bytes, 0);
        Ok(())
    }

    #[test]
    fn sentence_reading_borrows_existing_units_and_fences_cursor() -> Result<(), String> {
        use crate::speech::output_port::{CallbackDisposition, NativeEvent};
        use okur_core::settings::SayAllUnit;
        use okur_core::{AomNode, Role, VirtualBuffer, VirtualCursor};
        let (mut f, port) = reading_fixture()?;
        let work = commit_reading(&mut f)?;
        let command = work.output_origin();
        let root = f.context.resolved.revision.checked()?;
        let session = port.start_reading(&command, root, root.object).checked()?;
        work.finish(TerminalOutcome::Completed).checked()?;
        let page = AomNode::new(1, Role::Document).with_children(vec![
            AomNode::new(2, Role::Paragraph).with_children(vec![
                AomNode::new(3, Role::Text).with_text("First sentence. שלום😀 next? Third!")
            ]),
            AomNode::new(4, Role::Paragraph).with_children(vec![
                AomNode::new(5, Role::Text).with_text("Fourth sentence. Last café.")
            ]),
        ]);
        let mut cursor = VirtualCursor::new(VirtualBuffer::from_aom_owned(page));
        let expected = cursor.say_all_units(SayAllUnit::Sentence).checked()?;
        let start = expected
            .iter()
            .position(|(_, text)| text.contains("שלום"))
            .checked()?;
        let initial = expected.get(start).checked()?.0;
        cursor.move_to(initial);
        let mut reading = port
            .bind_page_reading_unit(session, &mut cursor, SayAllUnit::Sentence)
            .checked()?;
        let mut prior_mark = 0;
        for (offset, text) in expected.iter().skip(start) {
            let tag = port.submit_next_page_line(&mut reading).checked()?;
            let prepared = port.take_dispatch().checked()?.checked()?;
            let native = port.begin_native_call(&prepared).checked()?;
            assert_eq!(native.text(), text);
            let mark = native.marks().first().checked()?.id;
            assert!(mark > prior_mark);
            prior_mark = mark;
            assert_eq!(
                port.callback(tag, NativeEvent::Started).checked()?,
                CallbackDisposition::Current
            );
            assert_eq!(
                port.commit_page_line_progress(&mut reading, tag, mark + 1)
                    .checked()?,
                CallbackDisposition::InvalidOrder
            );
            assert_eq!(
                port.commit_page_line_progress(&mut reading, tag, mark)
                    .checked()?,
                CallbackDisposition::Current
            );
            assert_eq!(reading.cursor_offset(), *offset);
            drop(native);
            assert_eq!(
                port.callback(tag, NativeEvent::Completed).checked()?,
                CallbackDisposition::Current
            );
        }
        assert_eq!(
            port.submit_next_page_line(&mut reading),
            Err(ErrorCode::Partial)
        );
        assert_eq!(port.accounting().checked()?.charged_bytes, 0);
        Ok(())
    }

    #[test]
    fn paragraph_reading_borrows_legacy_units_and_fences_exact_progress() -> Result<(), String> {
        use crate::speech::output_port::{CallbackDisposition, NativeEvent};
        use okur_core::settings::SayAllUnit;
        use okur_core::{AomNode, Role, VirtualBuffer, VirtualCursor};
        let (mut f, port) = reading_fixture()?;
        let work = commit_reading(&mut f)?;
        let command = work.output_origin();
        let root = f.context.resolved.revision.checked()?;
        let session = port.start_reading(&command, root, root.object).checked()?;
        work.finish(TerminalOutcome::Completed).checked()?;
        let page = AomNode::new(1, Role::Document).with_children(vec![
            AomNode::new(2, Role::Paragraph).with_children(vec![
                AomNode::new(3, Role::Text).with_text("First paragraph. שלום😀 ".repeat(12))
            ]),
            AomNode::new(4, Role::Paragraph).with_children(vec![
                AomNode::new(5, Role::Text).with_text("Second paragraph. Unicode café.")
            ]),
            AomNode::new(6, Role::Paragraph).with_children(vec![
                AomNode::new(7, Role::Text).with_text("Third paragraph. Final sentence.")
            ]),
        ]);
        let mut cursor = VirtualCursor::new(VirtualBuffer::from_aom_owned(page));
        let expected = cursor.say_all_units(SayAllUnit::Paragraph).checked()?;
        let start = expected
            .iter()
            .position(|(_, text)| text.contains("First paragraph"))
            .checked()?;
        let (offset, _) = expected.get(start).checked()?;
        let para = cursor
            .buffer
            .paragraphs
            .iter()
            .find(|p| p.start_offset == *offset)
            .checked()?;
        let within = cursor
            .buffer
            .lines
            .iter()
            .rfind(|line| {
                line.start_offset >= para.start_offset && line.start_offset < para.end_offset
            })
            .checked()?;
        let initial = within.start_offset;
        assert!(
            initial > *offset,
            "fixture must contain a wrapped paragraph"
        );
        cursor.move_to(initial);
        let mut reading = port
            .bind_page_reading_unit(session, &mut cursor, SayAllUnit::Paragraph)
            .checked()?;
        assert_eq!(reading.cursor_offset(), initial);
        for (offset, text) in expected.iter().skip(start) {
            let tag = port.submit_next_page_line(&mut reading).checked()?;
            let prepared = port.take_dispatch().checked()?.checked()?;
            let native = port.begin_native_call(&prepared).checked()?;
            assert_eq!(native.text(), text);
            let mark = native.marks().first().checked()?.id;
            assert_eq!(
                port.callback(tag, NativeEvent::Started).checked()?,
                CallbackDisposition::Current
            );
            assert_eq!(
                port.commit_page_line_progress(&mut reading, tag, mark)
                    .checked()?,
                CallbackDisposition::Current
            );
            assert_eq!(reading.cursor_offset(), *offset);
            drop(native);
            assert_eq!(
                port.callback(tag, NativeEvent::Completed).checked()?,
                CallbackDisposition::Current
            );
        }
        assert_eq!(
            port.submit_next_page_line(&mut reading),
            Err(ErrorCode::Partial)
        );
        assert_eq!(port.accounting().checked()?.charged_bytes, 0);
        Ok(())
    }

    #[test]
    fn page_reading_missing_mark_or_cancel_retires_only_original_producer() -> Result<(), String> {
        use crate::speech::output_port::{CallbackDisposition, NativeEvent, Priority};
        for (event, marked) in [
            (NativeEvent::Completed, false),
            (NativeEvent::Cancelled, true),
        ] {
            let (mut f, port) = reading_fixture()?;
            let work = commit_reading(&mut f)?;
            let command = work.output_origin();
            let feedback = port.command_origin(&command).checked()?;
            let root = f.context.resolved.revision.checked()?;
            let session = port.start_reading(&command, root, root.object).checked()?;
            work.finish(TerminalOutcome::Completed).checked()?;
            let mut cursor = semantic_reading_cursor();
            let start = cursor
                .buffer
                .lines
                .iter()
                .position(|line| line.text.contains("Logical line 1"))
                .checked()?;
            cursor.move_to_line(start);
            let initial = cursor.offset;
            let mut reading = port.bind_page_reading(session, &mut cursor).checked()?;
            let tag = port.submit_next_page_line(&mut reading).checked()?;
            let next = port.submit_next_page_line(&mut reading).checked()?;
            let prepared = port.take_dispatch().checked()?.checked()?;
            let native = port.begin_native_call(&prepared).checked()?;
            let mark = native.marks().first().checked()?.id;
            assert_eq!(
                port.callback(tag, NativeEvent::Started).checked()?,
                CallbackDisposition::Current
            );
            if marked {
                assert_eq!(
                    port.commit_page_line_progress(&mut reading, tag, mark)
                        .checked()?,
                    CallbackDisposition::Current
                );
            }
            let alert = port
                .submit(&feedback, Priority::Interactive, "independent feedback")
                .checked()?;
            let epoch = port.control().epoch();
            drop(native);
            assert_eq!(
                port.callback(tag, event).checked()?,
                CallbackDisposition::Current
            );
            assert_eq!(port.control().epoch(), epoch);
            assert_eq!(reading.cursor_offset(), initial);
            assert_eq!(
                port.submit_next_page_line(&mut reading),
                Err(ErrorCode::Stale)
            );
            assert_eq!(
                port.commit_page_line_progress(&mut reading, tag, mark)
                    .checked()?,
                CallbackDisposition::Stale
            );
            let prepared = port.take_dispatch().checked()?.checked()?;
            assert_eq!(prepared.tag(), alert);
            let native = port.begin_native_call(&prepared).checked()?;
            assert_eq!(
                port.callback(next, NativeEvent::Completed).checked()?,
                CallbackDisposition::Stale
            );
            drop(native);
            assert_eq!(
                port.callback(alert, NativeEvent::Completed).checked()?,
                CallbackDisposition::Current
            );
            let end = port.accounting().checked()?;
            assert_eq!(end.reading_discontinuities, 1);
            assert_eq!(end.committed, end.retired);
            assert_eq!(end.charged_bytes, 0);
        }
        Ok(())
    }

    #[test]
    fn page_reading_abandoned_preparation_cannot_skip_to_following_line() -> Result<(), String> {
        let (mut f, port) = reading_fixture()?;
        let work = commit_reading(&mut f)?;
        let command = work.output_origin();
        let root = f.context.resolved.revision.checked()?;
        let session = port.start_reading(&command, root, root.object).checked()?;
        work.finish(TerminalOutcome::Completed).checked()?;
        let mut cursor = semantic_reading_cursor();
        let start = cursor
            .buffer
            .lines
            .iter()
            .position(|line| line.text.contains("Logical line 1"))
            .checked()?;
        cursor.move_to_line(start);
        let initial = cursor.offset;
        let mut reading = port.bind_page_reading(session, &mut cursor).checked()?;
        let first = port.submit_next_page_line(&mut reading).checked()?;
        port.submit_next_page_line(&mut reading).checked()?;
        let prepared = port.take_dispatch().checked()?.checked()?;
        assert_eq!(prepared.tag(), first);
        drop(prepared);
        assert!(port.take_dispatch().checked()?.is_none());
        assert_eq!(
            port.submit_next_page_line(&mut reading),
            Err(ErrorCode::Stale)
        );
        assert_eq!(reading.cursor_offset(), initial);
        let end = port.accounting().checked()?;
        assert_eq!(end.reading_discontinuities, 1);
        assert_eq!(end.cancelled_before_dispatch, 2);
        assert_eq!(end.charged_bytes, 0);
        Ok(())
    }

    #[test]
    fn page_reading_final_cursor_fence_rejects_cancelled_or_retired_revision() -> Result<(), String>
    {
        use crate::speech::output_port::{CallbackDisposition, NativeEvent};
        for document_cut in [false, true] {
            let (mut f, port) = reading_fixture()?;
            let work = commit_reading(&mut f)?;
            let command = work.output_origin();
            let root = f.context.resolved.revision.checked()?;
            let session = port.start_reading(&command, root, root.object).checked()?;
            work.finish(TerminalOutcome::Completed).checked()?;
            let mut cursor = semantic_reading_cursor();
            let start = cursor
                .buffer
                .lines
                .iter()
                .position(|line| line.text.contains("Logical line 1"))
                .checked()?;
            cursor.move_to_line(start);
            let initial = cursor.offset;
            {
                let mut reading = port.bind_page_reading(session, &mut cursor).checked()?;
                let first = port.submit_next_page_line(&mut reading).checked()?;
                let second = port.submit_next_page_line(&mut reading).checked()?;
                let prepared = port.take_dispatch().checked()?.checked()?;
                let native = port.begin_native_call(&prepared).checked()?;
                let mark = native.marks().first().checked()?.id;
                assert_eq!(
                    port.callback(first, NativeEvent::Started).checked()?,
                    CallbackDisposition::Current
                );
                assert_eq!(
                    port.commit_page_line_progress(&mut reading, first, mark)
                        .checked()?,
                    CallbackDisposition::Current
                );
                drop(native);
                assert_eq!(
                    port.callback(first, NativeEvent::Completed).checked()?,
                    CallbackDisposition::Current
                );
                let prepared = port.take_dispatch().checked()?.checked()?;
                let native = port.begin_native_call(&prepared).checked()?;
                let mark = native.marks().first().checked()?.id;
                assert_eq!(native.tag(), second);
                assert_eq!(
                    port.callback(second, NativeEvent::Started).checked()?,
                    CallbackDisposition::Current
                );
                let document = f.sink.document_epoch();
                let control = port.control();
                assert_eq!(
                    port.commit_page_line_at_boundary(&mut reading, second, mark, || {
                        if document_cut {
                            assert!(document.retire_if_current(second.document_epoch()).is_ok());
                        } else {
                            assert!(control.interrupt().is_ok());
                        }
                    })
                    .checked()?,
                    CallbackDisposition::Stale
                );
                assert_eq!(reading.cursor_offset(), initial);
                assert!(control.cancellation_requested(second));
                assert_eq!(
                    port.submit_next_page_line(&mut reading),
                    Err(ErrorCode::Stale)
                );
                drop(native);
                assert_eq!(
                    port.callback(second, NativeEvent::Cancelled).checked()?,
                    CallbackDisposition::StaleRetired
                );
            }
            assert_eq!(cursor.offset, initial);
            assert_eq!(port.accounting().checked()?.charged_bytes, 0);
        }
        Ok(())
    }

    #[test]
    fn reading_session_document_retirement_cannot_renew() -> Result<(), String> {
        use crate::speech::output_port::{CallbackDisposition, HealthEvidence, NativeEvent};
        let (mut f, port) = reading_fixture()?;
        let work = commit_reading(&mut f)?;
        let command = work.output_origin();
        let root = f.context.resolved.revision.checked()?;
        let session = port.start_reading(&command, root, root.object).checked()?;
        work.finish(TerminalOutcome::Completed).checked()?;
        let tag = port
            .submit_reading(&session, "old revision", &[])
            .checked()?;
        let prepared = port.take_dispatch().checked()?.checked()?;
        let native = port.begin_native_call(&prepared).checked()?;
        let mut replacement = f.context;
        replacement.resolved.revision = Some(RevisionRef {
            object: root.object,
            revision: root.revision.checked_next().checked()?,
        });
        f.sink
            .publish_live_contexts(f.eligibility.lease.generation, &[replacement])
            .checked()?;
        assert!(port.control().cancellation_requested(tag));
        assert!(!port.reading_session_current(&session).checked()?);
        let ticket = port.health_ticket().checked()?;
        port.report_health(
            ticket,
            HealthEvidence::SelectedUsable {
                observed_at: Instant::now(),
            },
        )
        .checked()?;
        assert_eq!(
            port.submit_reading(&session, "old revision", &[]),
            Err(ErrorCode::Stale)
        );
        drop(native);
        assert_eq!(
            port.callback(tag, NativeEvent::Cancelled).checked()?,
            CallbackDisposition::StaleRetired
        );
        assert_eq!(port.accounting().checked()?.charged_bytes, 0);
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

    pub(crate) fn commit_focus(f: &mut Fixture) -> Result<CommandWork, String> {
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
    fn w2_shared_focus_port_preserves_command_and_health_lease() -> Result<(), String> {
        use crate::host::SharedFocusOutput;
        use crate::speech::output_port::{
            CallbackDisposition, FocusOutput, HealthEvidence, NativeEvent, Route,
        };
        let (mut f, source) = native_focus_fixture()?;
        let (mut focus, connection) = FocusOutput::new(
            f.context.resolved.scope.session,
            Route {
                backend_revision: 1,
                settings_revision: 1,
            },
        );
        focus.attach(&f.admission).checked()?;
        let port = connection.port().checked()?;
        assert_eq!(
            f.admission.output_state().availability,
            OutputAvailability::Unknown
        );
        let ticket = port.health_ticket().checked()?;
        port.report_health(
            ticket,
            HealthEvidence::SelectedUsable {
                observed_at: Instant::now(),
            },
        )
        .checked()?;
        let deadline = port.health_deadline().checked()?;
        f.eligibility.expires_at = deadline + std::time::Duration::from_millis(1);
        assert!(rearm(&mut f).is_err());
        f.eligibility.expires_at = f.eligibility.lease.expires_at.min(deadline);
        rearm(&mut f)?;
        let work = commit_focus(&mut f)?;
        let origin = work.output_origin();
        let role = ProviderFact {
            source,
            provider_kind: ProviderKind::Application,
            capability: Capability::Role,
            fact: Fact::Known(okur_core::Role::Button),
        };
        let name = ProviderFact {
            source,
            provider_kind: ProviderKind::Application,
            capability: Capability::Name,
            fact: Fact::Known("Synthetic button".into()),
        };
        focus.submit(&origin, &role, &name).checked()?;
        let prepared = port.take_dispatch().checked()?.checked()?;
        let native = port.begin_native_call(&prepared).checked()?;
        assert_eq!(native.origin().command, Some(work.id()));
        assert_eq!(native.origin().scope, origin.scope_state());
        assert_eq!(native.origin().focus.checked()?.role.source, source);
        assert!(native.text().contains("Synthetic button"));
        let tag = native.tag();
        drop(native);
        assert_eq!(
            port.callback(tag, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        f.admission.disarm();
        assert_eq!(focus.submit(&origin, &role, &name), Err(ErrorCode::Stale));
        Ok(())
    }

    #[test]
    fn actual_host_focus_driver_requires_owner_wake_w2_and_reducer_readiness() -> Result<(), String>
    {
        use crate::host::{FocusRouteDriver, SharedFocusOutput};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::task::{Wake, Waker};
        struct NativeWake(AtomicUsize);
        impl Wake for NativeWake {
            fn wake(self: Arc<Self>) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }
        struct Output(Arc<AtomicUsize>);
        impl SharedFocusOutput for Output {
            fn attach(&mut self, admission: &CommandAdmission) -> Result<(), crate::RuntimeError> {
                admission
                    .publish_output_state(OutputState {
                        epoch: 1,
                        availability: OutputAvailability::Usable,
                    })
                    .map_err(|_| crate::RuntimeError::Speech("invalid synthetic output".into()))
            }
            fn submit(
                &mut self,
                origin: &CommandOutputOrigin,
                role: &ProviderFact<okur_core::Role>,
                name: &ProviderFact<String>,
            ) -> Result<(), ErrorCode> {
                assert!(origin.is_current());
                assert_eq!(origin.output_epoch(), 1);
                assert_eq!(role.fact, Fact::Known(okur_core::Role::Button));
                assert_eq!(name.fact, Fact::Known("Fixture".into()));
                self.0.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }
        }
        struct Silent;
        impl okur_core::speech::SpeechOutput for Silent {
            fn speak(&mut self, _: &str, _: bool) {}
            fn stop(&mut self) {}
        }
        let (reference, source) = native_focus_fixture()?;
        let (sink, receiver) = EventSink::bounded(4, || {});
        let generation = sink
            .publish_live_contexts(0, &[reference.context])
            .checked()?;
        sink.register_live_source(generation, source).checked()?;
        let profile = CommandProfile::inherited(1, KeyboardSettings::default()).checked()?;
        let admission = CommandAdmission::new_typed_focus(sink.clone(), profile).checked()?;
        let owner = Box::new(admission.claim_input_owner().checked()?);
        let reducer = admission.claim_reducer().checked()?;
        let lease = sink.live_lease(ProviderInstanceId::FIRST).checked()?;
        let mut f = Fixture {
            sink,
            _receiver: receiver,
            admission,
            owner,
            reducer,
            context: reference.context,
            eligibility: Eligibility {
                lease,
                document_epoch: 1,
                expires_at: lease.expires_at,
                ..reference.eligibility
            },
        };
        f.eligibility.document_epoch = f.sink.document_epoch().current();
        let broker = f.sink.native_broker();
        let native = broker.register_owner(ProviderInstanceId::FIRST).checked()?;
        assert!(rearm(&mut f).is_err()); // unknown W2 epoch
        let output_count = Arc::new(AtomicUsize::new(0));
        let mut output = Output(output_count.clone());
        output.attach(&f.admission).checked()?;
        assert!(rearm(&mut f).is_err()); // no registered wake or reducer readiness
        let wake_count = Arc::new(NativeWake(AtomicUsize::new(0)));
        native
            .register_command_waker(&Waker::from(wake_count.clone()))
            .checked()?;
        assert!(rearm(&mut f).is_err()); // reducer not yet current
        f.admission.fixture_ready(generation);
        rearm(&mut f)?;
        assert!(f.admission.ready_for_generation(generation));
        let mut driver = FocusRouteDriver::new(Box::new(output));
        let mut engine = okur_core::ScreenReaderEngine::new(
            okur_core::VirtualCursor::new(okur_core::VirtualBuffer::from_aom(
                &okur_core::AomNode::new(0, okur_core::Role::Document),
            )),
            Box::new(Silent),
        );
        engine.app_mode = okur_core::engine::AppMode::NativeControl;
        let engine = Mutex::new(engine);
        // No ordinary quick key or unsupported explicit chord can commit.
        let down = input(&f, Key::Alpha('H'), 1, true);
        let up = input(&f, Key::Alpha('H'), 1, false);
        assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
        assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
        let modifier = input(&f, Key::Insert, 50, true);
        assert!(matches!(
            f.owner.offer(&modifier),
            InputDecision::ConsumeLocal(_)
        ));
        let mut down = input(&f, Key::Alpha('T'), 1, true);
        down.logical.modifiers.insert = true;
        assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
        let up = input(&f, Key::Alpha('T'), 1, false);
        assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
        let mut down = input(&f, Key::Tab, 2, true);
        down.logical.modifiers.insert = true;
        let (id, pair) = committed(f.owner.offer(&down))?;
        let up = input(&f, Key::Tab, 2, false);
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        let up = input(&f, Key::Insert, 50, false);
        assert!(matches!(f.owner.offer(&up), InputDecision::ConsumeLocal(_)));
        let mut records = Vec::new();
        assert!(
            driver.service(&mut f.reducer, &f.sink, &engine, Some(generation), |r| {
                records.push(r)
            }) > 0
        );
        assert_eq!(wake_count.0.load(Ordering::Relaxed), 1);
        assert!(records.is_empty());
        let first = native.pending_command_request().checked()?.checked()?;
        native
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
        driver.service(&mut f.reducer, &f.sink, &engine, Some(generation), |r| {
            records.push(r)
        });
        assert_eq!(wake_count.0.load(Ordering::Relaxed), 2);
        let second = native.pending_command_request().checked()?.checked()?;
        native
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
                            facts: typed_name(source, "Fixture".into()),
                            revision: f.context.resolved.revision,
                        },
                    )
                },
            )
            .checked()?;
        driver.service(&mut f.reducer, &f.sink, &engine, Some(generation), |r| {
            records.push(r)
        });
        assert_eq!(records.len(), 1);
        let record = records.first().checked()?;
        assert_eq!(record.id, id);
        assert_eq!(record.outcome, TerminalOutcome::Completed);
        assert_eq!(output_count.load(Ordering::Relaxed), 1);
        assert_eq!(broker.outstanding(ProviderInstanceId::FIRST).checked()?, 0);
        assert_eq!(f.admission.occupied(), 0);

        // The same production driver can perform the explicit, independently
        // supported default action, without introducing a second executor.
        use crate::command_profile::{BindingOverride, Gesture};
        let profile = CommandProfile::new(
            2,
            2,
            KeyboardSettings::default(),
            vec![BindingOverride {
                gesture: Gesture {
                    key: Key::Alpha('E'),
                    modifiers: Modifiers {
                        insert: true,
                        ..Modifiers::none()
                    },
                },
                context: BindingContext::ExplicitReader,
                command: Command::Activate,
            }],
        )
        .checked()?;
        f.admission.replace_profile(profile).checked()?;
        f.eligibility.native_activate_supported = true;
        rearm(&mut f)?;
        for key in [Key::Enter, Key::Space] {
            let down = input(&f, key, 3, true);
            let up = input(&f, key, 3, false);
            assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
            assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
        }
        let modifier = input(&f, Key::Insert, 50, true);
        assert!(matches!(
            f.owner.offer(&modifier),
            InputDecision::ConsumeLocal(_)
        ));
        let mut down = input(&f, Key::Alpha('E'), 1, true);
        down.logical.modifiers.insert = true;
        let (action_id, pair) = committed(f.owner.offer(&down))?;
        let up = input(&f, Key::Alpha('E'), 1, false);
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        let up = input(&f, Key::Insert, 50, false);
        assert!(matches!(f.owner.offer(&up), InputDecision::ConsumeLocal(_)));
        driver.service(&mut f.reducer, &f.sink, &engine, Some(generation), |r| {
            records.push(r)
        });
        assert_eq!(wake_count.0.load(Ordering::Relaxed), 3);
        assert_eq!(records.len(), 1);
        let pending = native.pending_command_request().checked()?.checked()?;
        let target = f.context.resolved.object.checked()?;
        assert_eq!(pending.command_id, action_id);
        assert_eq!(pending.request.target, RequestTarget::Object(target));
        assert_eq!(pending.request.capability, Capability::Activate);
        assert!(!pending.typed_query);
        native
            .action(
                pending.request.id,
                NativeOperation::Action,
                f.context,
                CapabilityState::Supported,
                ActionAuthorization::Ordinary,
                |_| {
                    (
                        f.context,
                        NativeReceipt::ReportedSuccess,
                        Some(EffectEvidence {
                            request: pending.request.id,
                            target,
                            observed_at: broker.now(),
                            revision: f.context.resolved.revision,
                            text_revision: None,
                        }),
                    )
                },
            )
            .checked()?;
        driver.service(&mut f.reducer, &f.sink, &engine, Some(generation), |r| {
            records.push(r)
        });
        assert_eq!(records.len(), 2);
        let action = records.last().checked()?;
        assert_eq!(action.id, action_id);
        assert_eq!(action.outcome, TerminalOutcome::Completed);
        assert_eq!(output_count.load(Ordering::Relaxed), 1);
        assert_eq!(broker.outstanding(ProviderInstanceId::FIRST).checked()?, 0);
        assert_eq!(f.admission.occupied(), 0);
        Ok(())
    }

    #[test]
    fn explicit_activation_plan_uses_original_target_and_actual_native_effect() -> Result<(), String>
    {
        use crate::command_profile::{BindingOverride, Gesture};
        for effect_observed in [false, true] {
            let (mut f, _) = native_focus_fixture()?;
            let profile = CommandProfile::new(
                2,
                2,
                KeyboardSettings::default(),
                vec![BindingOverride {
                    gesture: Gesture {
                        key: Key::Alpha('E'),
                        modifiers: Modifiers {
                            insert: true,
                            ..Modifiers::none()
                        },
                    },
                    context: BindingContext::ExplicitReader,
                    command: Command::Activate,
                }],
            )
            .checked()?;
            f.admission.replace_profile(profile).checked()?;
            f.eligibility.native_activate_supported = true;
            rearm(&mut f)?;
            for key in [Key::Enter, Key::Space] {
                let down = input(&f, key, 2, true);
                let up = input(&f, key, 2, false);
                assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
                assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
            }
            let modifier = input(&f, Key::Insert, 50, true);
            assert!(matches!(
                f.owner.offer(&modifier),
                InputDecision::ConsumeLocal(_)
            ));
            let mut down = input(&f, Key::Alpha('E'), 1, true);
            down.logical.modifiers.insert = true;
            let (id, pair) = committed(f.owner.offer(&down))?;
            let up = input(&f, Key::Alpha('E'), 1, false);
            assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
            let up = input(&f, Key::Insert, 50, false);
            assert!(matches!(f.owner.offer(&up), InputDecision::ConsumeLocal(_)));
            let broker = f.sink.native_broker();
            let owner = broker.register_owner(ProviderInstanceId::FIRST).checked()?;
            let work = f.reducer.take_next().checked()?;
            let mut work = work.begin_native_activation().checked()?;
            let pending = owner.pending_command_request().checked()?.checked()?;
            let target = f.context.resolved.object.checked()?;
            assert_eq!(pending.command_id, id);
            assert_eq!(pending.command, &Command::Activate);
            assert_eq!(pending.operation, NativeOperation::Action);
            assert_eq!(pending.request.capability, Capability::Activate);
            assert_eq!(pending.request.target, RequestTarget::Object(target));
            assert_eq!(pending.request.revision, f.context.resolved.revision);
            assert!(!pending.typed_query);
            let mut calls = 0;
            let terminal = owner
                .action(
                    pending.request.id,
                    NativeOperation::Action,
                    f.context,
                    CapabilityState::Supported,
                    ActionAuthorization::Ordinary,
                    |_| {
                        calls += 1;
                        (
                            f.context,
                            NativeReceipt::ReportedSuccess,
                            effect_observed.then(|| EffectEvidence {
                                request: pending.request.id,
                                target,
                                observed_at: broker.now(),
                                revision: f.context.resolved.revision,
                                text_revision: None,
                            }),
                        )
                    },
                )
                .checked()?;
            assert_eq!(calls, 1);
            assert_eq!(work.poll_native().checked()?, Some(terminal));
            assert!(work.poll_native().is_err());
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
            assert_eq!(broker.outstanding(ProviderInstanceId::FIRST).checked()?, 0);
            assert!(f.reducer.take_terminal().is_none());
        }
        Ok(())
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
        let lab = LabCommandEvidence::normalize(&record, source, &[]).checked()?;
        assert_eq!(lab.action_outcome, "not-applied");
        assert_eq!(lab.outcome, "executed");
        assert!(matches!(
            LabCommandEvidence::normalize(
                &record,
                SourceRef {
                    source: source.source.checked_next().checked()?,
                    ..source
                },
                &[]
            ),
            Err(LabEvidenceError::WrongSource)
        ));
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
            let source = SourceRef {
                session: f.context.resolved.scope.session,
                provider: f.context.resolved.scope.provider,
                source: SourceId::FIRST,
            };
            let event_ids = vec!["independent-fixture-event".to_string()];
            if effect_observed {
                assert!(matches!(
                    LabCommandEvidence::normalize(&record, source, &[]),
                    Err(LabEvidenceError::MissingIndependentEffect)
                ));
                let lab = LabCommandEvidence::normalize(&record, source, &event_ids).checked()?;
                assert_eq!(lab.action_outcome, "applied");
                assert_eq!(lab.fixture_event_ids, event_ids);
                assert_eq!(lab.scope_revision, f.eligibility.lease.generation);
                let serialized = serde_json::to_value(lab).checked()?;
                assert_eq!(serialized.as_object().map(|o| o.len()), Some(9));
            } else {
                assert!(matches!(
                    LabCommandEvidence::normalize(&record, source, &event_ids),
                    Err(LabEvidenceError::ContradictoryEffect)
                ));
                let lab = LabCommandEvidence::normalize(&record, source, &[]).checked()?;
                assert_eq!(lab.action_outcome, "unknown");
            }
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
    fn mixed_foreground_mode_profile_recovery_preserves_terminals() -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let a = f.context.resolved.scope;
        let b = Scope {
            window: Some(WindowIncarnation::FIRST.checked_next().checked()?),
            ..a
        };
        let mut prepare_times = Vec::with_capacity(1000);
        let mut publish_times = Vec::with_capacity(1000);
        let mut disarm_times = Vec::with_capacity(1000);
        let mut cancel_times = Vec::with_capacity(1000);
        let mut terminal_times = Vec::with_capacity(1000);
        for i in 0..1000 {
            // The same physical pair survives A/B and the next activation.
            let down = input(&f, Key::Alpha('H'), 1, true);
            let (id, pair) = committed(f.owner.offer(&down))?;
            let start = Instant::now();
            f.admission.disarm();
            disarm_times.push(start.elapsed().as_nanos());
            if i % 10 == 0 {
                let profile = CommandProfile::inherited(i as u64 + 2, KeyboardSettings::default())
                    .checked()?;
                f.admission.replace_profile(profile).checked()?;
            }
            let start = Instant::now();
            let prep = f.admission.begin_prepare().checked()?;
            prepare_times.push(start.elapsed().as_nanos());
            f.context.resolved.scope = if i % 2 == 0 { b } else { a };
            f.sink
                .publish_live_contexts(f.eligibility.lease.generation, &[f.context])
                .checked()?;
            f.eligibility.lease = f.sink.live_lease(ProviderInstanceId::FIRST).checked()?;
            f.eligibility.native.scope = f.context.resolved.scope;
            f.eligibility.native.input_epoch += 1;
            f.eligibility.document_epoch = f.sink.document_epoch().current();
            f.eligibility.expires_at = f.eligibility.lease.expires_at;
            f.eligibility.observed_at = Instant::now();
            let start = Instant::now();
            f.admission.publish(prep, f.eligibility).checked()?;
            publish_times.push(start.elapsed().as_nanos());
            let start = Instant::now();
            assert_eq!(f.admission.cancel_queued(), 1);
            cancel_times.push(start.elapsed().as_nanos());
            let start = Instant::now();
            let terminal = f.admission.take_terminal().checked()?;
            terminal_times.push(start.elapsed().as_nanos());
            assert_eq!(terminal.id, id);
            assert_eq!(terminal.outcome, TerminalOutcome::CancelledStale);
            assert!(f.admission.take_terminal().is_none());
            let up = input(&f, Key::Alpha('H'), 1, false);
            assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
            assert_eq!(f.owner.held_owned(), 0);
            // A mode change cannot inherit browse authority; return to
            // browse only through another fresh preparation.
            f.eligibility.mode = ReaderMode::NativeFocus;
            rearm(&mut f)?;
            let down = input(&f, Key::Alpha('H'), 1, true);
            let up = input(&f, Key::Alpha('H'), 1, false);
            assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
            assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
            f.eligibility.mode = ReaderMode::BrowseDocument;
            rearm(&mut f)?;
            assert_eq!(f.admission.occupied(), 0);
            assert!(!f.sink.is_closed());
        }
        for (label, samples) in [
            ("prepare", &mut prepare_times),
            ("publish", &mut publish_times),
            ("disarm", &mut disarm_times),
            ("cancel", &mut cancel_times),
            ("terminal", &mut terminal_times),
        ] {
            samples.sort_unstable();
            let value = |p| {
                samples
                    .get((samples.len() - 1) * p / 100)
                    .copied()
                    .checked()
            };
            println!(
                "transition {label} ns: n={} p50={} p95={} p99={} max={}",
                samples.len(),
                value(50)?,
                value(95)?,
                value(99)?,
                samples.last().checked()?
            );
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
    fn ordinary_foreground_resync_defers_active_reduction_without_retiring_session(
    ) -> Result<(), String> {
        let mut f = fixture(Fact::Known(false))?;
        let mut busy = 0;
        let mut published = 0;
        for i in 0..1000 {
            let generation = f.eligibility.lease.generation;
            let mut next = f.context;
            next.resolved.scope.focus = next.resolved.scope.focus.and_then(|id| id.checked_next());
            let down = input(&f, Key::Alpha('H'), 1, true);
            let up = input(&f, Key::Alpha('H'), 1, false);
            let (id, pair) = committed(f.owner.offer(&down))?;
            if i % 10 == 0 {
                let guard = f
                    .sink
                    .begin_reduction(generation, Some(f.eligibility.document_epoch))
                    .checked()?;
                assert_eq!(
                    f.admission.resynchronize_foreground(generation, &[next]),
                    Err(ErrorCode::Busy)
                );
                assert_eq!(f.admission.begin_prepare(), Err(ActivationError::Busy));
                assert!(!f.sink.is_closed());
                assert_eq!(f.sink.live_generation(), Some(generation));
                busy += 1;
                drop(guard);
            }
            let changed = f
                .admission
                .resynchronize_foreground(generation, &[next])
                .checked()?;
            assert_ne!(generation, changed);
            assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
            assert_eq!(f.admission.cancel_queued(), 1);
            let terminal = f.reducer.take_terminal().checked()?;
            assert_eq!(terminal.id, id);
            assert_eq!(terminal.outcome, TerminalOutcome::CancelledStale);
            f.context = next;
            f.eligibility.lease = f.sink.live_lease(ProviderInstanceId::FIRST).checked()?;
            f.eligibility.native.scope = next.resolved.scope;
            f.eligibility.document_epoch = f.sink.document_epoch().current();
            f.eligibility.expires_at = f.eligibility.lease.expires_at;
            rearm(&mut f)?;
            published += 1;
            assert!(!f.sink.is_closed());
        }
        assert_eq!(f.admission.accounting().committed, 1000);
        assert_eq!(f.admission.accounting().drained, 1000);
        assert_eq!(busy, 100);
        assert_eq!(published, 1000);
        println!("foreground resync: transitions=1000 busy_retries={busy} published={published} terminal_retirements=0");
        // Terminal C1 loss is irreversible. No old lease or owner can rearm.
        let mut protected = f.context;
        protected.sensitivity = Sensitivity::Protected;
        let generation = f.eligibility.lease.generation;
        assert_eq!(
            f.admission
                .resynchronize_foreground(generation, &[protected]),
            Err(ErrorCode::Protected)
        );
        assert!(f.sink.is_closed());
        assert_eq!(f.admission.begin_prepare(), Err(ActivationError::Stopped));
        assert_eq!(
            f.admission
                .resynchronize_foreground(generation, &[f.context]),
            Err(ErrorCode::ProviderLost)
        );
        // Fresh session has distinct structural identity and a new owner.
        let (sink, _receiver) = EventSink::bounded(4, || {});
        let mut fresh = f.context;
        fresh.resolved.scope.session = SessionId::FIRST.checked_next().checked()?;
        let generation = sink.publish_live_contexts(0, &[fresh]).checked()?;
        assert_ne!(
            fresh.resolved.scope.session,
            f.context.resolved.scope.session
        );
        let profile = CommandProfile::inherited(1, KeyboardSettings::default()).checked()?;
        let admission = CommandAdmission::new_contract_test(sink.clone(), profile).checked()?;
        let mut owner = admission.claim_input_owner().checked()?;
        let prep = admission.begin_prepare().checked()?;
        let lease = sink.live_lease(ProviderInstanceId::FIRST).checked()?;
        let eligibility = Eligibility {
            observed_at: Instant::now(),
            lease,
            native: NativeWitness {
                scope: fresh.resolved.scope,
                input_epoch: 1,
                layout_revision: 1,
            },
            document_epoch: sink.document_epoch().current(),
            expires_at: lease.expires_at,
            ..f.eligibility
        };
        assert_eq!(generation, lease.generation);
        assert_eq!(admission.publish(prep, eligibility), Ok(()));
        let old = input(&f, Key::Alpha('H'), 1, true);
        assert!(matches!(owner.offer(&old), InputDecision::Pass(_)));
        assert_eq!(admission.occupied(), 0);
        Ok(())
    }

    #[test]
    fn shutdown_inventory_distinguishes_native_dispatch_and_late_effect() -> Result<(), String> {
        let (mut f, _) = native_focus_fixture()?;
        use crate::command_profile::{BindingOverride, Gesture};
        let profile = CommandProfile::new(
            2,
            2,
            KeyboardSettings::default(),
            vec![BindingOverride {
                gesture: Gesture {
                    key: Key::Alpha('E'),
                    modifiers: Modifiers {
                        insert: true,
                        ..Modifiers::none()
                    },
                },
                context: BindingContext::ExplicitReader,
                command: Command::Activate,
            }],
        )
        .checked()?;
        f.admission.replace_profile(profile).checked()?;
        f.eligibility.native_activate_supported = true;
        rearm(&mut f)?;
        let modifier = input(&f, Key::Insert, 50, true);
        assert!(matches!(
            f.owner.offer(&modifier),
            InputDecision::ConsumeLocal(_)
        ));
        let mut down = input(&f, Key::Alpha('E'), 1, true);
        down.logical.modifiers.insert = true;
        let (id, pair) = committed(f.owner.offer(&down))?;
        let up = input(&f, Key::Alpha('E'), 1, false);
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        let up = input(&f, Key::Insert, 50, false);
        assert!(matches!(f.owner.offer(&up), InputDecision::ConsumeLocal(_)));
        let broker = f.sink.native_broker();
        let owner = broker.register_owner(ProviderInstanceId::FIRST).checked()?;
        let mut work = f
            .reducer
            .take_next()
            .checked()?
            .begin_native_activation()
            .checked()?;
        let pending = owner.pending_command_request().checked()?.checked()?;
        let target = f.context.resolved.object.checked()?;
        let admission = f.admission.clone();
        let sink = f.sink.clone();
        let records = Arc::new(Mutex::new(Vec::new()));
        let observed = records.clone();
        admission
            .register_terminal_observer(Arc::new(move |record| {
                if let Ok(mut records) = observed.lock() {
                    records.push((record.id, record.outcome));
                }
            }))
            .checked()?;
        let mut inventory = None;
        let terminal = owner
            .action(
                pending.request.id,
                NativeOperation::Action,
                f.context,
                CapabilityState::Supported,
                ActionAuthorization::Ordinary,
                |_| {
                    // This closure has actually crossed C0's logical dispatch.
                    // The separate shutdown thread sees the operation in-flight.
                    let a = admission.clone();
                    let s = sink.clone();
                    inventory = std::thread::spawn(move || {
                        a.emergency_stop();
                        s.retire_on_shutdown();
                        a.shutdown_inventory()
                    })
                    .join()
                    .ok();
                    (
                        f.context,
                        NativeReceipt::ReportedSuccess,
                        Some(EffectEvidence {
                            request: pending.request.id,
                            target,
                            observed_at: broker.now(),
                            revision: f.context.resolved.revision,
                            text_revision: None,
                        }),
                    )
                },
            )
            .checked()?;
        let inventory = inventory.checked()?;
        assert_eq!(inventory.len(), 1);
        let unresolved = inventory.first().checked()?;
        assert_eq!(unresolved.id, id);
        assert!(matches!(
            unresolved.native,
            Some(NativeShutdownProgress::OwnerInFlight {
                dispatch: DispatchProgress::InFlight,
                terminal: Some(RequestTerminal::OutcomeUnknown(_))
            })
        ));
        assert!(matches!(terminal, RequestTerminal::OutcomeUnknown(_)));
        assert_eq!(work.poll_native().checked()?, Some(terminal));
        assert_eq!(
            records.lock().checked()?.as_slice(),
            &[(id, TerminalOutcome::OutcomeUnknown)]
        );
        assert_eq!(
            f.admission.accounting(),
            CommandAccounting {
                committed: 1,
                drained: 1,
                ready: 0,
                running: 0,
                terminal: 0
            }
        );
        assert_eq!(broker.outstanding(ProviderInstanceId::FIRST).checked()?, 0);
        Ok(())
    }

    #[test]
    fn sleep_resume_and_document_revocation_at_commit_boundary() -> Result<(), String> {
        for (document, after) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut f = fixture(Fact::Known(false))?;
            let control = f.admission.emergency_control();
            let epoch = f.sink.document_epoch();
            f.owner.commit_probe = Some(Box::new(move |committed| {
                if committed == after {
                    if document {
                        epoch.advance();
                    } else {
                        control.sleep();
                        assert_eq!(control.resume(), Ok(()));
                    }
                }
            }));
            let down = input(&f, Key::Alpha('H'), 1, true);
            let up = input(&f, Key::Alpha('H'), 1, false);
            let decision = f.owner.offer(&down);
            if after {
                let (id, pair) = committed(decision)?;
                assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
                assert_eq!(f.admission.cancel_queued(), 1);
                let record = f.reducer.take_terminal().checked()?;
                assert_eq!(record.id, id);
                assert_eq!(record.outcome, TerminalOutcome::CancelledStale);
            } else {
                assert!(matches!(decision, InputDecision::Pass(_)));
                assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
            }
            assert!(f.admission.accounting().balanced());
            assert_eq!(f.admission.occupied(), 0);
        }
        Ok(())
    }

    #[test]
    fn actual_stalled_engine_reducer_retains_command_past_shutdown_grace() -> Result<(), String> {
        use std::sync::mpsc;
        use std::time::Duration;
        struct BlockingSpeech {
            entered: mpsc::SyncSender<()>,
            release: Mutex<mpsc::Receiver<()>>,
        }
        impl okur_core::speech::SpeechOutput for BlockingSpeech {
            fn speak(&mut self, _: &str, _: bool) {
                let _ = self.entered.send(());
                if let Ok(release) = self.release.lock() {
                    let _ = release.recv_timeout(Duration::from_secs(5));
                }
            }
            fn stop(&mut self) {}
        }
        let mut f = fixture_with_policy(Fact::Known(false), true)?;
        f.admission.fixture_ready(f.eligibility.lease.generation);
        let records = Arc::new(Mutex::new(Vec::new()));
        let observed = records.clone();
        f.admission
            .register_terminal_observer(Arc::new(move |record| {
                if let Ok(mut records) = observed.lock() {
                    records.push((record.id, record.outcome));
                }
            }))
            .checked()?;
        let down = input(&f, Key::Alpha('H'), 1, true);
        let up = input(&f, Key::Alpha('H'), 1, false);
        let (id, pair) = committed(f.owner.offer(&down))?;
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        let (entered_tx, entered_rx) = mpsc::sync_channel(0);
        let (release_tx, release_rx) = mpsc::sync_channel(0);
        let (done_tx, done_rx) = mpsc::channel();
        let sink = f.sink.clone();
        let reduced = Some((
            f.eligibility.lease.generation,
            Some(f.eligibility.document_epoch),
        ));
        let mut reducer = f.reducer;
        let worker = std::thread::spawn(move || {
            use okur_core::{AomNode, Role, ScreenReaderEngine, VirtualBuffer, VirtualCursor};
            let page = AomNode::new(0, Role::Document).with_children(vec![
                AomNode::new(1, Role::Paragraph).with_text("Start"),
                AomNode::new(2, Role::Heading { level: 1 }).with_text("Next heading"),
            ]);
            let mut engine = ScreenReaderEngine::new(
                VirtualCursor::new(VirtualBuffer::from_aom(&page)),
                Box::new(BlockingSpeech {
                    entered: entered_tx,
                    release: Mutex::new(release_rx),
                }),
            );
            engine.app_mode = okur_core::engine::AppMode::VirtualBuffer;
            let n = crate::host::service_fixture_commands(
                &mut reducer,
                &sink,
                &Mutex::new(engine),
                reduced,
            );
            let _ = done_tx.send(n);
        });
        entered_rx.recv_timeout(Duration::from_secs(2)).checked()?;
        let mut exits = crate::host::Exits::new();
        f.admission.connect_emergency_exit(exits.sender());
        f.admission.emergency_control().stop();
        assert_eq!(
            exits.try_reason(),
            Some(crate::host::ExitReason::EmergencyStop)
        );
        f.sink.retire_on_shutdown();
        assert_eq!(
            done_rx.recv_timeout(Duration::from_millis(60)),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
        let unresolved = f.admission.shutdown_inventory();
        assert_eq!(unresolved.len(), 1);
        assert_eq!(unresolved.first().checked()?.id, id);
        assert_eq!(
            unresolved.first().checked()?.phase,
            RunningPhase::SemanticExecuting
        );
        assert_eq!(f.admission.accounting().running, 1);
        assert_eq!(f.admission.accounting().drained, 0);
        release_tx.send(()).checked()?;
        assert_eq!(done_rx.recv_timeout(Duration::from_secs(2)).checked()?, 1);
        worker
            .join()
            .map_err(|_| "reducer worker unwound".to_owned())?;
        assert_eq!(
            records.lock().checked()?.as_slice(),
            &[(id, TerminalOutcome::OutcomeUnknown)]
        );
        assert_eq!(f.admission.accounting().committed, 1);
        assert_eq!(f.admission.accounting().drained, 1);
        assert!(f.admission.accounting().balanced());
        Ok(())
    }

    #[test]
    fn cooperative_foreground_change_during_actual_reduction_keeps_session_alive(
    ) -> Result<(), String> {
        use std::sync::mpsc;
        use std::time::Duration;
        struct Speech {
            entered: mpsc::SyncSender<()>,
            release: Mutex<mpsc::Receiver<()>>,
        }
        impl okur_core::speech::SpeechOutput for Speech {
            fn speak(&mut self, _: &str, _: bool) {
                let _ = self.entered.send(());
                if let Ok(release) = self.release.lock() {
                    let _ = release.recv_timeout(Duration::from_secs(5));
                }
            }
            fn stop(&mut self) {}
        }
        let mut f = fixture_with_policy(Fact::Known(false), true)?;
        f.admission.fixture_ready(f.eligibility.lease.generation);
        let down = input(&f, Key::Alpha('H'), 1, true);
        let up = input(&f, Key::Alpha('H'), 1, false);
        let (id, pair) = committed(f.owner.offer(&down))?;
        assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
        let (entered_tx, entered_rx) = mpsc::sync_channel(0);
        let (release_tx, release_rx) = mpsc::sync_channel(0);
        let sink = f.sink.clone();
        let generation = f.eligibility.lease.generation;
        let reduced = Some((generation, Some(f.eligibility.document_epoch)));
        let mut reducer = f.reducer;
        let worker = std::thread::spawn(move || {
            use okur_core::{AomNode, Role, ScreenReaderEngine, VirtualBuffer, VirtualCursor};
            let page = AomNode::new(0, Role::Document).with_children(vec![
                AomNode::new(1, Role::Paragraph).with_text("Start"),
                AomNode::new(2, Role::Heading { level: 1 }).with_text("Heading"),
            ]);
            let engine = Mutex::new(ScreenReaderEngine::new(
                VirtualCursor::new(VirtualBuffer::from_aom(&page)),
                Box::new(Speech {
                    entered: entered_tx,
                    release: Mutex::new(release_rx),
                }),
            ));
            let mut records = Vec::new();
            crate::host::service_fixture_commands_with(
                &mut reducer,
                &sink,
                &engine,
                reduced,
                |r| records.push(r),
            );
            records
        });
        entered_rx.recv_timeout(Duration::from_secs(2)).checked()?;
        let mut next = f.context;
        next.resolved.scope.focus = next
            .resolved
            .scope
            .focus
            .and_then(|focus| focus.checked_next());
        assert_eq!(
            f.admission.resynchronize_foreground(generation, &[next]),
            Err(ErrorCode::Busy)
        );
        assert_eq!(f.admission.begin_prepare(), Err(ActivationError::Busy));
        release_tx.send(()).checked()?;
        let records = worker.join().map_err(|_| "reducer unwound".to_string())?;
        assert_eq!(records.len(), 1);
        assert_eq!(records.first().checked()?.id, id);
        assert_eq!(
            records.first().checked()?.outcome,
            TerminalOutcome::OutcomeUnknown
        );
        assert!(!f.sink.is_closed());
        assert_ne!(
            f.admission
                .resynchronize_foreground(generation, &[next])
                .checked()?,
            generation
        );
        assert!(!f.sink.is_closed());
        assert!(f.admission.accounting().balanced());
        Ok(())
    }

    #[test]
    fn stalled_reducer_shutdown_preserves_running_and_late_terminal() -> Result<(), String> {
        use std::sync::mpsc;
        use std::time::Duration;
        let mut f = fixture(Fact::Known(false))?;
        let records = Arc::new(Mutex::new(Vec::new()));
        let observed = records.clone();
        f.admission
            .register_terminal_observer(Arc::new(move |record| {
                if let Ok(mut records) = observed.lock() {
                    records.push((record.id, record.outcome));
                }
            }))
            .checked()?;
        let mut ids = Vec::new();
        for code in 1..=3 {
            let down = input(&f, Key::Alpha('H'), code, true);
            let up = input(&f, Key::Alpha('H'), code, false);
            let (id, pair) = committed(f.owner.offer(&down))?;
            assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
            ids.push(id);
        }
        let work = f.reducer.take_next().checked()?;
        let running_id = work.id();
        let (entered_tx, entered_rx) = mpsc::sync_channel(0);
        let (release_tx, release_rx) = mpsc::sync_channel(0);
        let worker = std::thread::spawn(move || -> Result<(), String> {
            work.mark_phase(RunningPhase::SemanticExecuting).checked()?;
            entered_tx.send(()).checked()?;
            // Genuinely blocked synchronous work. Timeout is only the test
            // watchdog, never an inferred effect or cancellation.
            release_rx.recv_timeout(Duration::from_secs(5)).checked()?;
            drop(work);
            Ok(())
        });
        entered_rx.recv_timeout(Duration::from_secs(2)).checked()?;
        let mut exits = crate::host::Exits::new();
        f.admission.connect_emergency_exit(exits.sender());
        f.admission.emergency_control().stop();
        assert_eq!(
            exits.try_reason(),
            Some(crate::host::ExitReason::EmergencyStop)
        );
        f.sink.retire_on_shutdown();
        let unresolved = f.admission.shutdown_inventory();
        assert_eq!(unresolved.len(), 1);
        let entry = unresolved.first().checked()?;
        assert_eq!(entry.id, running_id);
        assert_eq!(entry.phase, RunningPhase::SemanticExecuting);
        assert_eq!(
            f.admission.accounting(),
            CommandAccounting {
                committed: 3,
                drained: 2,
                ready: 0,
                running: 1,
                terminal: 0
            }
        );
        assert!(f.admission.accounting().balanced());
        assert_eq!(records.lock().checked()?.len(), 2);
        assert_eq!(f.admission.begin_prepare(), Err(ActivationError::Stopped));
        assert_eq!(
            f.admission.resume_from_sleep(),
            Err(ActivationError::Stopped)
        );
        release_tx.send(()).checked()?;
        worker.join().map_err(|_| "worker unwound".to_string())??;
        let mut actual = records.lock().checked()?.clone();
        actual.sort_by_key(|record| record.0);
        assert_eq!(actual.len(), 3);
        assert_eq!(
            actual.first().checked()?,
            &(running_id, TerminalOutcome::OutcomeUnknown)
        );
        assert!(actual
            .iter()
            .skip(1)
            .all(|record| record.1 == TerminalOutcome::CancelledStop));
        assert_eq!(
            actual.iter().map(|record| record.0).collect::<Vec<_>>(),
            ids
        );
        assert_eq!(
            f.admission.accounting(),
            CommandAccounting {
                committed: 3,
                drained: 3,
                ready: 0,
                running: 0,
                terminal: 0
            }
        );
        assert!(f.reducer.take_terminal().is_none());
        Ok(())
    }

    #[test]
    fn detached_mode_toggle_recovers_explicit_control_without_browse_capture() -> Result<(), String>
    {
        struct Speech;
        impl okur_core::speech::SpeechOutput for Speech {
            fn speak(&mut self, _: &str, _: bool) {}
            fn stop(&mut self) {}
        }
        let mut f = fixture_with_policy(Fact::Known(false), true)?;
        f.admission.fixture_ready(f.eligibility.lease.generation);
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
        let mut records = Vec::new();
        for index in 0..3 {
            let modifier = input(&f, Key::Insert, 50, true);
            assert!(matches!(
                f.owner.offer(&modifier),
                InputDecision::ConsumeLocal(_)
            ));
            let mut down = input(&f, Key::Alpha('N'), 1, true);
            down.logical.modifiers.insert = true;
            let (id, pair) = committed(f.owner.offer(&down))?;
            let up = input(&f, Key::Alpha('N'), 1, false);
            assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
            let up = input(&f, Key::Insert, 50, false);
            assert!(matches!(f.owner.offer(&up), InputDecision::ConsumeLocal(_)));
            crate::host::service_fixture_commands_with(
                &mut f.reducer,
                &f.sink,
                &engine,
                reduced,
                |r| records.push(r),
            );
            assert_eq!(records.last().checked()?.id, id);
            assert_eq!(
                records.last().checked()?.outcome,
                TerminalOutcome::Completed
            );
            let eng = engine.lock().checked()?;
            let browse = eng.shared_detached_browse_ready();
            assert_eq!(browse, index == 2);
            assert!(eng.shared_detached_controls_ready());
            drop(eng);
            f.admission
                .publish_fixture_readiness(f.eligibility.lease.generation, browse);
            rearm(&mut f)?;
            let down = input(&f, Key::Alpha('H'), 1, true);
            let up = input(&f, Key::Alpha('H'), 1, false);
            if browse {
                let (_, pair) = committed(f.owner.offer(&down))?;
                assert_eq!(f.owner.offer(&up), InputDecision::ConsumeLocal(pair));
            } else {
                assert!(matches!(f.owner.offer(&down), InputDecision::Pass(_)));
                assert!(matches!(f.owner.offer(&up), InputDecision::Pass(_)));
            }
        }
        assert_eq!(records.len(), 3);
        assert!(f.admission.accounting().balanced());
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
