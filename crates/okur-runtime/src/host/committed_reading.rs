//! Proposed narrow common host module (host/committed_reading.rs).
//! Only the existing reducer may hand its actual running CommandWork here.
//! No input policy, new reducer, queue, native call or legacy speech route.
use crate::command_admission::{CommandWork, RunningPhase, TerminalOutcome};
use crate::events::document_publication::{
    ClosedLineLookup, ClosedWindowDescriptor, DocumentDirectory, DocumentTransaction,
};
use crate::speech::output_port::{
    BoundDocumentReading, DocumentWindowCursor, OutputPort, ReadingSession,
};
use okur_core::{command::Command, semantic_contract::ErrorCode, settings::SayAllUnit};

/// Transfer to the existing host reading owner. The cursor is the original
/// W2 resident-pin VirtualCursor, not a second semantic cursor or copy.
/// An evicted initial line requires original bound demand before the
/// host initializes this same cursor. Unknown coverage is not accepted.
pub(crate) enum ReadingStart {
    Resident(DocumentWindowCursor),
    Demand(ClosedWindowDescriptor),
}

pub(crate) struct AttachedReading {
    pub session: ReadingSession,
    pub reader: BoundDocumentReading,
    pub start: ReadingStart,
}

#[allow(clippy::large_enum_variant)]
pub(crate) enum AttachProgress {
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
pub(crate) struct CommittedReading<'a> {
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
                return self.refuse(TerminalOutcome::Unsupported)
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
