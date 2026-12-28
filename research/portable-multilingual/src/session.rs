//! A single bounded portable document-to-speech handoff. This is driven by the
//! existing native owner: no threads, native side effects, or additional queue.
//! The caller keeps the external aggregate credit and actual provider authority.
use crate::{
    document::{Admission, DocumentError, DocumentFragment, DocumentPlanner, Status},
    marks::{Callback, Tracker},
    owner::{
        self, Child, ChildReceipt, LeaseState, MarkError, NativeChild, Parent, Progress,
        Reservation, SerialLease, Signal, VoiceReadback,
    },
    Hint, Language, Literal, Offset, Profile, Run, Span, MAX_FRAGMENT_BYTES, MAX_RUNS,
    MAX_UNIT_BYTES,
};

/// Minimum reservation for the bounded planner/fragment heap backing. The
/// original owner reserves this before construction and releases it only when
/// this handle is dropped. It separately charges presentation/native backing.
pub const PLAN_BACKING_BYTES: usize =
    MAX_UNIT_BYTES + MAX_FRAGMENT_BYTES + MAX_RUNS * std::mem::size_of::<Run>();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Planner(DocumentError),
    Lease(owner::Error),
    StaleParent,
    Busy,
    NoReadyRun,
    InvalidFragment,
    PlanCredit,
}
impl From<DocumentError> for Error {
    fn from(e: DocumentError) -> Self {
        Self::Planner(e)
    }
}
impl From<owner::Error> for Error {
    fn from(e: owner::Error) -> Self {
        Self::Lease(e)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next<'a> {
    NeedInput,
    Ready { run: Run, text: &'a str },
    Complete,
}

/// Does not admit protected content or route Off through a new speech path.
/// A failed native handoff cannot be retried or skip the original source.
pub struct DocumentSession<'a> {
    parent: Parent,
    planner: DocumentPlanner<'a>,
    lease: SerialLease<'a>,
    fragment: DocumentFragment,
    index: usize,
}
impl<'a> DocumentSession<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        parent: Parent,
        admission: Admission,
        profile: Profile<'a>,
        hints: &'a [Hint],
        literals: &'a [Literal],
        manual: Option<Language>,
        plan_credit: usize,
        child_credit_limit: usize,
    ) -> Result<Self, Error> {
        if plan_credit < PLAN_BACKING_BYTES {
            return Err(Error::PlanCredit);
        }
        let lease = SerialLease::new(parent, profile, Offset::default(), child_credit_limit)?;
        let planner = DocumentPlanner::new(
            admission,
            profile,
            hints,
            literals,
            parent.source_revision,
            manual,
        )?;
        let fragment = DocumentFragment::default();
        let actual = planner
            .buffer_capacity()
            .saturating_add(fragment.text.capacity())
            .saturating_add(
                fragment
                    .runs
                    .capacity()
                    .saturating_mul(std::mem::size_of::<Run>()),
            );
        if actual > plan_credit {
            return Err(Error::PlanCredit);
        }
        Ok(Self {
            parent,
            planner,
            lease,
            fragment,
            index: 0,
        })
    }
    fn check(&self, current: Parent) -> Result<(), Error> {
        if current != self.parent {
            return Err(Error::StaleParent);
        }
        Ok(())
    }
    fn check_open(&self, current: Parent) -> Result<(), Error> {
        self.check(current)?;
        if self.lease.state() != LeaseState::Open {
            return Err(owner::Error::NotOpen.into());
        }
        if self.lease.active_child().is_some() {
            return Err(Error::Busy);
        }
        Ok(())
    }
    pub fn state(&self) -> LeaseState {
        self.lease.state()
    }
    pub fn completed_prefix(&self) -> Offset {
        self.lease.completed_prefix()
    }
    pub fn retained_child_bytes(&self) -> usize {
        self.lease.retained_backing()
    }
    pub fn active_child(&self) -> Option<Child> {
        self.lease.active_child()
    }
    pub fn room(&self) -> usize {
        self.planner.room()
    }

    /// Only replenish input after the previous fragment's children have drained.
    pub fn feed(&mut self, current: Parent, bytes: &[u8], eof: bool) -> Result<(), Error> {
        self.check_open(current)?;
        if self.index < self.fragment.runs.len() {
            return Err(Error::Busy);
        }
        self.planner.feed(
            current.source_revision,
            current.profile_generation,
            bytes,
            eof,
        )?;
        Ok(())
    }

    fn run_bounds(fragment: &DocumentFragment, run: Run) -> Result<(usize, usize), Error> {
        let start = run
            .start
            .utf8
            .checked_sub(fragment.start.utf8)
            .ok_or(Error::InvalidFragment)?;
        let end = run
            .end
            .utf8
            .checked_sub(fragment.start.utf8)
            .ok_or(Error::InvalidFragment)?;
        if start >= end {
            return Err(Error::InvalidFragment);
        }
        Ok((start, end))
    }

    /// The returned text is borrowed from the existing fragment, never cloned.
    /// Return the same ready run until the original owner reserves it.
    pub fn next(&mut self, current: Parent, emit: impl FnMut(Span)) -> Result<Next<'_>, Error> {
        self.check(current)?;
        if self.lease.state() == LeaseState::Complete {
            return Ok(Next::Complete);
        }
        self.check_open(current)?;
        if self.index >= self.fragment.runs.len() {
            self.index = 0;
            match self.planner.next_fragment(
                current.source_revision,
                current.profile_generation,
                &mut self.fragment,
                emit,
            )? {
                Status::NeedInput => return Ok(Next::NeedInput),
                Status::Done => {
                    self.lease.finish_source(current, self.planner.offset())?;
                    return Ok(Next::Complete);
                }
                Status::Fragment => {}
            }
        }
        let run = self
            .fragment
            .runs
            .get(self.index)
            .copied()
            .ok_or(Error::InvalidFragment)?;
        let (start, end) = Self::run_bounds(&self.fragment, run)?;
        let text = self
            .fragment
            .text
            .get(start..end)
            .ok_or(Error::InvalidFragment)?;
        Ok(Next::Ready { run, text })
    }

    /// Re-derive the run and text internally: caller cannot substitute another
    /// equal-length string or arbitrary route. Credit is additional, excluding
    /// the fixed planner reservation; owner must charge the actual backing.
    pub fn reserve_ready(
        &mut self,
        current: Parent,
        charged_bytes: usize,
        remaining_owner_credit: usize,
    ) -> Result<Reservation<'a>, Error> {
        self.check_open(current)?;
        let run = self
            .fragment
            .runs
            .get(self.index)
            .copied()
            .ok_or(Error::NoReadyRun)?;
        let (start, end) = Self::run_bounds(&self.fragment, run)?;
        let text = self
            .fragment
            .text
            .get(start..end)
            .ok_or(Error::InvalidFragment)?;
        Ok(self
            .lease
            .reserve(current, run, text, charged_bytes, remaining_owner_credit)?)
    }
    pub fn reserved_text(&self, child: Child) -> Result<&str, Error> {
        self.check(child.parent)?;
        if self.lease.state() != LeaseState::Open || self.lease.active_child() != Some(child) {
            return Err(owner::Error::StaleChild.into());
        }
        let run = self
            .fragment
            .runs
            .get(self.index)
            .copied()
            .ok_or(Error::NoReadyRun)?;
        let (start, end) = Self::run_bounds(&self.fragment, run)?;
        self.fragment
            .text
            .get(start..end)
            .ok_or(Error::InvalidFragment)
    }
    /// Prepare exact registered marks on the reserved original run before
    /// native dispatch. The original owner must reserve sufficient presentation
    /// and native credit before invoking this method and check actual capacity.
    pub fn prepare_mapping(
        &self,
        current: Parent,
        child: Child,
        format: crate::marks::Format,
        edits: &[crate::marks::Edit<'_>],
        requests: &[crate::marks::MarkRequest],
    ) -> Result<crate::marks::PreparedMapping, crate::marks::MapError> {
        self.check(current)
            .map_err(|_| crate::marks::MapError::InvalidOwner)?;
        if !self.lease.can_prepare(child) {
            return Err(crate::marks::MapError::InvalidOwner);
        }
        let text = self
            .reserved_text(child)
            .map_err(|_| crate::marks::MapError::InvalidOwner)?;
        let prepared = crate::marks::PreparedMapping::prepare(
            crate::Sensitivity::Ordinary(text),
            child,
            format,
            edits,
            requests,
        )?;
        // Check the known presentation allocation within the child's charge.
        // The caller additionally charges actual native backing and copies.
        if prepared.backing_bytes().saturating_add(text.len()) > self.retained_child_bytes() {
            return Err(crate::marks::MapError::OutputTooLarge);
        }
        Ok(prepared)
    }
    pub fn confirm_voice(
        &mut self,
        current: Parent,
        child: Child,
        actual: VoiceReadback<'_>,
    ) -> Result<(), Error> {
        self.check(current)?;
        Ok(self.lease.confirm_voice(child, actual)?)
    }
    pub fn begin_submission(&mut self, current: Parent, child: Child) -> Result<(), Error> {
        self.check(current)?;
        Ok(self.lease.begin_submission(child)?)
    }
    pub fn bind_stream(&mut self, child: Child, stream: u64) -> Result<NativeChild, Error> {
        Ok(self.lease.bind_stream(child, stream)?)
    }
    pub fn uncertain_submission(&mut self, child: Child) -> Result<(), Error> {
        Ok(self.lease.uncertain_submission(child)?)
    }
    pub fn observe_mark(
        &self,
        current: Parent,
        native: NativeChild,
        tracker: &mut Tracker<'_>,
        callback: Callback,
    ) -> Result<Progress, MarkError> {
        if self.check(current).is_err() {
            return Err(MarkError::NotAdmitted);
        }
        self.lease.observe_mark(native, tracker, callback)
    }
    pub fn observe(
        &mut self,
        native: NativeChild,
        signal: Signal,
    ) -> Result<Option<ChildReceipt>, Error> {
        let receipt = self.lease.observe(native, signal)?;
        if receipt.is_some() {
            if self.lease.state() == LeaseState::Open {
                self.index = self.index.checked_add(1).ok_or(Error::InvalidFragment)?;
            } else {
                self.discard_source();
            }
        }
        Ok(receipt)
    }
    fn discard_source(&mut self) {
        self.planner.cancel();
        self.fragment.text.clear();
        self.fragment.runs.clear();
        self.index = 0;
    }
    pub fn cancel(&mut self, current: Parent) -> Result<(), Error> {
        self.check(current)?;
        self.lease.cancel(current)?;
        // The active child can still owe native backing. Reject new access to
        // source immediately, but keep fragment until exact retirement.
        self.planner.cancel();
        if self.lease.active_child().is_none() {
            self.discard_source();
        }
        Ok(())
    }
    pub fn release_unsubmitted(&mut self, child: Child) -> Result<ChildReceipt, Error> {
        let receipt = self.lease.release_unsubmitted(child)?;
        self.discard_source();
        Ok(receipt)
    }
    pub fn confirm_owned_process_terminated(
        &mut self,
        current: Parent,
        child: Child,
    ) -> Result<(), Error> {
        self.check(current)?;
        self.lease
            .confirm_owned_process_terminated(current, child)?;
        self.discard_source();
        Ok(())
    }
}
