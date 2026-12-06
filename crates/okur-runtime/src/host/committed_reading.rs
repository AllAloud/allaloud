//! Common host orchestration for an original reducer-committed reading.
//! Only the existing reducer may hand its actual running CommandWork here.
//! No input policy, new reducer, queue, native call or legacy speech route.
use crate::command_admission::{CommandWork, RunningPhase, TerminalOutcome};
use crate::events::document_publication::{
    ClosedEndReceipt, ClosedLineLookup, ClosedRefetchRequest, ClosedWindowDescriptor,
    DocumentDirectory, DocumentTransaction,
};
use crate::speech::output_port::{
    BoundDocumentReading, CallbackDisposition, DocumentWindowCursor, NativeProgressReceipt,
    OutputPort, OutputTag, ReadingSession, ReleasedNativeDispatch, Route, WindowReadingStep,
};
use crate::speech::TtsManager;
use okur_core::{command::Command, semantic_contract::ErrorCode, settings::SayAllUnit};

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
        let ReadingStart::Resident(cursor) = &mut self.start else {
            return Err(ErrorCode::Fault);
        };
        receipt.acknowledge_window_line(port, &mut self.reader, &self.session, transaction, cursor)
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
        let ReadingStart::Resident(cursor) = &mut self.start else {
            return Err(ErrorCode::Fault);
        };
        let result = receipt.acknowledge_window_completion(
            port,
            &mut self.reader,
            &self.session,
            transaction,
            cursor,
        )?;
        if matches!(
            result,
            CallbackDisposition::Current | CallbackDisposition::StaleRetired
        ) {
            self.pending_tag = None;
        }
        Ok(result)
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
    work: Option<CommandWork>,
    port: &'a OutputPort,
    transaction: &'a DocumentTransaction,
    directory: &'a DocumentDirectory,
    session: Option<ReadingSession>,
    reader: Option<BoundDocumentReading>,
    unit: SayAllUnit,
}

impl<'a> CommittedReading<'a> {
    pub fn begin(
        work: CommandWork,
        port: &'a OutputPort,
        transaction: &'a DocumentTransaction,
        directory: &'a DocumentDirectory,
        unit: SayAllUnit,
    ) -> Result<Self, ErrorCode> {
        if work.intent().command != &Command::SayAll {
            work.finish(TerminalOutcome::Unsupported)
                .map_err(|_| ErrorCode::Fault)?;
            return Err(ErrorCode::Unsupported);
        }
        // Only logical attachment; no native dispatch or cursor/output
        // progress occurs until the existing bound reader services a unit.
        if work.mark_phase(RunningPhase::SemanticExecuting).is_err() {
            work.finish(TerminalOutcome::OutcomeUnknown)
                .map_err(|_| ErrorCode::Fault)?;
            return Err(ErrorCode::Fault);
        }
        Ok(Self {
            work: Some(work),
            port,
            transaction,
            directory,
            session: None,
            reader: None,
            unit,
        })
    }

    pub fn step(&mut self) -> Result<AttachProgress, ErrorCode> {
        let work = self.work.as_ref().ok_or(ErrorCode::Stale)?;
        // This is the existing C1 atomic original command check, not
        // a new lock-dependent native lease sample. No deadline renewal.
        if let Some(outcome) = work.stale_outcome() {
            return self.refuse(outcome);
        }
        if self.transaction.terminal().is_some() {
            return self.refuse(TerminalOutcome::CancelledStale);
        }
        if self.session.is_none() {
            let origin = work.output_origin();
            let scope = origin.scope_state();
            let (Some(root), Some(anchor)) = (scope.revision, scope.object) else {
                return self.refuse(TerminalOutcome::Unsupported);
            };
            match self.port.start_reading(&origin, root, anchor) {
                Ok(session) => {
                    self.session = Some(session);
                    return Ok(AttachProgress::Pending);
                }
                Err(ErrorCode::Busy) => return Ok(AttachProgress::Busy),
                Err(error) => return self.reject_error(error),
            }
        }
        let session = self.session.as_ref().ok_or(ErrorCode::Fault)?;
        if self.reader.is_none() {
            match self.port.bind_document_reading(session, self.transaction) {
                Ok(reader) => {
                    self.reader = Some(reader);
                    return Ok(AttachProgress::Pending);
                }
                Err(ErrorCode::Busy) => return Ok(AttachProgress::Busy),
                Err(error) => return self.reject_error(error),
            }
        }
        // Current common anchor contract is root-only, so original line
        // zero is selected. Do not guess an arbitrary native caret offset.
        let reader = self.reader.as_mut().ok_or(ErrorCode::Fault)?;
        let start = match reader.line(self.port, session, self.transaction, self.directory, 0) {
            Ok(ClosedLineLookup::Resident { .. }) => {
                match reader.initial_cursor_for_unit(
                    self.port,
                    session,
                    self.transaction,
                    self.directory,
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
        // Recheck the original command before accepting logical attachment.
        // The W2 session still independently fences every subsequent unit.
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

impl Drop for CommittedReading<'_> {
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
