//! Move the existing native publication to the original host lifecycle.
//! No new owner, transfer, cursor, queue, positive permission or revision
//! inference. Host still owns its actual original transaction and W2 session.
use crate::native_context::NativeObservationTicket;
use crate::retained_refetch::WindowsRetainedRefetch;
use okur_core::semantic_contract::DocumentAdmissionError as Rejection;
use okur_runtime::events::document_publication::{
    ClosedCoverageStatus, ClosedEndReceipt, ClosedRefetchRequest, DocumentCancellation,
    DocumentDirectory, DocumentTransaction,
};

#[must_use = "attach or retire the original native publication"]
pub struct WindowsDocumentHandoff {
    directory: DocumentDirectory,
    end: ClosedEndReceipt,
    original: NativeObservationTicket,
    cancellation: DocumentCancellation,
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
    pub(super) fn new(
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
        WindowsRetainedRefetch::new(transaction, &mut self.directory, &self.original, request)
    }
}

impl Drop for WindowsDocumentHandoff {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}
