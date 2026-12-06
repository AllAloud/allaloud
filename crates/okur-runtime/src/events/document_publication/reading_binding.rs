//! Proposed W3/W2 common seam. Original document authority only, never
//! command, reading-session, dispatch, cursor mutation or speech authority.
use super::*;
use crate::command_admission::CommandAdmission;
use okur_core::semantic_contract::{ObjectRef, RevisionRef};

/// Identity supplied from the original W2/C1 reading commitment, not a
/// refreshed snapshot. This value alone cannot authorize reading.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DocumentReadingOrigin {
    pub root: RevisionRef,
    pub scope: Scope,
    pub generation: u64,
    pub document_epoch: u64,
}

/// Exact original transfer and registered runtime lane. Non-cloneable and
/// cache-charged; no independent command lane, cursor or native ownership.
/// Does not keep a strong CommandAdmission reference (avoid a session cycle).
pub struct DocumentReadingBinding {
    state: Arc<TransferState>,
    sink: EventSink,
    origin: DocumentReadingOrigin,
    _lease: CacheLease,
}

fn validate_lane(sink: &EventSink, admission: &CommandAdmission) -> Result<(), Rejection> {
    if sink
        .command_admission()
        .is_some_and(|registered| registered.same_instance(admission))
    {
        Ok(())
    } else {
        Err(Rejection::Stale)
    }
}

impl DocumentTransaction {
    /// Called off the native keyboard callback at original reading session
    /// preparation. The caller must separately establish its W2 session
    /// authority; this cannot renew or derive a command origin.
    pub fn bind_reading(
        &self,
        admission: &CommandAdmission,
        origin: DocumentReadingOrigin,
    ) -> Result<DocumentReadingBinding, Rejection> {
        validate_lane(&self.sink, admission)?;
        if self.state.key.root != origin.root
            || !self
                .state
                .key
                .scope
                .matches(origin.scope, ScopeMatch::Document)
            || self.state.generation != origin.generation
            || self.state.epoch != origin.document_epoch
        {
            return Err(Rejection::Stale);
        }
        self.state.validate(&self.sink)?;
        let lease = CacheBudget::reserve(
            &self.state._lease.0,
            std::mem::size_of::<DocumentReadingBinding>() + 32,
        )?;
        self.state.validate(&self.sink)?;
        Ok(DocumentReadingBinding {
            state: self.state.clone(),
            sink: self.sink.clone(),
            origin,
            _lease: lease,
        })
    }
}

impl DocumentReadingBinding {
    pub fn origin(&self) -> DocumentReadingOrigin {
        self.origin
    }
    pub fn key(&self) -> DocumentTransferKey {
        self.state.key
    }

    /// Nonblocking original authority check for W2's own final fences.
    /// Does not claim atomicity with a later external speech/native effect.
    pub fn validate(&self, admission: &CommandAdmission) -> Result<(), Rejection> {
        validate_lane(&self.sink, admission)?;
        self.state.validate(&self.sink)
    }

    pub fn terminal(&self) -> Option<DocumentTerminal> {
        self.state.terminal.get().copied()
    }

    /// Independent wake for the exact original document transfer. The W2
    /// reading session also needs its own independent revocation authority.
    pub async fn revoked(&self) -> DocumentTerminal {
        self.state.wait_revoked(&self.sink).await
    }

    /// Structural identity only, independent of current/retired state.
    /// Distinguishes a misrouted callback from retirement of its real
    /// original transfer. Does not authorize any operation.
    pub(crate) fn same_transfer(&self, transaction: &DocumentTransaction) -> bool {
        Arc::ptr_eq(&self.state, &transaction.state)
    }

    /// Reject even an identically keyed transaction from another runtime,
    /// or a different transfer of the same original document revision.
    pub fn validate_transaction(
        &self,
        admission: &CommandAdmission,
        transaction: &DocumentTransaction,
    ) -> Result<(), Rejection> {
        if !self.same_transfer(transaction) {
            return Err(Rejection::Stale);
        }
        self.validate(admission)
    }

    /// Obtain the existing directory's original logical line, with exact
    /// transfer-instance checks before and after lookup. Demand/Unknown
    /// remain explicit. This is not a speech or action authorization.
    pub fn line(
        &self,
        admission: &CommandAdmission,
        transaction: &DocumentTransaction,
        directory: &DocumentDirectory,
        line: u64,
    ) -> Result<ClosedLineLookup, Rejection> {
        self.validate_transaction(admission, transaction)?;
        let result = directory.closed_line(transaction, line)?;
        self.validate(admission)?;
        Ok(result)
    }
    pub fn text_unit(
        &self,
        admission: &CommandAdmission,
        transaction: &DocumentTransaction,
        directory: &DocumentDirectory,
        unit: ClosedTextUnit,
        index: u64,
    ) -> Result<ClosedTextLookup, Rejection> {
        self.validate_transaction(admission, transaction)?;
        let result = directory.closed_text_unit(transaction, unit, index)?;
        self.validate(admission)?;
        Ok(result)
    }
    /// W2 whole-unit input binding; does not grant speech authority.
    pub fn open_plain_unit(
        &self,
        admission: &CommandAdmission,
        transaction: &DocumentTransaction,
        builder: &DocumentPlainFieldBuilder,
        unit: PlainLogicalUnit,
    ) -> Result<PlainUnitOpen, Rejection> {
        self.validate_transaction(admission, transaction)?;
        let result = builder.open_logical_unit(transaction, unit)?;
        self.validate(admission)?;
        Ok(result)
    }

    pub fn plain_input<'a>(
        &self,
        admission: &CommandAdmission,
        transaction: &DocumentTransaction,
        builder: &DocumentPlainFieldBuilder,
        reader: &'a mut PlainUnitReader,
    ) -> Result<PlainUnitInput<'a>, Rejection> {
        self.validate_transaction(admission, transaction)?;
        let result = reader.input(transaction, builder)?;
        self.validate(admission)?;
        Ok(result)
    }
    /// W2 grammar preflight to render transition on the exact original
    /// reader. Busy does not advance or reset it.
    pub fn rewind_plain_unit(
        &self,
        admission: &CommandAdmission,
        transaction: &DocumentTransaction,
        reader: &mut PlainUnitReader,
    ) -> Result<(), Rejection> {
        self.validate_transaction(admission, transaction)?;
        reader.rewind_after_preflight(transaction)
    }

    /// Input consumption is not native speech progress. W2 must commit
    /// actual output separately under its original session authority.
    pub fn consume_plain_input(
        &self,
        admission: &CommandAdmission,
        transaction: &DocumentTransaction,
        reader: &mut PlainUnitReader,
        start: u64,
        end: u64,
    ) -> Result<(), Rejection> {
        self.validate_transaction(admission, transaction)?;
        reader.consume(transaction, start, end)
    }
    /// Exact original semantic coordinate, not a completion or cursor
    /// mutation. W2 may commit this only at its independent terminal fence.
    pub fn plain_global_unit(
        &self,
        admission: &CommandAdmission,
        transaction: &DocumentTransaction,
        reader: &PlainUnitReader,
    ) -> Result<PlainGlobalUnit, Rejection> {
        self.validate_transaction(admission, transaction)?;
        let result = reader.global_unit(transaction)?;
        self.validate(admission)?;
        Ok(result)
    }
    pub fn cursor_anchor(
        &self,
        admission: &CommandAdmission,
        transaction: &DocumentTransaction,
        directory: &DocumentDirectory,
        range: DocumentSegmentRange,
        offset: usize,
    ) -> Result<ClosedCursorLookup, Rejection> {
        self.validate_transaction(admission, transaction)?;
        let result = directory.closed_cursor_anchor(transaction, range, offset)?;
        self.validate(admission)?;
        Ok(result)
    }
    pub fn focus_anchor(
        &self,
        admission: &CommandAdmission,
        transaction: &DocumentTransaction,
        directory: &DocumentDirectory,
        object: ObjectRef,
        occurrence: u64,
    ) -> Result<ClosedCursorLookup, Rejection> {
        self.validate_transaction(admission, transaction)?;
        let result = directory.closed_focus_anchor(transaction, object, occurrence)?;
        self.validate(admission)?;
        Ok(result)
    }
    pub fn restore_cursor_anchor(
        &self,
        admission: &CommandAdmission,
        transaction: &DocumentTransaction,
        directory: &DocumentDirectory,
        anchor: ClosedCursorAnchor,
    ) -> Result<ClosedCursorLookup, Rejection> {
        self.validate_transaction(admission, transaction)?;
        let result = directory.restore_closed_cursor(transaction, anchor)?;
        self.validate(admission)?;
        Ok(result)
    }
    /// W2's existing resident cursor can retain a pin through eviction.
    /// Derive the original coordinate from that pin, not a new query.
    /// The caller must still establish its exact original session and
    /// genuine native terminal/progress at its independent mutation fence.
    pub fn pinned_cursor_anchor(
        &self,
        admission: &CommandAdmission,
        transaction: &DocumentTransaction,
        segment: &PublishedDocumentSegment,
        offset: usize,
    ) -> Result<ClosedCursorAnchor, Rejection> {
        self.validate_transaction(admission, transaction)?;
        let result = segment.pinned_cursor_anchor(transaction, offset)?;
        self.validate(admission)?;
        Ok(result)
    }
}
