//! Staged Windows owner-side demand servicing on approved W3 db35c0be.
//! No new queue, cursor, acquisition budget, permission source or output
//! route. Borrow the actual serial owner transaction and directory. The
//! native verifier must independently check the original scope, revision,
//! permission and provider lifetime; a callback ticket is negative only.
use crate::native_context::NativeObservationTicket;
use okur_core::{
    linearize::TableColumnContext,
    semantic_contract::{DocumentAdmissionError as Rejection, DocumentPageAllowance, Permission},
    AomNode,
};
use okur_runtime::events::document_publication::{
    ClosedRefetchCredit, ClosedRefetchInstallation, ClosedRefetchObservation, ClosedRefetchRequest,
    ClosedRefetchWork, DocumentCancellation, DocumentDirectory, DocumentTransaction,
    DocumentWindowLookup, PendingClosedRefetch,
};

pub struct AcquiredRefetch {
    pub observation: ClosedRefetchObservation,
    pub permission: Permission,
    pub root: AomNode,
    pub table: Option<TableColumnContext>,
}

#[allow(clippy::large_enum_variant)]
enum State {
    Demand,
    Reserved(ClosedRefetchCredit),
    Acquired(ClosedRefetchWork),
    Rendered(ClosedRefetchWork),
    Pending(PendingClosedRefetch),
    InstalledAwaitingValidation,
    Finished,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RefetchStep {
    Progress,
    Busy,
    Installed,
}

/// Existing work moved between serial owner turns, never copied or reissued.
/// Private to the native handoff. Unexpected abandonment retires the
/// original transfer even if no borrow of its directory remains.
pub(crate) struct SuspendedRefetch {
    request: ClosedRefetchRequest,
    state: Option<State>,
    cancellation: DocumentCancellation,
}

impl SuspendedRefetch {
    pub(crate) fn request(&self) -> ClosedRefetchRequest {
        self.request
    }
}

impl Drop for SuspendedRefetch {
    fn drop(&mut self) {
        if self.state.is_some() {
            self.cancellation.cancel();
        }
    }
}

/// The caller has already selected this exact demand using the shared
/// directory/reading cursor. No replay of a native forward continuation.
/// Unexpected abandonment retires the original transfer. An explicit
/// reading withdrawal abandons only this exact demand.
pub struct WindowsRetainedRefetch<'a> {
    transaction: &'a DocumentTransaction,
    directory: &'a mut DocumentDirectory,
    original: &'a NativeObservationTicket,
    request: ClosedRefetchRequest,
    state: State,
}

impl<'a> WindowsRetainedRefetch<'a> {
    pub fn new(
        transaction: &'a DocumentTransaction,
        directory: &'a mut DocumentDirectory,
        original: &'a NativeObservationTicket,
        request: ClosedRefetchRequest,
    ) -> Result<Self, Rejection> {
        if original.validate().is_err() || transaction.terminal().is_some() {
            transaction.cancellation().cancel();
            directory.abandon_closed_refetch(request);
            return Err(Rejection::Stale);
        }
        Ok(Self {
            transaction,
            directory,
            original,
            request,
            state: State::Demand,
        })
    }

    /// Move the original charged state back to the exact handoff. The
    /// borrowed adapter no longer owns cleanup after a successful move.
    pub(crate) fn suspend(mut self) -> Option<SuspendedRefetch> {
        if matches!(self.state, State::Finished) {
            return None;
        }
        let state = std::mem::replace(&mut self.state, State::Finished);
        Some(SuspendedRefetch {
            request: self.request,
            state: Some(state),
            cancellation: self.transaction.cancellation(),
        })
    }

    /// The handoff independently verifies the original directory/end
    /// and transaction before resuming. No new acquisition or request.
    pub(crate) fn resume(
        transaction: &'a DocumentTransaction,
        directory: &'a mut DocumentDirectory,
        original: &'a NativeObservationTicket,
        mut suspended: SuspendedRefetch,
    ) -> Result<Self, Rejection> {
        let state = suspended.state.take().ok_or(Rejection::Stale)?;
        Ok(Self {
            transaction,
            directory,
            original,
            request: suspended.request,
            state,
        })
    }

    fn reject<R>(&mut self, reason: Rejection) -> Result<R, Rejection> {
        self.transaction.cancellation().cancel();
        self.directory.abandon_closed_refetch(self.request);
        self.state = State::Finished;
        Err(reason)
    }

    fn fence(
        &mut self,
        verify: &mut impl FnMut(ClosedRefetchRequest) -> Result<(), Rejection>,
    ) -> Result<(), Rejection> {
        if self.original.validate().is_err() || self.transaction.terminal().is_some() {
            return self.reject(Rejection::Stale);
        }
        match verify(self.request) {
            Ok(()) => {
                if self.original.validate().is_err() || self.transaction.terminal().is_some() {
                    return self.reject(Rejection::Stale);
                }
                Ok(())
            }
            Err(Rejection::WouldBlock) => {
                // Busy cannot hide independently observed retirement.
                if self.original.validate().is_err() || self.transaction.terminal().is_some() {
                    return self.reject(Rejection::Stale);
                }
                Err(Rejection::WouldBlock)
            }
            Err(reason) => self.reject(reason),
        }
    }

    // Installation consumes the request but not its original authority.
    // A late independent verifier retry must also recheck the actual W3
    // resident window under the original live-state fence. In particular,
    // a still-current native receipt cannot turn a shared writer conflict
    // or a changed document epoch into successful installation.
    fn confirm_installed(&mut self) -> Result<RefetchStep, Rejection> {
        self.state = State::InstalledAwaitingValidation;
        let expected = self.request.descriptor().anchor.range;
        match self
            .directory
            .lookup(self.transaction, expected.logical_start)
        {
            Ok(DocumentWindowLookup::Resident(pin)) if pin.range() == expected => {
                drop(pin);
            }
            Err(Rejection::WouldBlock) => {
                if self.original.validate().is_err() || self.transaction.terminal().is_some() {
                    return self.reject(Rejection::Stale);
                }
                return Ok(RefetchStep::Busy);
            }
            Err(reason) => return self.reject(reason),
            _ => return self.reject(Rejection::Stale),
        }
        if self.original.validate().is_err() || self.transaction.terminal().is_some() {
            return self.reject(Rejection::Stale);
        }
        self.state = State::Finished;
        Ok(RefetchStep::Installed)
    }

    /// Execute one step on the existing worker. A Busy pre-acquisition
    /// check does not run the provider. After acquisition, Busy retains
    /// exactly the same shared work or sealed segment.
    ///
    /// The acquisition callback is called at most once. Its returned AOM
    /// and any native backing must fit the original reservations; native
    /// handles must be drained before returning. If it fails, including
    /// an ambiguous Busy, retire rather than reacquire.
    pub fn step(
        &mut self,
        allowance: DocumentPageAllowance,
        scratch_bytes: usize,
        mut verify: impl FnMut(ClosedRefetchRequest) -> Result<(), Rejection>,
        acquire: impl FnOnce(&mut ClosedRefetchCredit) -> Result<AcquiredRefetch, Rejection>,
    ) -> Result<RefetchStep, Rejection> {
        if matches!(self.state, State::Finished) {
            return Err(Rejection::Stale);
        }
        match self.fence(&mut verify) {
            Ok(()) => {}
            Err(Rejection::WouldBlock) => return Ok(RefetchStep::Busy),
            Err(reason) => return Err(reason),
        }
        let state = std::mem::replace(&mut self.state, State::Demand);
        match state {
            State::Demand | State::Reserved(_) => {
                let mut credit = match state {
                    State::Reserved(credit) => credit,
                    State::Demand => match self.directory.reserve_closed_refetch(
                        self.transaction,
                        self.request,
                        allowance,
                        scratch_bytes,
                    ) {
                        Ok(credit) => credit,
                        Err(Rejection::WouldBlock) => return Ok(RefetchStep::Busy),
                        Err(reason) => return self.reject(reason),
                    },
                    _ => return self.reject(Rejection::Stale),
                };
                // Reservation claims this exact demand. A contended fence
                // must retain the original credit, not reserve it again.
                match self.fence(&mut verify) {
                    Ok(()) => {}
                    Err(Rejection::WouldBlock) => {
                        self.state = State::Reserved(credit);
                        return Ok(RefetchStep::Busy);
                    }
                    Err(reason) => return Err(reason),
                }
                match credit.validate() {
                    Ok(()) => {}
                    Err(Rejection::WouldBlock) => {
                        self.state = State::Reserved(credit);
                        return Ok(RefetchStep::Busy);
                    }
                    Err(reason) => return self.reject(reason),
                }
                let data = match acquire(&mut credit) {
                    Ok(data) => data,
                    Err(reason) => return self.reject(reason),
                };
                let AcquiredRefetch {
                    observation,
                    permission,
                    root,
                    table,
                } = data;
                self.state = State::Acquired(match table {
                    Some(context) => credit.stage_table(observation, permission, root, context),
                    None => credit.stage(observation, permission, root),
                });
            }
            State::Acquired(mut work) => match work.prepare() {
                Ok(()) => self.state = State::Rendered(work),
                Err(Rejection::WouldBlock) => {
                    self.state = State::Acquired(work);
                    return Ok(RefetchStep::Busy);
                }
                Err(reason) => return self.reject(reason),
            },
            State::Rendered(mut work) => match work.try_finish() {
                Ok(pending) => self.state = State::Pending(pending),
                Err(Rejection::WouldBlock) => {
                    self.state = State::Rendered(work);
                    return Ok(RefetchStep::Busy);
                }
                Err(reason) => return self.reject(reason),
            },
            State::Pending(pending) => match self
                .directory
                .install_closed_refetch(self.transaction, pending)
            {
                ClosedRefetchInstallation::Installed => {
                    // The directory remains exclusively borrowed while
                    // post-install verification is contended. Never
                    // re-submit the consumed request or expose success
                    // before independent owner validation.
                    self.state = State::InstalledAwaitingValidation;
                }
                ClosedRefetchInstallation::Retry(pending) => {
                    self.state = State::Pending(pending);
                    return Ok(RefetchStep::Busy);
                }
                ClosedRefetchInstallation::Rejected(reason) => return self.reject(reason),
            },
            State::InstalledAwaitingValidation => return self.confirm_installed(),
            State::Finished => return self.reject(Rejection::Stale),
        }
        match self.fence(&mut verify) {
            Ok(()) if matches!(self.state, State::InstalledAwaitingValidation) => {
                self.confirm_installed()
            }
            Ok(()) => Ok(RefetchStep::Progress),
            Err(Rejection::WouldBlock) => Ok(RefetchStep::Busy),
            Err(reason) => Err(reason),
        }
    }

    /// Only normal withdrawal of this reading request, not source loss.
    pub fn withdraw(mut self) -> Result<(), Rejection> {
        if self.original.validate().is_err() || self.transaction.terminal().is_some() {
            return self.reject(Rejection::Stale);
        }
        if matches!(self.state, State::Finished) {
            return Err(Rejection::Stale);
        }
        if matches!(self.state, State::InstalledAwaitingValidation) {
            return self.reject(Rejection::Stale);
        }
        if !self.directory.abandon_closed_refetch(self.request) {
            return self.reject(Rejection::Stale);
        }
        self.state = State::Finished;
        Ok(())
    }
}

impl Drop for WindowsRetainedRefetch<'_> {
    fn drop(&mut self) {
        if !matches!(self.state, State::Finished) {
            self.transaction.cancellation().cancel();
            self.directory.abandon_closed_refetch(self.request);
        }
    }
}
