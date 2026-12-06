//! Move the existing native publication to the original host lifecycle.
//! No new owner, transfer, cursor, queue, positive permission or revision
//! inference. Host still owns its actual original transaction and W2 session.
use crate::native_context::NativeObservationTicket;
use crate::retained_refetch::{
    AcquiredRefetch, RefetchStep, SuspendedRefetch, WindowsRetainedRefetch,
};
use okur_core::semantic_contract::{DocumentAdmissionError as Rejection, DocumentPageAllowance};
use okur_runtime::events::document_publication::{
    ClosedCoverageStatus, ClosedEndReceipt, ClosedRefetchCredit, ClosedRefetchRequest,
    DocumentCancellation, DocumentDirectory, DocumentTransaction,
};

#[must_use = "attach or retire the original native publication"]
pub struct WindowsDocumentHandoff {
    directory: DocumentDirectory,
    end: ClosedEndReceipt,
    original: NativeObservationTicket,
    cancellation: DocumentCancellation,
    // The original owner can retain one exact demand across turns. All
    // shared work keeps its existing reservation; no parallel queue.
    suspended: Option<SuspendedRefetch>,
}

pub struct HostDocumentParts<'a> {
    pub transaction: &'a DocumentTransaction,
    pub directory: &'a mut DocumentDirectory,
    pub end: &'a ClosedEndReceipt,
    /// Snapshot only; subsequent service uses the existing directory.
    pub coverage: ClosedCoverageStatus,
    original: &'a NativeObservationTicket,
    cancellation: &'a DocumentCancellation,
}

impl HostDocumentParts<'_> {
    /// Use before and after every host attachment/service step. A valid
    /// negative receipt cannot substitute for C1 or W2 authority.
    pub fn check_original(&self) -> Result<(), Rejection> {
        if self.original.validate().is_err() || self.transaction.terminal().is_some() {
            self.cancellation.cancel();
            return Err(Rejection::Stale);
        }
        Ok(())
    }
}

impl WindowsDocumentHandoff {
    pub(crate) fn new(
        directory: DocumentDirectory,
        end: ClosedEndReceipt,
        original: NativeObservationTicket,
        cancellation: DocumentCancellation,
    ) -> Self {
        Self {
            directory,
            end,
            original,
            cancellation,
            suspended: None,
        }
    }

    fn validate(
        &self,
        transaction: &DocumentTransaction,
    ) -> Result<ClosedCoverageStatus, Rejection> {
        if self.original.validate().is_err() {
            self.cancellation.cancel();
            return Err(Rejection::Stale);
        }
        // Same original directory, end and transfer instance, with the
        // shared live-state fence. Unknown coverage is not completion.
        let result = self
            .directory
            .closed_coverage_status(transaction, &self.end);
        if self.original.validate().is_err() {
            self.cancellation.cancel();
            return Err(Rejection::Stale);
        }
        match result {
            Ok(status) => Ok(status),
            Err(Rejection::WouldBlock) => Err(Rejection::WouldBlock),
            Err(reason) => {
                // Retire only the captured transfer, never a replacement
                // supplied by a delayed host operation.
                self.cancellation.cancel();
                Err(reason)
            }
        }
    }

    /// Borrow the existing charged publication for the common host
    /// attachment/service step. The host still independently validates
    /// its original command and output session.
    pub fn host_parts<'a>(
        &'a mut self,
        transaction: &'a DocumentTransaction,
    ) -> Result<HostDocumentParts<'a>, Rejection> {
        let coverage = self.validate(transaction)?;
        if self.suspended.is_some() {
            return Err(Rejection::WouldBlock);
        }
        Ok(HostDocumentParts {
            transaction,
            directory: &mut self.directory,
            end: &self.end,
            coverage,
            original: &self.original,
            cancellation: &self.cancellation,
        })
    }

    /// Service a request from the existing host binding. Exclusive
    /// borrowing prevents host access during an unvalidated install.
    pub fn begin_refetch<'a>(
        &'a mut self,
        transaction: &'a DocumentTransaction,
        request: ClosedRefetchRequest,
    ) -> Result<WindowsRetainedRefetch<'a>, Rejection> {
        self.validate(transaction)?;
        if self.suspended.is_some() {
            return Err(Rejection::WouldBlock);
        }
        WindowsRetainedRefetch::new(transaction, &mut self.directory, &self.original, request)
    }

    /// Accept exactly one request from the host; move this same handoff
    /// to the existing serial native owner for bounded service. While
    /// pending, no host borrow can expose a partly installed result.
    pub fn start_refetch(
        &mut self,
        transaction: &DocumentTransaction,
        request: ClosedRefetchRequest,
    ) -> Result<(), Rejection> {
        let adapter = self.begin_refetch(transaction, request)?;
        self.suspended = adapter.suspend();
        Ok(())
    }

    /// One original native-worker turn. Never invoke a native callback
    /// on the host reducer thread or hold a host/lifecycle lock across it.
    /// The existing worker supplies independent before/after authority.
    pub fn step_refetch(
        &mut self,
        transaction: &DocumentTransaction,
        allowance: DocumentPageAllowance,
        scratch_bytes: usize,
        verify: impl FnMut(ClosedRefetchRequest) -> Result<(), Rejection>,
        acquire: impl FnOnce(&mut ClosedRefetchCredit) -> Result<AcquiredRefetch, Rejection>,
    ) -> Result<RefetchStep, Rejection> {
        match self.validate(transaction) {
            Ok(_) => {}
            Err(Rejection::WouldBlock) => return Ok(RefetchStep::Busy),
            Err(reason) => {
                self.retire_pending_refetch();
                return Err(reason);
            }
        }
        let pending = self.suspended.take().ok_or(Rejection::Stale)?;
        let mut adapter = WindowsRetainedRefetch::resume(
            transaction,
            &mut self.directory,
            &self.original,
            pending,
        )?;
        let outcome = adapter.step(allowance, scratch_bytes, verify, acquire);
        if matches!(outcome, Ok(RefetchStep::Busy | RefetchStep::Progress)) {
            self.suspended = adapter.suspend();
        }
        outcome
    }

    /// Normal withdrawal on the same original transfer. Busy retains
    /// ownership; invalid authority retires the original and drains work.
    pub fn withdraw_pending_refetch(
        &mut self,
        transaction: &DocumentTransaction,
    ) -> Result<(), Rejection> {
        match self.validate(transaction) {
            Ok(_) => {}
            Err(Rejection::WouldBlock) => return Err(Rejection::WouldBlock),
            Err(reason) => {
                self.retire_pending_refetch();
                return Err(reason);
            }
        }
        let pending = self.suspended.take().ok_or(Rejection::Stale)?;
        WindowsRetainedRefetch::resume(transaction, &mut self.directory, &self.original, pending)?
            .withdraw()
    }

    #[cfg(feature = "native-preview-qualification")]
    pub(crate) fn withdraw_host_reading(
        &mut self,
        transaction: &DocumentTransaction,
        reading: &mut okur_runtime::host::committed_reading::HostReading,
    ) {
        reading.withdraw(transaction, &mut self.directory);
    }

    /// Explicit retirement never needs authority from a replacement.
    /// The native worker has returned before work can be suspended;
    /// retire the original before returning any retained shared charges.
    pub fn retire_pending_refetch(&mut self) {
        self.cancellation.cancel();
        if let Some(pending) = self.suspended.take() {
            self.directory.abandon_closed_refetch(pending.request());
            drop(pending);
        }
    }
}

impl Drop for WindowsDocumentHandoff {
    fn drop(&mut self) {
        self.retire_pending_refetch();
    }
}
