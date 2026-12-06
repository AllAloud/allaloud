//! Compile-checked W2 adapter pattern, not native/acoustic qualification.
//! Each native owner supplies real selected route health and independent
//! cancellation. No native API may execute inside a shared ledger lock.
use okur_core::announcement::Announcement;
use okur_core::semantic_contract::{ErrorCode, ObjectRef, RevisionRef, SessionId};
use okur_runtime::command_admission::{CommandAdmission, CommandOutputOrigin, OutputState};
use okur_runtime::speech::output_port::{
    CallbackDisposition, HealthEvidence, HistoryText, NativeDispatch, NativeEvent, OutputControl,
    OutputOrigin, OutputPort, OutputTag, Priority, ReadingSession, Route, SpeechMark,
};
use std::task::Waker;
use std::time::Instant;

pub fn connect(
    admission: CommandAdmission,
    session: SessionId,
    route: Route,
    work: &Waker,
    cancellation: &Waker,
) -> Result<(OutputPort, OutputControl), ErrorCode> {
    let port = OutputPort::new(admission, session, route)?;
    port.register_work_waker(work);
    let control = port.control();
    control.register_cancel_waker(cancellation);
    Ok((port, control))
}

/// Native host wiring uses the existing SharedFocusOutput interface;
/// a platform supplies this object to run_with_shared_focus_output and
/// uses the connection only after the host attaches it.
pub fn host_port(
    session: SessionId,
    route: Route,
) -> (
    Box<dyn okur_runtime::host::SharedFocusOutput>,
    okur_runtime::speech::output_port::OutputConnection,
) {
    let (focus, connection) = okur_runtime::speech::output_port::FocusOutput::new(session, route);
    (Box::new(focus), connection)
}

/// Probe must independently verify that the selected backend/route
/// can provide feedback. A configured voice or successful enqueue is
/// not proof. Timer owner calls expire_health even with no reader work.
pub fn health(
    port: &OutputPort,
    probe: impl FnOnce() -> HealthEvidence,
) -> Result<OutputState, ErrorCode> {
    let ticket = port.health_ticket()?;
    port.report_health(ticket, probe())
}

/// Independent timer, not the dispatch worker. A successful return
/// does not prove native playback has stopped. No scheduler lock.
pub fn health_tick(port: &OutputPort) -> Result<(), ErrorCode> {
    port.expire_health()
}

/// W1 preparation must also cap its immutable eligibility expiry.
/// This is not permission to activate native keyboard interception.
pub fn cap_eligibility_deadline(
    port: &OutputPort,
    native_deadline: Instant,
) -> Result<Instant, ErrorCode> {
    Ok(native_deadline.min(port.health_deadline()?))
}

pub fn present_command(
    port: &OutputPort,
    original: &CommandOutputOrigin,
    rendered: &str,
) -> Result<OutputTag, ErrorCode> {
    let origin = port.command_origin(original)?;
    port.submit(&origin, Priority::Interactive, rendered)
}

/// Existing typed announcement after semantic verbosity filtering.
/// No intermediate rendered String outside the output reservation.
pub fn present_announcement(
    port: &OutputPort,
    original: &OutputOrigin,
    announcement: &Announcement,
) -> Result<OutputTag, ErrorCode> {
    port.submit_announcement(original, Priority::Interactive, announcement)
}

/// The existing semantic owner validates the revision-scoped anchor and
/// supplies a manifest for the exact rendered payload. Native adapters
/// map these offsets to their own offset units; never invent mark IDs
/// from a backend's untagged progress or successful submission.
pub fn present_marked(
    port: &OutputPort,
    original: &OutputOrigin,
    rendered: &str,
    marks: &[SpeechMark],
) -> Result<OutputTag, ErrorCode> {
    port.submit_marked(original, Priority::Reading, rendered, marks)
}

/// Short-lived ordinary reading observation only; actual Say All uses
/// ReadingSession below. This is advisory, not a cursor-mutation permit.
/// Never call command_origin again to refresh an interrupted producer.
pub fn reading_may_continue(port: &OutputPort, original: &OutputOrigin) -> Result<bool, ErrorCode> {
    port.reading_is_current(original)
}

/// One owner calls this. Native submission follows the final logical
/// check immediately, outside the ledger. The adapter retains original
/// dispatch until it can independently confirm release of native resources.
/// No retry of an uncertain native effect.
pub fn next(
    port: &OutputPort,
) -> Result<Option<okur_runtime::speech::output_port::PreparedDispatch>, ErrorCode> {
    port.take_dispatch()
}

/// The owner retains the prepared token on Busy. On
/// CancelledBeforeDispatch, acknowledge cancellation without native
/// submission. Dropping an unattempted token also abandons it and wakes
/// the scheduler. NativeDispatch owns text only after this succeeds.
pub fn dispatch(
    port: &OutputPort,
    prepared: &okur_runtime::speech::output_port::PreparedDispatch,
) -> Result<NativeDispatch, ErrorCode> {
    port.begin_native_call(prepared)
}

/// On Busy retain this exact tag/event in bounded native ownership and
/// retry it, without synthesizing another event or replaying speech.
/// Actual retirement can still win while the C1 lifecycle is contended.
pub fn callback(
    port: &OutputPort,
    tag: OutputTag,
    event: NativeEvent,
) -> Result<CallbackDisposition, ErrorCode> {
    port.callback(tag, event)
}

/// Independent owner checks both epoch and exact selective cancellation
/// for the actual native utterance. Serialize stop against the native
/// handle lifecycle; never stop a replacement based on an old tag.
/// Return means request only, not physical silence. Register then check.
pub fn cancel_if_obsolete(
    control: &OutputControl,
    active: OutputTag,
    waker: &Waker,
    request_native_stop: impl FnOnce(),
) {
    control.register_cancel_waker(waker);
    if control.cancellation_requested(active) {
        request_native_stop();
    }
}

/// A watchdog with actual operation-failure evidence can revoke the
/// exact attempted dispatch even while the scheduler ledger is busy.
/// This is not terminal acknowledgement or authority to retry speech.
pub fn operation_lost(control: &OutputControl, tag: OutputTag) -> Result<u64, ErrorCode> {
    control.native_operation_lost(tag)
}

/// Settings/UI owner must establish explicit opt-in. The presentation
/// owner separately chooses eligible ordinary output; diagnostic/viewer
/// speech uses the normal excluded submission path instead.
pub fn history_opt_in(port: &OutputPort, enabled: bool) -> Result<(), ErrorCode> {
    port.set_history_enabled(enabled)
}

pub fn history_eligible(
    port: &OutputPort,
    origin: &OutputOrigin,
    rendered: &str,
) -> Result<OutputTag, ErrorCode> {
    port.submit_history_eligible(origin, Priority::Interactive, rendered, &[])
}

/// Only in response to an explicit user selection. No automatic export,
/// recursive speech or implicit clipboard mutation.
pub fn selected_history_text(port: &OutputPort, tag: OutputTag) -> Result<HistoryText, ErrorCode> {
    port.history_item_text(tag)
}

/// Only when the existing semantic presentation policy explicitly
/// requests a reading interruption, not for every notification.
pub fn interrupt_reading_for_feedback(
    port: &OutputPort,
    origin: &OutputOrigin,
    priority: Priority,
    rendered: &str,
) -> Result<OutputTag, ErrorCode> {
    port.submit_interrupting_reading(origin, priority, rendered)
}

/// Isolated producer fixture: actual committed Say All, independently
/// validated root/anchor, and the existing semantic reducer. No active
/// command route is enabled by this example.
pub fn start_reading(
    port: &OutputPort,
    command: &CommandOutputOrigin,
    root: RevisionRef,
    anchor: ObjectRef,
) -> Result<ReadingSession, ErrorCode> {
    port.start_reading(command, root, anchor)
}

/// Busy means retry, not retirement. False means stop acquiring.
pub fn session_may_continue(
    port: &OutputPort,
    session: &ReadingSession,
) -> Result<bool, ErrorCode> {
    port.reading_session_current(session)
}

pub fn reading_unit(
    port: &OutputPort,
    session: &ReadingSession,
    rendered: &str,
    marks: &[SpeechMark],
) -> Result<OutputTag, ErrorCode> {
    port.submit_reading(session, rendered, marks)
}

fn main() {}
