//! Compile-checked migration patterns, not native hardware qualification.
//! The native adapter supplies actual observed identity, permission, context,
//! layout, input authority, budgeted query data and independent effects.
use okur_core::input::KeyAction;
use okur_core::semantic_contract::{
    ActionAuthorization, ActionDispatch, CapabilityState, DispatchPermit, EffectEvidence,
    ErrorCode, NativeReceipt, QueryResult, Usage,
};
use okur_runtime::command_admission::{
    ActivationError, CommandAdmission, Eligibility, InputDecision, InputOwner, ModifierRelease,
    NativeInput,
};
use okur_runtime::events::LiveContext;
use okur_runtime::native_requests::{
    CommandQueryFacts, NativeOperation, NativeOwner, PendingCommandRequest, RequestTerminal,
};
use std::task::Waker;

/// Outside the hook, start the preparation *before* acquiring independent
/// foreground/input evidence. The closure publishes C1 context as necessary,
/// takes its corresponding lease, and returns the actual observed witness.
pub fn prepare(
    admission: &CommandAdmission,
    resolve: impl FnOnce() -> Result<Eligibility, ActivationError>,
) -> Result<(), ActivationError> {
    let ticket = admission.begin_prepare()?;
    let observed = resolve()?;
    admission.publish(ticket, observed)
}

/// Routine foreground change, off the hook. Caller first pauses old
/// native capture and revokes old W2 output. Reacquire on each Busy retry;
/// never retry an old observation. Initial publication and identical healthy
/// heartbeat renewal use the existing C1 publication interface.
pub fn resynchronize(
    admission: &CommandAdmission,
    sink: &okur_runtime::EventSink,
    resolve: impl FnOnce() -> Result<Vec<LiveContext>, ErrorCode>,
) -> Result<u64, ErrorCode> {
    admission.disarm();
    let ticket = sink.live_generation().ok_or(ErrorCode::Busy)?;
    let group = resolve()?;
    admission.resynchronize_foreground(ticket, &group)
}

/// Return the actual disposition and release classification to the adapter.
/// NativeInput must be transient; it cannot be stored as diagnostics.
pub fn decide(
    owner: &mut InputOwner,
    native: &NativeInput,
) -> (InputDecision, KeyAction, Option<ModifierRelease>) {
    let decision = owner.offer(native);
    let release = owner.take_modifier_release();
    (decision, decision.key_action(), release)
}

/// Use in WH_KEYBOARD_LL, with scan/extended/side information and actual
/// injected flags. CallNextHookEx on Pass; suppress only a committed decision.
pub fn windows_callback(
    owner: &mut InputOwner,
    native: &NativeInput,
) -> (InputDecision, KeyAction, Option<ModifierRelease>) {
    decide(owner, native)
}

/// Use on the CGEventTap owner thread; inspect secure input, disabled tap,
/// layout, and independent focus evidence outside the callback.
pub fn macos_callback(
    owner: &mut InputOwner,
    native: &NativeInput,
) -> (InputDecision, KeyAction, Option<ModifierRelease>) {
    decide(owner, native)
}

/// Use on the capability-qualified X11 grab/event owner. Observe actual
/// replay/suppression failure and call suppression_failed; do not reinject
/// uncertain input. Not a Wayland interception grant.
pub fn x11_callback(
    owner: &mut InputOwner,
    native: &NativeInput,
) -> (InputDecision, KeyAction, Option<ModifierRelease>) {
    decide(owner, native)
}

pub fn native_suppression_failed(owner: &InputOwner, committed: InputDecision) {
    owner.suppression_failed(committed);
}

/// Register a real owner-loop scheduling signal, then discover work. The
/// wake implementation must only signal its loop, not acquire provider data.
pub fn connect_native_loop(owner: &NativeOwner, waker: &Waker) -> Result<(), ErrorCode> {
    owner.register_command_waker(waker)
}

pub fn service_query(
    owner: &NativeOwner,
    pending: &PendingCommandRequest,
    independently_resolved: LiveContext,
    capability: CapabilityState,
    acquire: impl FnOnce(&DispatchPermit) -> (LiveContext, Usage, QueryResult<CommandQueryFacts>),
) -> Result<(), ErrorCode> {
    if !pending.typed_query || pending.operation != NativeOperation::Query {
        return Err(ErrorCode::Unsupported);
    }
    owner.query_command(
        pending.request.id,
        independently_resolved,
        capability,
        acquire,
    )
}

pub fn service_action(
    owner: &NativeOwner,
    pending: &PendingCommandRequest,
    independently_resolved: LiveContext,
    capability: CapabilityState,
    observe: impl FnOnce(&ActionDispatch) -> (LiveContext, NativeReceipt, Option<EffectEvidence>),
) -> Result<RequestTerminal, ErrorCode> {
    if pending.typed_query || pending.operation != NativeOperation::Action {
        return Err(ErrorCode::Unsupported);
    }
    owner.action(
        pending.request.id,
        pending.operation,
        independently_resolved,
        capability,
        ActionAuthorization::Ordinary,
        observe,
    )
}

/// The actual owner drains after each wake, resolving each request's original
/// identity immediately before dispatch. Never create another command queue.
pub fn next_native_request(
    owner: &NativeOwner,
) -> Result<Option<PendingCommandRequest>, ErrorCode> {
    owner.pending_command_request()
}

fn main() {}
