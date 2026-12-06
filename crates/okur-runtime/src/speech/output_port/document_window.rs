//! W2/W3 common review patch, requiring W3 94a31455 or its reviewed successor.
//! This attaches the actual original transfer binding, not a replacement
//! document model. The existing host/reducer owns the semantic cursor.
use super::*;
use crate::events::document_publication::{
    ClosedLineLookup, ClosedRefetchRequest, ClosedWindowDescriptor, DocumentDirectory,
    DocumentReadingBinding, DocumentReadingOrigin, DocumentTransaction,
};
use okur_core::semantic_contract::{DocumentAdmissionError as Rejection, DocumentTerminal};

fn rejection(error: Rejection) -> ErrorCode {
    match error {
        Rejection::WouldBlock => ErrorCode::Busy,
        Rejection::Stale => ErrorCode::Stale,
        Rejection::Protected => ErrorCode::Protected,
        Rejection::InvalidChunk => ErrorCode::InvalidBoundary,
        Rejection::Unsupported => ErrorCode::Unsupported,
    }
}

impl ReadingDocumentFence for DocumentReadingBinding {
    fn current(&self, admission: &CommandAdmission) -> Result<bool, ErrorCode> {
        // Preserve Busy; an unavailable live-state read is not a proof
        // of retirement. Check exact terminal again after validation.
        match self.validate(admission) {
            Ok(()) => Ok(self.terminal().is_none()),
            Err(Rejection::WouldBlock) => Err(ErrorCode::Busy),
            Err(_) => Ok(false),
        }
    }
}

/// One charged W3 binding shared with the original W2 session fence.
/// This fixed handle does not own a cursor, buffer copy, queue or task.
/// The caller scopes the existing supervisor's revoked future to this
/// reading session and retains the original W3 resident pin as needed.
pub struct BoundDocumentReading {
    binding: Arc<DocumentReadingBinding>,
    revocation: ReadingRevocation,
}

impl OutputPort {
    /// Bind the existing original reading session to an exact W3
    /// transaction before admitting the first logical output unit.
    /// Never derive these coordinates from the current document.
    pub fn bind_document_reading(
        &self,
        session: &ReadingSession,
        transaction: &DocumentTransaction,
    ) -> Result<BoundDocumentReading, ErrorCode> {
        if !session.origin.owner.ptr_eq(&Arc::downgrade(&self.0)) {
            return Err(ErrorCode::Stale);
        }
        let Authority::Reading {
            original,
            session: id,
        } = &session.origin.authority
        else {
            return Err(ErrorCode::Stale);
        };
        if *id != session.id || !self.reading_session_current(session)? {
            return Err(ErrorCode::Stale);
        }
        let binding = Arc::new(
            transaction
                .bind_reading(
                    &self.0.admission,
                    DocumentReadingOrigin {
                        root: session.root,
                        scope: original.scope(),
                        generation: original.generation(),
                        document_epoch: original.document_epoch(),
                    },
                )
                .map_err(rejection)?,
        );
        // Actual W3 cache lease retained by this one shared binding.
        self.attach_reading_document(session, binding.clone())?;
        Ok(BoundDocumentReading {
            binding,
            revocation: session.revocation(),
        })
    }
}

impl BoundDocumentReading {
    fn check(
        &self,
        port: &OutputPort,
        session: &ReadingSession,
        transaction: &DocumentTransaction,
    ) -> Result<(), ErrorCode> {
        if self.revocation.id != session.id
            || !self.revocation.owner.ptr_eq(&Arc::downgrade(&port.0))
            || !session.origin.owner.ptr_eq(&Arc::downgrade(&port.0))
            || !port.reading_session_current(session)?
        {
            return Err(ErrorCode::Stale);
        }
        self.binding
            .validate_transaction(&port.0.admission, transaction)
            .map_err(rejection)
    }

    /// Borrow only the exact already committed W3 line pin. Demand and
    /// Unknown remain distinct; no cursor movement or speech from lookup.
    pub fn line(
        &self,
        port: &OutputPort,
        session: &ReadingSession,
        transaction: &DocumentTransaction,
        directory: &DocumentDirectory,
        ordinal: u64,
    ) -> Result<ClosedLineLookup, ErrorCode> {
        self.check(port, session, transaction)?;
        let result = self
            .binding
            .line(&port.0.admission, transaction, directory, ordinal)
            .map_err(rejection)?;
        self.check(port, session, transaction)?;
        Ok(result)
    }

    /// Use the existing exact evicted-window demand path; never request
    /// a guessed range from Unknown or from a refreshed transfer.
    pub fn request_refetch(
        &self,
        port: &OutputPort,
        session: &ReadingSession,
        transaction: &DocumentTransaction,
        directory: &mut DocumentDirectory,
        descriptor: ClosedWindowDescriptor,
    ) -> Result<ClosedRefetchRequest, ErrorCode> {
        self.check(port, session, transaction)?;
        directory
            .request_closed_refetch(transaction, descriptor)
            .map_err(rejection)
    }

    /// Driven by the existing independent supervisor, not the native
    /// callback or output ledger. Exact terminal revokes only this
    /// original session; a delayed result cannot cancel a replacement.
    pub async fn revoked(&self) -> DocumentTerminal {
        let terminal = self.binding.revoked().await;
        self.revocation.cancel();
        terminal
    }
}
