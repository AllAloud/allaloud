//! Common host orchestration for an original reducer-committed reading.
//! Only the existing reducer may hand its actual running CommandWork here.
//! No input policy, new reducer, queue, native call or legacy speech route.
use crate::command_admission::{CommandAdmission, CommandWork, RunningPhase, TerminalOutcome};
use crate::events::document_publication::{
    ClosedCursorAnchor, ClosedEndReceipt, ClosedLineLookup, ClosedRefetchRequest,
    ClosedWindowDescriptor, DocumentDirectory, DocumentReadingBinding, DocumentTransaction,
};
use crate::speech::output_port::{
    BoundDocumentReading, CallbackDisposition, DocumentWindowCursor, NativeProgressReceipt,
    OutputPort, OutputTag, ReadingSession, ReleasedNativeDispatch, Route, WindowReadingStep,
};
use crate::speech::TtsManager;
use okur_core::{command::Command, semantic_contract::ErrorCode, settings::SayAllUnit};
use std::sync::Arc;

mod plain;
pub use plain::{PlainReadingService, PlainReadingState};

/// Transfer to the existing host reading owner. The cursor is the original
/// W2 resident-pin VirtualCursor, not a second semantic cursor or copy.
/// An evicted initial line requires original bound demand before the
/// host initializes this same cursor. Unknown coverage is not accepted.
// Keep the exact bounded descriptor inline; this type
// must not introduce a separate heap owner for the demand.
#[allow(clippy::large_enum_variant)]
pub enum ReadingStart {
    Resident(DocumentWindowCursor),
    Demand(ClosedWindowDescriptor),
    /// Original W2 whole-line producer; never a resident cursor.
    Plain(Box<PlainReadingState>),
}

pub struct AttachedReading {
    pub(crate) session: ReadingSession,
    pub(crate) reader: BoundDocumentReading,
    pub(crate) start: ReadingStart,
    unit: SayAllUnit,
    initial_request: Option<ClosedRefetchRequest>,
    pending_tag: Option<OutputTag>,
    retired: bool,
}

/// Bounded service result for the existing owner. Demand is delivered once;
/// Waiting never authorizes acquisition or dispatch. Unknown is not end.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum ReadingService {
    Queued(OutputTag),
    Demand(ClosedRefetchRequest),
    WaitingForDemand,
    WaitingForOutput(OutputTag),
    CursorReady,
    Unknown { line: u64 },
    End,
}

impl AttachedReading {
    pub fn session(&self) -> &ReadingSession {
        &self.session
    }

    pub fn start(&self) -> &ReadingStart {
        &self.start
    }

    pub fn pending_tag(&self) -> Option<OutputTag> {
        self.pending_tag
    }

    /// Validate the exact already-issued host demand without allocating
    /// or claiming another acquisition. This remains valid while an
    /// original acquisition is retained. Before the sole reserve, the
    /// native owner additionally calls W3's validate_unclaimed_closed_refetch.
    /// W3 still owns native credit and final install authority.
    pub fn validate_native_demand(
        &self,
        port: &OutputPort,
        transaction: &DocumentTransaction,
        directory: &DocumentDirectory,
        request: ClosedRefetchRequest,
    ) -> Result<(), ErrorCode> {
        if self.retired || self.pending_tag.is_some() || self.initial_request != Some(request) {
            return Err(ErrorCode::Stale);
        }
        match self.reader.line(
            port,
            &self.session,
            transaction,
            directory,
            request.descriptor().start.lines,
        )? {
            ClosedLineLookup::Demand(actual) if actual == request.descriptor() => Ok(()),
            _ => Err(ErrorCode::Stale),
        }
    }

    /// Retired original only. Never infer absence from unrelated output
    /// inventory, Busy, a cancel request, or native callback delivery.
    /// W2 alone may reap a withdrawn pre-invocation entry; native-owned
    /// backing remains charged until its own exact release.
    pub fn reconcile_withdrawn_output(&mut self, port: &OutputPort) -> Result<bool, ErrorCode> {
        if !self.retired {
            return Err(ErrorCode::Unsupported);
        }
        let Some(tag) = self.pending_tag else {
            return Ok(true);
        };
        if port.original_tag_pending(tag)? {
            return Ok(false);
        }
        self.pending_tag = None;
        Ok(true)
    }

    /// Advance the original semantic owner by at most one bounded step.
    /// The existing W3 owner handles the returned acquisition credit;
    /// the existing W2 scheduler alone selects native dispatches.
    #[allow(clippy::too_many_arguments)]
    pub fn service(
        &mut self,
        port: &OutputPort,
        transaction: &DocumentTransaction,
        directory: &mut DocumentDirectory,
        manager: &TtsManager,
        route: Route,
        stage_limit: usize,
        end: Option<&ClosedEndReceipt>,
    ) -> Result<ReadingService, ErrorCode> {
        if self.retired {
            return Err(ErrorCode::Stale);
        }
        if matches!(self.start, ReadingStart::Plain(_)) {
            return Err(ErrorCode::Unsupported);
        }
        if !port.reading_session_current(&self.session)? {
            self.cancel_initial(directory);
            return Err(ErrorCode::Stale);
        }
        if let Some(tag) = self.pending_tag {
            return Ok(ReadingService::WaitingForOutput(tag));
        }
        if matches!(self.start, ReadingStart::Demand(_)) {
            if self.initial_request.is_none() {
                return match self.request_initial(port, transaction, directory)? {
                    Some(request) => Ok(ReadingService::Demand(request)),
                    None => Ok(ReadingService::WaitingForDemand),
                };
            }
            return match self.finish_initial(port, transaction, directory) {
                Ok(()) => Ok(ReadingService::CursorReady),
                Err(ErrorCode::Busy) => Err(ErrorCode::Busy),
                Err(error) => Err(error),
            };
        }
        if let Some(receipt) = end {
            if self
                .reader
                .at_verified_end(port, &self.session, transaction, directory, receipt)?
            {
                self.cancel_initial(directory);
                return Ok(ReadingService::End);
            }
        }
        let ReadingStart::Resident(cursor) = &self.start else {
            return Err(ErrorCode::Fault);
        };
        let step = self.reader.prepare_next_line(
            port,
            &self.session,
            transaction,
            directory,
            cursor,
            manager,
            route,
            stage_limit,
        )?;
        // Finish the preparation borrow before requesting another W3 window.
        let descriptor = match step {
            WindowReadingStep::Ready(job) => {
                // Resident admission proves the original demand has installed.
                // A later rendering Busy cannot resurrect that native request.
                self.initial_request = None;
                let tag = job.run()?;
                self.pending_tag = Some(tag);
                return Ok(ReadingService::Queued(tag));
            }
            WindowReadingStep::Unknown { line } => return Ok(ReadingService::Unknown { line }),
            WindowReadingStep::Demand(descriptor) => descriptor,
        };
        if let Some(request) = self.initial_request {
            if request.descriptor() != descriptor {
                return Err(ErrorCode::Stale);
            }
            return Ok(ReadingService::WaitingForDemand);
        }
        let request =
            self.reader
                .request_refetch(port, &self.session, transaction, directory, descriptor)?;
        self.initial_request = Some(request);
        Ok(ReadingService::Demand(request))
    }

    /// Exact original mark only; unrelated priorities stay with W2.
    /// Busy retains the original receipt on the caller, not a second queue.
    pub fn acknowledge_mark(
        &mut self,
        port: &OutputPort,
        transaction: &DocumentTransaction,
        receipt: &mut NativeProgressReceipt,
    ) -> Result<CallbackDisposition, ErrorCode> {
        if self.pending_tag != Some(receipt.tag()) {
            return Err(ErrorCode::Stale);
        }
        match &mut self.start {
            ReadingStart::Resident(cursor) => receipt.acknowledge_window_line(
                port,
                &mut self.reader,
                &self.session,
                transaction,
                cursor,
            ),
            // Native marks acknowledge the existing output ledger only.
            // The plain logical coordinate advances at the actual terminal.
            ReadingStart::Plain(_) => receipt.acknowledge(port),
            ReadingStart::Demand(_) => Err(ErrorCode::Fault),
        }
    }

    /// Do not discard the original cursor or tag on cancellation; the
    /// selected owner may still owe its exact terminal/backing receipt.
    pub fn acknowledge_terminal(
        &mut self,
        port: &OutputPort,
        transaction: &DocumentTransaction,
        receipt: &mut ReleasedNativeDispatch,
    ) -> Result<CallbackDisposition, ErrorCode> {
        if self.pending_tag != Some(receipt.tag()) {
            return Err(ErrorCode::Stale);
        }
        let result = match &mut self.start {
            ReadingStart::Resident(cursor) => receipt.acknowledge_window_completion(
                port,
                &mut self.reader,
                &self.session,
                transaction,
                cursor,
            )?,
            ReadingStart::Plain(state) => state.acknowledge_terminal(
                &mut self.reader,
                &self.session,
                port,
                transaction,
                receipt,
            )?,
            ReadingStart::Demand(_) => return Err(ErrorCode::Fault),
        };
        if matches!(
            result,
            CallbackDisposition::Current | CallbackDisposition::StaleRetired
        ) {
            self.pending_tag = None;
        }
        Ok(result)
    }

    /// Observe the last genuine completed unit from the existing W2
    /// cursor and original W3 pin. Call with the exact terminal tag before
    /// servicing another unit. Busy permits retry of this observation,
    /// not replay of the native operation or its consumed receipt.
    pub fn completed_window_anchor(
        &self,
        port: &OutputPort,
        transaction: &DocumentTransaction,
        tag: OutputTag,
    ) -> Result<Option<ClosedCursorAnchor>, ErrorCode> {
        if self.retired {
            return Err(ErrorCode::Stale);
        }
        self.reader
            .completed_window_anchor(port, &self.session, transaction, tag)
    }

    /// Queue only the exact original evicted line. The native document owner
    /// receives the request only once; later service cannot re-acquire it.
    pub fn request_initial(
        &mut self,
        port: &OutputPort,
        transaction: &DocumentTransaction,
        directory: &mut DocumentDirectory,
    ) -> Result<Option<ClosedRefetchRequest>, ErrorCode> {
        let ReadingStart::Demand(descriptor) = &self.start else {
            return Err(ErrorCode::Unsupported);
        };
        if !matches!(
            self.reader.line(port, &self.session, transaction, directory, 0)?,
            ClosedLineLookup::Demand(actual) if actual == *descriptor
        ) {
            return Err(ErrorCode::Stale);
        }
        if self.initial_request.is_some() {
            return Ok(None);
        }
        let request = self.reader.request_refetch(
            port,
            &self.session,
            transaction,
            directory,
            *descriptor,
        )?;
        self.initial_request = Some(request);
        Ok(Some(request))
    }

    /// Service the original installed line using the originally selected
    /// unit. Busy leaves the same demand and cursor state in place.
    pub fn finish_initial(
        &mut self,
        port: &OutputPort,
        transaction: &DocumentTransaction,
        directory: &DocumentDirectory,
    ) -> Result<(), ErrorCode> {
        if !matches!(self.start, ReadingStart::Demand(_)) || self.initial_request.is_none() {
            return Err(ErrorCode::Unsupported);
        }
        match self
            .reader
            .line(port, &self.session, transaction, directory, 0)?
        {
            ClosedLineLookup::Resident { .. } => {}
            ClosedLineLookup::Demand(_) => return Err(ErrorCode::Busy),
            ClosedLineLookup::Unknown { .. } => return Err(ErrorCode::Stale),
        }
        let cursor = self.reader.initial_cursor_for_unit(
            port,
            &self.session,
            transaction,
            directory,
            0,
            self.unit,
        )?;
        self.start = ReadingStart::Resident(cursor);
        self.initial_request = None;
        Ok(())
    }

    /// Revoke the original session before withdrawing only its own demand.
    /// Native backing and pending install receipts remain with their owners.
    pub fn cancel_initial(&mut self, directory: &mut DocumentDirectory) -> bool {
        self.session.cancel();
        self.retired = true;
        self.initial_request
            .take()
            .is_some_and(|request| directory.abandon_closed_refetch(request))
    }
}

#[allow(clippy::large_enum_variant)]
pub enum AttachProgress {
    Pending,
    Busy,
    Accepted(AttachedReading),
    Refused(TerminalOutcome),
}

/// Exactly one actual work token remains charged in C1's running slot.
/// Borrow the existing registered port and same original transfer/directory
/// until the semantic attachment is accepted/refused. Never hold an engine
/// or lifecycle lock over a native operation (none occurs in this module).
#[must_use = "service or explicitly refuse the original committed command"]
pub struct CommittedReading<'a> {
    state: AttachmentState,
    port: &'a OutputPort,
    transaction: &'a DocumentTransaction,
    directory: &'a DocumentDirectory,
}

impl<'a> CommittedReading<'a> {
    pub fn begin(
        work: CommandWork,
        port: &'a OutputPort,
        transaction: &'a DocumentTransaction,
        directory: &'a DocumentDirectory,
        unit: SayAllUnit,
    ) -> Result<Self, ErrorCode> {
        Ok(Self {
            state: AttachmentState::begin(work, unit)?,
            port,
            transaction,
            directory,
        })
    }

    pub fn step(&mut self) -> Result<AttachProgress, ErrorCode> {
        self.state.step(self.port, self.transaction, self.directory)
    }

    pub fn refuse(&mut self, outcome: TerminalOutcome) -> Result<AttachProgress, ErrorCode> {
        self.state.refuse(outcome)
    }
}

/// The actual committed command can span event-loop iterations without a
/// self-reference. The live host separately pins the exact W3 transfer.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AttachmentKind {
    Window,
    Plain,
}

struct AttachmentState {
    work: Option<CommandWork>,
    session: Option<ReadingSession>,
    reader: Option<BoundDocumentReading>,
    unit: SayAllUnit,
    kind: Option<AttachmentKind>,
}
impl AttachmentState {
    fn begin(work: CommandWork, unit: SayAllUnit) -> Result<Self, ErrorCode> {
        if work.intent().command != &Command::SayAll {
            work.finish(TerminalOutcome::Unsupported)
                .map_err(|_| ErrorCode::Fault)?;
            return Err(ErrorCode::Unsupported);
        }
        if work.mark_phase(RunningPhase::SemanticExecuting).is_err() {
            work.finish(TerminalOutcome::OutcomeUnknown)
                .map_err(|_| ErrorCode::Fault)?;
            return Err(ErrorCode::Fault);
        }
        Ok(Self {
            work: Some(work),
            session: None,
            reader: None,
            unit,
            kind: None,
        })
    }

    fn select_kind(&mut self, kind: AttachmentKind) -> Result<(), ErrorCode> {
        if self.kind.is_some_and(|original| original != kind) {
            return Err(ErrorCode::Unsupported);
        }
        self.kind = Some(kind);
        Ok(())
    }

    fn prepare_original(
        &mut self,
        port: &OutputPort,
        transaction: &DocumentTransaction,
    ) -> Result<Option<AttachProgress>, ErrorCode> {
        let work = self.work.as_ref().ok_or(ErrorCode::Stale)?;
        // This is the existing C1 atomic original command check, not
        // a new lock-dependent native lease sample. No deadline renewal.
        if let Some(outcome) = work.stale_outcome() {
            return self.refuse(outcome).map(Some);
        }
        if transaction.terminal().is_some() {
            return self.refuse(TerminalOutcome::CancelledStale).map(Some);
        }
        if self.session.is_none() {
            let origin = work.output_origin();
            let scope = origin.scope_state();
            let (Some(root), Some(anchor)) = (scope.revision, scope.object) else {
                return self.refuse(TerminalOutcome::Unsupported).map(Some);
            };
            match port.start_reading(&origin, root, anchor) {
                Ok(session) => {
                    self.session = Some(session);
                    return Ok(Some(AttachProgress::Pending));
                }
                Err(ErrorCode::Busy) => return Ok(Some(AttachProgress::Busy)),
                Err(error) => return self.reject_error(error).map(Some),
            }
        }
        let session = self.session.as_ref().ok_or(ErrorCode::Fault)?;
        if self.reader.is_none() {
            match port.bind_document_reading(session, transaction) {
                Ok(reader) => {
                    self.reader = Some(reader);
                    return Ok(Some(AttachProgress::Pending));
                }
                Err(ErrorCode::Busy) => return Ok(Some(AttachProgress::Busy)),
                Err(error) => return self.reject_error(error).map(Some),
            }
        }
        Ok(None)
    }

    fn step(
        &mut self,
        port: &OutputPort,
        transaction: &DocumentTransaction,
        directory: &DocumentDirectory,
    ) -> Result<AttachProgress, ErrorCode> {
        self.select_kind(AttachmentKind::Window)?;
        if let Some(progress) = self.prepare_original(port, transaction)? {
            return Ok(progress);
        }
        let session = self.session.as_ref().ok_or(ErrorCode::Fault)?;
        // Current common anchor contract is root-only, so original line
        // zero is selected. Do not guess an arbitrary native caret offset.
        let reader = self.reader.as_mut().ok_or(ErrorCode::Fault)?;
        let start = match reader.line(port, session, transaction, directory, 0) {
            Ok(ClosedLineLookup::Resident { .. }) => {
                match reader.initial_cursor_for_unit(
                    port,
                    session,
                    transaction,
                    directory,
                    0,
                    self.unit,
                ) {
                    Ok(cursor) => ReadingStart::Resident(cursor),
                    Err(ErrorCode::Busy) => return Ok(AttachProgress::Busy),
                    Err(error) => return self.reject_error(error),
                }
            }
            Ok(ClosedLineLookup::Demand(descriptor)) => ReadingStart::Demand(descriptor),
            Ok(ClosedLineLookup::Unknown { .. }) => {
                return self.refuse(TerminalOutcome::Unsupported);
            }
            Err(ErrorCode::Busy) => return Ok(AttachProgress::Busy),
            Err(error) => return self.reject_error(error),
        };
        self.accept_original(start)
    }

    fn accept_original(&mut self, start: ReadingStart) -> Result<AttachProgress, ErrorCode> {
        // Recheck the original command before accepting logical attachment.
        // The W2 session still independently fences every subsequent unit.
        let work = self.work.as_ref().ok_or(ErrorCode::Stale)?;
        if let Some(outcome) = work.stale_outcome() {
            return self.refuse(outcome);
        }
        let work = self.work.take().ok_or(ErrorCode::Fault)?;
        work.finish(TerminalOutcome::Completed)
            .map_err(|_| ErrorCode::Fault)?;
        let session = self.session.take().ok_or(ErrorCode::Fault)?;
        let reader = self.reader.take().ok_or(ErrorCode::Fault)?;
        Ok(AttachProgress::Accepted(AttachedReading {
            session,
            reader,
            start,
            unit: self.unit,
            initial_request: None,
            pending_tag: None,
            retired: false,
        }))
    }

    fn reject_error(&mut self, error: ErrorCode) -> Result<AttachProgress, ErrorCode> {
        self.refuse(match error {
            ErrorCode::Stale | ErrorCode::Protected | ErrorCode::PermissionDenied => {
                TerminalOutcome::CancelledStale
            }
            ErrorCode::Unsupported | ErrorCode::Partial => TerminalOutcome::Unsupported,
            _ => TerminalOutcome::Failed,
        })
    }

    pub fn refuse(&mut self, outcome: TerminalOutcome) -> Result<AttachProgress, ErrorCode> {
        // Completion is available only at the actual acceptance boundary.
        if outcome == TerminalOutcome::Completed {
            return Err(ErrorCode::Unsupported);
        }
        let work = self.work.take().ok_or(ErrorCode::Stale)?;
        if let Some(session) = self.session.take() {
            session.cancel();
        }
        drop(self.reader.take());
        work.finish(outcome).map_err(|_| ErrorCode::Fault)?;
        Ok(AttachProgress::Refused(outcome))
    }
}

impl Drop for AttachedReading {
    fn drop(&mut self) {
        // Logical revocation only. The original owner must explicitly
        // withdraw a queued demand and drain any native backing before drop.
        self.session.cancel();
    }
}

impl Drop for AttachmentState {
    fn drop(&mut self) {
        if let Some(session) = self.session.take() {
            session.cancel();
        }
        drop(self.reader.take());
        if let Some(work) = self.work.take() {
            // No native effect or output admission in this attachment.
            // Keep the actual C1 terminal accounting on all abandonment.
            let outcome = work
                .stale_outcome()
                .unwrap_or(TerminalOutcome::CancelledBeforeExecution);
            let _ = work.finish(outcome);
        }
    }
}

/// One original attachment owned by the existing host event loop. The
/// document owner supplies the existing, cache-charged W3 identity pin at
/// readiness, before a command can be accepted. No native adapter can
/// dequeue, replace the work or refresh its origin.
#[must_use = "service or retire the original host reading"]
pub struct HostReading {
    attachment: Option<AttachmentState>,
    attached: Option<AttachedReading>,
    binding: Arc<DocumentReadingBinding>,
    admission: CommandAdmission,
    port: OutputPort,
    retired: bool,
}

impl HostReading {
    pub(crate) fn begin(
        work: CommandWork,
        binding: Arc<DocumentReadingBinding>,
        admission: CommandAdmission,
        port: OutputPort,
        unit: SayAllUnit,
    ) -> Result<Self, ErrorCode> {
        let origin = work.output_origin();
        let expected = binding.origin();
        if Some(expected.root) != origin.scope_state().revision
            || expected.scope != origin.scope()
            || expected.generation != origin.generation()
            || expected.document_epoch != origin.document_epoch()
        {
            work.finish(TerminalOutcome::CancelledStale)
                .map_err(|_| ErrorCode::Fault)?;
            return Err(ErrorCode::Stale);
        }
        Ok(Self {
            attachment: Some(AttachmentState::begin(work, unit)?),
            attached: None,
            binding,
            admission,
            port,
            retired: false,
        })
    }

    /// Exact installed binding selected at command commitment; never
    /// accept a replacement Arc merely because its scope/revision match.
    pub(crate) fn matches_binding(&self, binding: &Arc<DocumentReadingBinding>) -> bool {
        Arc::ptr_eq(&self.binding, binding)
    }

    pub fn port(&self) -> &OutputPort {
        &self.port
    }

    /// The same bound transfer must be offered at every service step.
    /// Busy retains the existing command, binding, session and reader.
    pub fn attach(
        &mut self,
        transaction: &DocumentTransaction,
        directory: &DocumentDirectory,
    ) -> Result<bool, ErrorCode> {
        if self.retired {
            return Err(ErrorCode::Stale);
        }
        use okur_core::semantic_contract::DocumentAdmissionError as Rejection;
        match self
            .binding
            .validate_transaction(&self.admission, transaction)
        {
            Ok(()) => {}
            Err(Rejection::WouldBlock) => return Err(ErrorCode::Busy),
            Err(_) => {
                self.retire();
                return Err(ErrorCode::Stale);
            }
        }
        if let Some(attached) = &self.attached {
            return if matches!(attached.start, ReadingStart::Plain(_)) {
                Err(ErrorCode::Unsupported)
            } else {
                Ok(true)
            };
        }
        let state = self.attachment.as_mut().ok_or(ErrorCode::Stale)?;
        match state.step(&self.port, transaction, directory)? {
            AttachProgress::Pending => Ok(false),
            AttachProgress::Busy => Err(ErrorCode::Busy),
            AttachProgress::Accepted(attached) => {
                self.attachment = None;
                self.attached = Some(attached);
                Ok(true)
            }
            AttachProgress::Refused(_) => {
                self.attachment = None;
                self.retired = true;
                Err(ErrorCode::Stale)
            }
        }
    }

    /// The native owner supplies only its existing selected manager and
    /// original directory; all semantic progression remains in the host.
    #[allow(clippy::too_many_arguments)]
    pub fn service(
        &mut self,
        transaction: &DocumentTransaction,
        directory: &mut DocumentDirectory,
        manager: &TtsManager,
        route: Route,
        stage_limit: usize,
        end: Option<&ClosedEndReceipt>,
    ) -> Result<ReadingService, ErrorCode> {
        if !self.attach(transaction, directory)? {
            return Err(ErrorCode::Busy);
        }
        let attached = self.attached.as_mut().ok_or(ErrorCode::Fault)?;
        let result = attached.service(
            &self.port,
            transaction,
            directory,
            manager,
            route,
            stage_limit,
            end,
        );
        if matches!(
            result,
            Ok(ReadingService::End | ReadingService::Unknown { .. })
        ) {
            attached.cancel_initial(directory);
            self.retired = true;
        }
        result
    }

    pub fn validate_native_demand(
        &self,
        transaction: &DocumentTransaction,
        directory: &DocumentDirectory,
        request: ClosedRefetchRequest,
    ) -> Result<(), ErrorCode> {
        if self.retired || !self.binding.same_transfer(transaction) {
            return Err(ErrorCode::Stale);
        }
        self.attached
            .as_ref()
            .ok_or(ErrorCode::Stale)?
            .validate_native_demand(&self.port, transaction, directory, request)
    }

    /// Logical withdrawal is only possible after this original session
    /// retires. An actual native terminal must still use its receipt path.
    pub fn reconcile_withdrawn_output(&mut self) -> Result<bool, ErrorCode> {
        if !self.retired {
            return Err(ErrorCode::Unsupported);
        }
        match self.attached.as_mut() {
            Some(attached) => attached.reconcile_withdrawn_output(&self.port),
            None => Ok(true),
        }
    }

    pub fn pending_tag(&self) -> Option<OutputTag> {
        self.attached
            .as_ref()
            .and_then(AttachedReading::pending_tag)
    }

    pub fn acknowledge_mark(
        &mut self,
        transaction: &DocumentTransaction,
        receipt: &mut NativeProgressReceipt,
    ) -> Result<CallbackDisposition, ErrorCode> {
        if !self.binding.same_transfer(transaction) {
            return Err(ErrorCode::Stale);
        }
        self.attached
            .as_mut()
            .ok_or(ErrorCode::Stale)?
            .acknowledge_mark(&self.port, transaction, receipt)
    }

    pub fn acknowledge_terminal(
        &mut self,
        transaction: &DocumentTransaction,
        receipt: &mut ReleasedNativeDispatch,
    ) -> Result<CallbackDisposition, ErrorCode> {
        if !self.binding.same_transfer(transaction) {
            return Err(ErrorCode::Stale);
        }
        self.attached
            .as_mut()
            .ok_or(ErrorCode::Stale)?
            .acknowledge_terminal(&self.port, transaction, receipt)
    }

    /// Same exact terminal-derived coordinate. It is a semantic anchor,
    /// not a native range, renewed action authority or a second cursor.
    pub fn completed_window_anchor(
        &self,
        transaction: &DocumentTransaction,
        tag: OutputTag,
    ) -> Result<Option<ClosedCursorAnchor>, ErrorCode> {
        if self.retired || !self.binding.same_transfer(transaction) {
            return Err(ErrorCode::Stale);
        }
        self.attached
            .as_ref()
            .ok_or(ErrorCode::Stale)?
            .completed_window_anchor(&self.port, transaction, tag)
    }

    /// Independent logical retirement. Native handles and original cursor
    /// remain retained for the actual owner to drain, even after revocation.
    pub fn retire(&mut self) {
        self.retired = true;
        if let Some(mut state) = self.attachment.take() {
            let outcome = state
                .work
                .as_ref()
                .and_then(CommandWork::stale_outcome)
                .unwrap_or(TerminalOutcome::CancelledBeforeExecution);
            let _ = state.refuse(outcome);
        }
        if let Some(attached) = self.attached.as_mut() {
            attached.session.cancel();
            attached.retired = true;
        }
    }

    /// Only the original directory may withdraw its exact request. Calling
    /// this after logical retirement does not require live authority.
    pub fn withdraw(
        &mut self,
        transaction: &DocumentTransaction,
        directory: &mut DocumentDirectory,
    ) -> bool {
        if !self.retired || !self.binding.same_transfer(transaction) {
            return false;
        }
        self.attached
            .as_mut()
            .is_some_and(|a| a.cancel_initial(directory))
    }

    /// Observe independent lifecycle loss without renewing either origin.
    /// Busy never withdraws or fabricates a terminal.
    pub(crate) fn check_current(&mut self) -> Result<(), ErrorCode> {
        if self.retired {
            return Ok(());
        }
        if self
            .attachment
            .as_ref()
            .and_then(|state| state.work.as_ref())
            .is_some_and(|work| work.stale_outcome().is_some())
        {
            self.retire();
            return Ok(());
        }
        use okur_core::semantic_contract::DocumentAdmissionError as Rejection;
        match self.binding.validate(&self.admission) {
            Ok(()) => {}
            Err(Rejection::WouldBlock) => return Err(ErrorCode::Busy),
            Err(_) => {
                self.retire();
                return Ok(());
            }
        }
        if let Some(attached) = self.attached.as_ref() {
            if !self.port.reading_session_current(&attached.session)? {
                self.retire();
            } else if let Some(tag) = attached.pending_tag() {
                // A native owner may withdraw a prepared operation before
                // invocation. Exact absence is a discontinuity, never
                // completion or permission to skip to the next unit.
                if !self.port.original_tag_pending(tag)? {
                    self.retire();
                }
            }
        }
        Ok(())
    }

    pub fn retired(&self) -> bool {
        self.retired
    }

    /// Host-side inventory only. The native owner must additionally
    /// attest actual retirement of its exact original acquisition/backing.
    pub fn drained(&self) -> bool {
        self.retired
            && self.attachment.is_none()
            && self.attached.as_ref().is_none_or(|a| {
                a.pending_tag.is_none()
                    && a.initial_request.is_none()
                    && match &a.start {
                        ReadingStart::Plain(state) => state.drained(),
                        _ => true,
                    }
            })
    }
}
