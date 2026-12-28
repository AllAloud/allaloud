//! Portable serial child admission contract for the existing speech owner.
//! This is not a queue, scheduler, synthesizer, or authority to run native code.
//! A caller must retain/charge its backing and deliver real terminal and release
//! observations. No next language is admitted until the prior child drains.
use super::{Language, Offset, Profile, Run, Voice, MAX_FRAGMENT_BYTES};

pub const MAX_PARENT_BACKING: usize = 256 * 1024;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parent {
    pub session: u64,
    pub utterance: u64,
    pub source_revision: u64,
    pub profile_generation: u64,
    pub output_epoch: u64,
    pub manager_generation: u64,
}
impl Parent {
    fn valid(self) -> bool {
        self.session != 0
            && self.utterance != 0
            && self.source_revision != 0
            && self.profile_generation != 0
            && self.output_epoch != 0
            && self.manager_generation != 0
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Child {
    pub parent: Parent,
    pub ordinal: u32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeChild {
    pub child: Child,
    pub stream: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceReadback<'a> {
    pub provider: &'a str,
    pub opaque_id: &'a str,
    pub rate: i16,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reservation<'a> {
    pub child: Child,
    pub run: Run,
    pub voice: Voice<'a>,
    pub charged_bytes: usize,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Reserved,
    VoiceVerified,
    Dispatching,
    Submitted,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Terminal {
    Finished,
    Cancelled,
    Failed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    Started,
    Terminal(Terminal),
    BackingReleased,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeaseState {
    Open,
    Cancelling,
    Faulted,
    Complete,
    Retired,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidIdentity,
    StaleParent,
    StaleChild,
    NotOpen,
    ChildOutstanding,
    InvalidSource,
    VoiceUnavailable,
    ChargeExceeded,
    VoiceMismatch,
    WrongPhase,
    InvalidStream,
    DuplicateSignal,
    OffsetOverflow,
    SourceNotDrained,
    UncertainNativeEffect,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Active<'a> {
    res: Reservation<'a>,
    phase: Phase,
    stream: Option<u64>,
    started: bool,
    terminal: Option<Terminal>,
    released: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChildReceipt {
    pub native: Option<NativeChild>,
    pub started_callback: bool,
    pub terminal: Terminal,
    pub source_end: Offset,
    pub backing_released: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkError {
    NotAdmitted,
    WrongMapping,
    Rejected(crate::marks::Rejection),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub native: NativeChild,
    pub mark_id: u32,
    pub source: Offset,
}
/// Metadata-only coordinator: exactly one in-flight child, no text/PCM buffers
/// and no second audio owner. The original speech owner calls every method
/// and checks its real runtime gate immediately before every native action.
pub struct SerialLease<'a> {
    parent: Parent,
    profile: Profile<'a>,
    next: Offset,
    ordinal: u32,
    state: LeaseState,
    active: Option<Active<'a>>,
    backing_limit: usize,
    retained_backing: usize,
}
impl<'a> SerialLease<'a> {
    pub fn new(
        parent: Parent,
        profile: Profile<'a>,
        source_origin: Offset,
        backing_limit: usize,
    ) -> Result<Self, Error> {
        if !parent.valid()
            || profile.generation != parent.profile_generation
            || backing_limit == 0
            || backing_limit > MAX_PARENT_BACKING
        {
            return Err(Error::InvalidIdentity);
        }
        Ok(Self {
            parent,
            profile,
            next: source_origin,
            ordinal: 0,
            state: LeaseState::Open,
            active: None,
            backing_limit,
            retained_backing: 0,
        })
    }
    fn owner(&self, parent: Parent) -> Result<(), Error> {
        if parent == self.parent {
            Ok(())
        } else {
            Err(Error::StaleParent)
        }
    }
    fn child(&self, id: Child) -> Result<&Active<'a>, Error> {
        self.owner(id.parent)?;
        self.active
            .as_ref()
            .filter(|a| a.res.child == id)
            .ok_or(Error::StaleChild)
    }
    fn child_mut(&mut self, id: Child) -> Result<&mut Active<'a>, Error> {
        self.owner(id.parent)?;
        self.active
            .as_mut()
            .filter(|a| a.res.child == id)
            .ok_or(Error::StaleChild)
    }
    fn open(&self) -> Result<(), Error> {
        if self.state == LeaseState::Open {
            Ok(())
        } else {
            Err(Error::NotOpen)
        }
    }
    pub fn state(&self) -> LeaseState {
        self.state
    }
    /// Source position consumed through completed and drained children, NOT
    /// the user's cursor and NOT actual audible onset. Use registered marks
    /// for permitted cursor progress.
    pub fn completed_prefix(&self) -> Offset {
        self.next
    }
    pub fn retained_backing(&self) -> usize {
        self.retained_backing
    }
    pub fn can_prepare(&self, child: Child) -> bool {
        self.state == LeaseState::Open
            && self
                .child(child)
                .is_ok_and(|a| matches!(a.phase, Phase::Reserved | Phase::VoiceVerified))
    }
    pub fn active_child(&self) -> Option<Child> {
        self.active.as_ref().map(|a| a.res.child)
    }
    /// The source owner has already reserved backing in its existing credit
    /// ledger. This admission additionally enforces one bounded child. A
    /// nonlocal/missing voice must be reported, not silently skipped.
    pub fn reserve(
        &mut self,
        parent: Parent,
        run: Run,
        text: &str,
        charged_bytes: usize,
        available_owner_credit: usize,
    ) -> Result<Reservation<'a>, Error> {
        self.owner(parent)?;
        self.open()?;
        if self.active.is_some() {
            return Err(Error::ChildOutstanding);
        }
        if text.is_empty() || text.len() > MAX_FRAGMENT_BYTES || run.start != self.next {
            return Err(Error::InvalidSource);
        }
        let end = Offset {
            utf8: run
                .start
                .utf8
                .checked_add(text.len())
                .ok_or(Error::OffsetOverflow)?,
            scalar: run
                .start
                .scalar
                .checked_add(text.chars().count())
                .ok_or(Error::OffsetOverflow)?,
            utf16: run
                .start
                .utf16
                .checked_add(text.encode_utf16().count())
                .ok_or(Error::OffsetOverflow)?,
        };
        if end != run.end {
            return Err(Error::InvalidSource);
        }
        let lang = run.effective.ok_or(Error::VoiceUnavailable)?;
        if !self.profile.selectable(lang) {
            return Err(Error::VoiceUnavailable);
        }
        let voice = lang
            .index()
            .and_then(|i| self.profile.voices.get(i).copied().flatten())
            .ok_or(Error::VoiceUnavailable)?;
        if charged_bytes < text.len()
            || charged_bytes > available_owner_credit
            || charged_bytes > self.backing_limit
        {
            return Err(Error::ChargeExceeded);
        }
        let ordinal = self.ordinal.checked_add(1).ok_or(Error::OffsetOverflow)?;
        let res = Reservation {
            child: Child { parent, ordinal },
            run,
            voice,
            charged_bytes,
        };
        self.ordinal = ordinal;
        self.retained_backing = charged_bytes;
        self.active = Some(Active {
            res,
            phase: Phase::Reserved,
            stream: None,
            started: false,
            terminal: None,
            released: false,
        });
        Ok(res)
    }
    /// Must compare an ACTUAL provider token/rate readback while no other child
    /// owns playback; selection requests alone are insufficient.
    pub fn confirm_voice(&mut self, child: Child, actual: VoiceReadback<'_>) -> Result<(), Error> {
        self.open()?;
        let a = self.child_mut(child)?;
        if a.phase != Phase::Reserved {
            return Err(Error::WrongPhase);
        }
        let expected = a.res.voice;
        if actual.provider != expected.provider
            || actual.opaque_id != expected.opaque_id
            || actual.rate != expected.rate
        {
            self.state = LeaseState::Faulted;
            return Err(Error::VoiceMismatch);
        }
        a.phase = Phase::VoiceVerified;
        Ok(())
    }
    /// Reserve the transition immediately before invoking the native provider.
    /// Do not retry after entering this state if the native effect is uncertain.
    pub fn begin_submission(&mut self, child: Child) -> Result<(), Error> {
        self.open()?;
        let a = self.child_mut(child)?;
        if a.phase != Phase::VoiceVerified {
            return Err(Error::WrongPhase);
        }
        a.phase = Phase::Dispatching;
        Ok(())
    }
    pub fn bind_stream(&mut self, child: Child, stream: u64) -> Result<NativeChild, Error> {
        self.owner(child.parent)?;
        let a = self.child_mut(child)?;
        if a.phase != Phase::Dispatching {
            return Err(Error::WrongPhase);
        }
        if stream == 0 {
            return Err(Error::InvalidStream);
        }
        a.stream = Some(stream);
        a.phase = Phase::Submitted;
        Ok(NativeChild { child, stream })
    }
    /// Once submission begins, a failure with uncertain native effects is
    /// retained as a fault; no retry, no new child, no premature credit release.
    pub fn uncertain_submission(&mut self, child: Child) -> Result<(), Error> {
        let a = self.child(child)?;
        if a.phase != Phase::Dispatching {
            return Err(Error::WrongPhase);
        }
        self.state = LeaseState::Faulted;
        Ok(())
    }
    /// Native marks may not be forwarded until this exact child is submitted and
    /// started, and must still pass the registered-mark tracker for this stream.
    pub fn admits_mark(&self, native: NativeChild) -> bool {
        self.state == LeaseState::Open
            && self.child(native.child).is_ok_and(|a| {
                a.phase == Phase::Submitted
                    && a.stream == Some(native.stream)
                    && a.started
                    && a.terminal.is_none()
            })
    }
    /// Validate the complete parent+child identity, mapping span and verified
    /// registered mark before exposing an absolute original coordinate.
    pub fn observe_mark(
        &self,
        native: NativeChild,
        tracker: &mut crate::marks::Tracker<'_>,
        callback: crate::marks::Callback,
    ) -> Result<Progress, MarkError> {
        if !self.admits_mark(native) {
            return Err(MarkError::NotAdmitted);
        }
        let active = self
            .child(native.child)
            .map_err(|_| MarkError::NotAdmitted)?;
        let p = native.child.parent;
        let expected = crate::marks::Owner {
            session: p.session,
            utterance: p.utterance,
            output_epoch: p.output_epoch,
            source_revision: p.source_revision,
            profile_generation: p.profile_generation,
            manager_generation: p.manager_generation,
            child_stream: native.stream,
            child_ordinal: native.child.ordinal,
        };
        let run = active.res.run;
        if tracker.owner() != expected || tracker.source_bytes() != run.end.utf8 - run.start.utf8 {
            return Err(MarkError::WrongMapping);
        }
        let mark = tracker
            .observe(expected, callback)
            .map_err(MarkError::Rejected)?;
        let source = Offset {
            utf8: run
                .start
                .utf8
                .checked_add(mark.source.utf8)
                .ok_or(MarkError::WrongMapping)?,
            scalar: run
                .start
                .scalar
                .checked_add(mark.source.scalar)
                .ok_or(MarkError::WrongMapping)?,
            utf16: run
                .start
                .utf16
                .checked_add(mark.source.utf16)
                .ok_or(MarkError::WrongMapping)?,
        };
        if source.utf8 > run.end.utf8
            || source.scalar > run.end.scalar
            || source.utf16 > run.end.utf16
        {
            return Err(MarkError::WrongMapping);
        }
        Ok(Progress {
            native,
            mark_id: mark.id,
            source,
        })
    }
    /// Cancel immediately blocks later child admission and callbacks for marks.
    /// Native backing remains charged until retirement is independently proven.
    pub fn cancel(&mut self, parent: Parent) -> Result<(), Error> {
        self.owner(parent)?;
        if self.state == LeaseState::Complete || self.state == LeaseState::Retired {
            return Err(Error::NotOpen);
        }
        if self.state != LeaseState::Faulted {
            self.state = LeaseState::Cancelling;
        }
        if self.active.is_none() && self.state == LeaseState::Cancelling {
            self.state = LeaseState::Retired;
        }
        Ok(())
    }
    pub fn observe(
        &mut self,
        native: NativeChild,
        signal: Signal,
    ) -> Result<Option<ChildReceipt>, Error> {
        let state = self.state;
        let a = self.child_mut(native.child)?;
        if a.phase != Phase::Submitted || a.stream != Some(native.stream) {
            return Err(Error::StaleChild);
        }
        match signal {
            Signal::Started => {
                if state != LeaseState::Open || a.started || a.terminal.is_some() {
                    return Err(Error::DuplicateSignal);
                }
                a.started = true;
            }
            Signal::Terminal(t) => {
                if a.terminal.is_some() {
                    return Err(Error::DuplicateSignal);
                }
                a.terminal = Some(t);
            }
            Signal::BackingReleased => {
                if a.released {
                    return Err(Error::DuplicateSignal);
                }
                a.released = true;
            }
        }
        let (Some(terminal), true) = (a.terminal, a.released) else {
            return Ok(None);
        };
        let receipt = ChildReceipt {
            native: Some(native),
            started_callback: a.started,
            terminal,
            source_end: a.res.run.end,
            backing_released: true,
        };
        self.active = None;
        self.retained_backing = 0;
        if state == LeaseState::Open && terminal == Terminal::Finished && receipt.started_callback {
            self.next = receipt.source_end;
        } else {
            self.state = if state == LeaseState::Faulted
                || terminal == Terminal::Failed
                || (terminal == Terminal::Finished && !receipt.started_callback)
            {
                LeaseState::Faulted
            } else {
                LeaseState::Retired
            };
        }
        Ok(Some(receipt))
    }
    /// Explicit backing release for a never-submitted child. Not legal after
    /// native submission could have started.
    pub fn release_unsubmitted(&mut self, child: Child) -> Result<ChildReceipt, Error> {
        let a = self.child(child)?;
        if !matches!(a.phase, Phase::Reserved | Phase::VoiceVerified) {
            return Err(Error::UncertainNativeEffect);
        }
        if !matches!(self.state, LeaseState::Cancelling | LeaseState::Faulted) {
            return Err(Error::NotOpen);
        }
        let receipt = ChildReceipt {
            native: None,
            started_callback: false,
            terminal: if self.state == LeaseState::Faulted {
                Terminal::Failed
            } else {
                Terminal::Cancelled
            },
            source_end: self.next,
            backing_released: true,
        };
        self.active = None;
        self.retained_backing = 0;
        if self.state == LeaseState::Cancelling {
            self.state = LeaseState::Retired;
        }
        Ok(receipt)
    }
    /// Caller must establish exact owned process termination independently.
    /// This is deliberately a separate recovery boundary, not a timeout
    /// mistaken for release. Faults remain faults; no old child can resume.
    pub fn confirm_owned_process_terminated(
        &mut self,
        parent: Parent,
        child: Child,
    ) -> Result<(), Error> {
        self.owner(parent)?;
        self.child(child)?;
        if !matches!(self.state, LeaseState::Cancelling | LeaseState::Faulted) {
            return Err(Error::NotOpen);
        }
        self.active = None;
        self.retained_backing = 0;
        if self.state == LeaseState::Cancelling {
            self.state = LeaseState::Retired;
        }
        Ok(())
    }
    /// Source EOF is not child END. Parent success requires every child fully
    /// drained and the exact final original position.
    pub fn finish_source(&mut self, parent: Parent, end: Offset) -> Result<(), Error> {
        self.owner(parent)?;
        self.open()?;
        if self.active.is_some() || end != self.next {
            return Err(Error::SourceNotDrained);
        }
        self.state = LeaseState::Complete;
        Ok(())
    }
}
/// Map supported language to exact immutable local voice (for native adapters).
pub fn local_voice(profile: Profile<'_>, lang: Language) -> Option<Voice<'_>> {
    if !profile.selectable(lang) {
        return None;
    }
    lang.index()
        .and_then(|i| profile.voices.get(i).copied().flatten())
}
