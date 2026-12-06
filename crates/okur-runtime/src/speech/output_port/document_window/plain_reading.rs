//! One original nonresident closed plain line. The existing W3 reader
//! owns input pins, the existing W2 worker owns bounded render scratch,
//! and the existing ledger owns each native output. The original
//! binding advances sequentially only after genuine terminal completion,
//! using W3's exact global mapping. No guessed or second cursor.
use super::*;
use crate::events::document_publication::{
    DocumentCredit, DocumentPlainFieldBuilder, PendingPlainRefetch, PlainGlobalUnit,
    PlainLogicalUnit, PlainPieceDescriptor, PlainRefetchCredit, PlainRefetchObservation,
    PlainRefetchRequest, PlainUnitExtent, PlainUnitInput, PlainUnitOpen, PlainUnitReader,
    PublishedPlainEndReceipt,
};
use okur_core::pronounce::WholeUnitBarrier;
use okur_core::semantic_contract::DocumentPageAllowance;

#[allow(clippy::large_enum_variant)]
pub enum PlainReadingOpen<'a> {
    Ready(BoundPlainUnitReading<'a>),
    Demand(PlainPieceDescriptor),
    Unknown,
}

// Preserve the original fixed W3 descriptor without a new allocation.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlainReadingStep {
    Working,
    Demand(PlainPieceDescriptor),
    Unknown {
        offset: u64,
    },
    Published(OutputTag),
    AwaitingTerminal,
    /// Genuine completion of this exact closed unit. Not a document
    /// end, nor a global VirtualCursor coordinate.
    Completed(PlainUnitExtent),
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Phase {
    Preflight,
    Rewind,
    Rendering,
    Complete,
    Failed,
}

struct PreparedPlainFragment {
    binding: PlainFragmentBinding,
    policy: AdmissionPolicy,
    profile: NativePronunciation,
    stage_limit: usize,
    generation: Weak<AtomicU64>,
    rendered: Option<Box<str>>,
    permit: RenderPermit,
}

#[derive(Clone, Copy)]
struct PendingPlainFragment {
    binding: PlainFragmentBinding,
    tag: OutputTag,
}

// Optional reuse owns the same already charged W3 acquisition,
// never a copied reply or another worker. Retain only across adjacent
// original input demands in this active unit and traversal.
struct RetainedPlainFragment {
    credit: PlainRefetchCredit,
    observation: PlainRefetchObservation,
}

pub struct BoundPlainUnitReading<'a> {
    owner: &'a mut BoundDocumentReading,
    session: &'a ReadingSession,
    reader: PlainUnitReader,
    route: Route,
    manager_revision: u64,
    stage_limit: usize,
    barrier: Option<WholeUnitBarrier>,
    phase: Phase,
    scan: u64,
    completed: u64,
    completed_global: Option<PlainGlobalUnit>,
    audible_count: u64,
    audible_seen: u64,
    next_mark: u64,
    pending: Option<PendingPlainFragment>,
    retained_fragment: Option<RetainedPlainFragment>,
    // These allocations live only inside the one existing render
    // reservation. Destroy them before the worker/permit on Drop.
    source: String,
    selected: Option<Box<str>>,
    prepared: Option<PreparedPlainFragment>,
    worker: Option<DetachedRender>,
}

// One fixed original sequential producer checkpoint, not another
// semantic cursor or output queue. The exclusive per-unit borrow is
// released only after final terminal or original session retirement.
pub(super) struct PlainContinuation {
    next_line: u64,
    route: Route,
    manager_revision: u64,
    stage_limit: usize,
    last_completed: Option<(OutputTag, PlainGlobalUnit)>,
}

impl BoundDocumentReading {
    fn check_plain_line(&self, line: u64) -> Result<(), ErrorCode> {
        if self.next_line.is_some()
            || self.pending.is_some()
            || self.whole.is_some()
            || (self.has_progress && self.plain_continuation.is_none())
        {
            return Err(ErrorCode::Unsupported);
        }
        if self
            .plain_continuation
            .as_ref()
            .is_some_and(|plain| plain.next_line != line)
        {
            return Err(ErrorCode::Stale);
        }
        Ok(())
    }

    /// The sole original nonresident producer can open its starting
    /// closed line, then only the exact sequential next line after
    /// terminal completion. No transport-fragment speech or second
    /// resident cursor. Ordinary resident start-mark semantics are
    /// unchanged. Stage-fit plain lines render whole in one utterance.
    #[allow(clippy::too_many_arguments)]
    pub fn open_plain_line<'a>(
        &'a mut self,
        port: &OutputPort,
        session: &'a ReadingSession,
        transaction: &DocumentTransaction,
        builder: &DocumentPlainFieldBuilder,
        line: u64,
        manager: &TtsManager,
        route: Route,
        stage_limit: usize,
    ) -> Result<PlainReadingOpen<'a>, ErrorCode> {
        self.check(port, session, transaction)?;
        self.check_plain_line(line)?;
        let prep = manager.fenced_preparation(route, true, stage_limit)?;
        if stage_limit > MAX_UTTERANCE_BYTES {
            return Err(ErrorCode::InvalidBudget);
        }
        if self.plain_continuation.as_ref().is_some_and(|plain| {
            plain.route != route
                || plain.manager_revision != prep.profile.manager_revision
                || plain.stage_limit != stage_limit
        }) {
            return Err(ErrorCode::Stale);
        }
        let reader = match self
            .binding
            .open_plain_unit(
                &port.0.admission,
                transaction,
                builder,
                PlainLogicalUnit::Line(line),
            )
            .map_err(rejection)?
        {
            PlainUnitOpen::Ready(reader) => reader,
            PlainUnitOpen::Demand(desc) => return Ok(PlainReadingOpen::Demand(desc)),
            PlainUnitOpen::Unknown => return Ok(PlainReadingOpen::Unknown),
        };
        let extent = reader.extent();
        let barrier = if extent.end.saturating_sub(extent.start) > stage_limit as u64 {
            Some(WholeUnitBarrier::new(
                prep.profile.processing,
                prep.dictionary,
                stage_limit,
            )?)
        } else {
            None
        };
        self.check(port, session, transaction)?;
        if self.plain_continuation.is_none() {
            self.plain_continuation = Some(PlainContinuation {
                next_line: line,
                route,
                manager_revision: prep.profile.manager_revision,
                stage_limit,
                last_completed: None,
            });
        }
        let next_mark = self.next_mark;
        Ok(PlainReadingOpen::Ready(BoundPlainUnitReading {
            owner: self,
            session,
            reader,
            route,
            manager_revision: prep.profile.manager_revision,
            stage_limit,
            barrier,
            phase: if barrier.is_some() {
                Phase::Preflight
            } else {
                Phase::Rendering
            },
            scan: extent.start,
            completed: extent.start,
            completed_global: None,
            audible_count: u64::from(barrier.is_none()),
            audible_seen: 0,
            next_mark,
            pending: None,
            retained_fragment: None,
            source: String::new(),
            selected: None,
            prepared: None,
            worker: None,
        }))
    }

    /// Observe the last exact completed plain unit after its exclusive
    /// input owner has drained. This is terminal evidence for the host's
    /// existing reducer, not a separately mutable cursor.
    pub fn completed_plain_unit(
        &self,
        port: &OutputPort,
        session: &ReadingSession,
        transaction: &DocumentTransaction,
        tag: OutputTag,
    ) -> Result<Option<PlainGlobalUnit>, ErrorCode> {
        self.check(port, session, transaction)?;
        Ok(self
            .plain_continuation
            .as_ref()
            .and_then(|plain| plain.last_completed)
            .filter(|(original, _)| *original == tag)
            .map(|(_, global)| global))
    }

    /// Only an original independently verified provider end plus
    /// sequential actual completed progress can establish end.
    pub fn at_verified_plain_end(
        &self,
        port: &OutputPort,
        session: &ReadingSession,
        transaction: &DocumentTransaction,
        end: &PublishedPlainEndReceipt,
    ) -> Result<bool, ErrorCode> {
        self.check(port, session, transaction)?;
        end.validate(transaction).map_err(rejection)?;
        let lines = end.coverage().progress().lines;
        let finished = self.plain_continuation.as_ref().is_some_and(|plain| {
            plain.next_line == lines
                && plain
                    .last_completed
                    .is_some_and(|(_, unit)| unit.line.checked_add(1) == Some(lines))
        });
        self.check(port, session, transaction)?;
        Ok(finished)
    }
}

// Same original fixed descriptor, not a heap-backed demand queue.
#[allow(clippy::large_enum_variant)]
enum InputStep {
    Working,
    Candidate,
    Demand(PlainPieceDescriptor),
    Unknown(u64),
    Exhausted,
}

impl BoundPlainUnitReading<'_> {
    pub fn extent(&self) -> PlainUnitExtent {
        self.reader.extent()
    }

    /// Actual native terminal checkpoint, not input traversal position.
    pub fn completed_through(&self) -> u64 {
        self.completed
    }

    /// Exact original global unit only after the final genuine native
    /// completion. Never infer coordinates from transport progress.
    pub fn completed_global_unit(
        &self,
        port: &OutputPort,
        transaction: &DocumentTransaction,
    ) -> Result<Option<PlainGlobalUnit>, ErrorCode> {
        self.owner.check(port, self.session, transaction)?;
        Ok(self.completed_global)
    }

    fn fail(&mut self) {
        self.phase = Phase::Failed;
        self.owner.revocation.cancel();
        drop(self.retained_fragment.take());
        drop(std::mem::take(&mut self.source));
        drop(self.selected.take());
        drop(self.prepared.take());
        drop(self.worker.take());
    }

    fn check_profile(
        &self,
        port: &OutputPort,
        transaction: &DocumentTransaction,
        manager: &TtsManager,
    ) -> Result<(), ErrorCode> {
        self.owner.check(port, self.session, transaction)?;
        let prep = manager.fenced_preparation(self.route, true, self.stage_limit)?;
        if prep.profile.manager_revision != self.manager_revision {
            return Err(ErrorCode::Stale);
        }
        self.reader.validate(transaction).map_err(rejection)
    }

    fn reserve_worker(&mut self, port: &OutputPort, manager: &TtsManager) -> Result<(), ErrorCode> {
        if self.worker.is_some() {
            return Ok(());
        }
        let prep = manager.fenced_preparation(self.route, true, self.stage_limit)?;
        let marks = [SpeechMark {
            id: self.next_mark,
            byte_offset: 0,
        }];
        let worker = port.reserve_detached_bytes(
            &self.session.origin,
            Priority::Reading,
            self.stage_limit,
            &marks,
            prep,
            &manager.dictionary,
            &manager.manager_revision,
            AdmissionPolicy {
                document_window: true,
                completion_bound: true,
                ..AdmissionPolicy::default()
            },
        )?;
        self.worker = Some(worker);
        self.source
            .try_reserve_exact(self.stage_limit)
            .map_err(|_| ErrorCode::InvalidBudget)?;
        if self.source.capacity() > self.stage_limit {
            return Err(ErrorCode::InvalidBudget);
        }
        Ok(())
    }

    // Work on at most one input slice per step. The W3 reader retains
    // its exact pending pin until whole-slice consumption wins. Our
    // intra-slice offset is fixed metadata; Busy never duplicates bytes.
    // A cut depends on actual left AND right source bytes, including
    // when they lie in different transport pieces.
    fn fill(
        &mut self,
        port: &OutputPort,
        transaction: &DocumentTransaction,
        builder: &DocumentPlainFieldBuilder,
    ) -> Result<InputStep, ErrorCode> {
        let (start, end) = match self
            .owner
            .binding
            .plain_input(&port.0.admission, transaction, builder, &mut self.reader)
            .map_err(rejection)?
        {
            PlainUnitInput::Demand(desc) => return Ok(InputStep::Demand(desc)),
            PlainUnitInput::Unknown { offset } => return Ok(InputStep::Unknown(offset)),
            PlainUnitInput::Exhausted => {
                if self.scan != self.extent().end {
                    return Err(ErrorCode::Stale);
                }
                return Ok(if self.source.is_empty() {
                    InputStep::Exhausted
                } else {
                    InputStep::Candidate
                });
            }
            PlainUnitInput::Slice { text, start, end } => {
                // A resident piece other than the last recovered piece
                // breaks adjacency. The next demand must use a fresh
                // original query, never this unrelated retained reply.
                if self
                    .retained_fragment
                    .as_ref()
                    .is_some_and(|raw| raw.credit.request().descriptor().utf8_start != start)
                {
                    drop(self.retained_fragment.take());
                }
                let relative = self
                    .scan
                    .checked_sub(start)
                    .and_then(|n| usize::try_from(n).ok())
                    .ok_or(ErrorCode::InvalidBoundary)?;
                let tail = text.get(relative..).ok_or(ErrorCode::InvalidBoundary)?;
                for ch in tail.chars() {
                    let right = ch.is_ascii().then_some(ch as u8);
                    if self.barrier.is_some_and(|barrier| {
                        self.source.len() >= barrier.preferred_bytes()
                            && self.source.ends_with(' ')
                            && barrier.permits_space(self.source.bytes().rev().nth(1), right)
                    }) {
                        return Ok(InputStep::Candidate);
                    }
                    self.scan = self
                        .scan
                        .checked_add(ch.len_utf8() as u64)
                        .ok_or(ErrorCode::InvalidBoundary)?;
                    // Leading literal spaces are nonspoken and no
                    // admitted dictionary rule consumes an edge space.
                    if self.barrier.is_some() && self.source.is_empty() && ch == ' ' {
                        continue;
                    }
                    if self
                        .source
                        .len()
                        .checked_add(ch.len_utf8())
                        .is_none_or(|n| n > self.stage_limit)
                    {
                        return Err(ErrorCode::InvalidBudget);
                    }
                    self.source.push(ch);
                }
                (start, end)
            }
        };
        if self.scan != end {
            return Err(ErrorCode::InvalidBoundary);
        }
        self.owner
            .binding
            .consume_plain_input(&port.0.admission, transaction, &mut self.reader, start, end)
            .map_err(rejection)?;
        Ok(InputStep::Working)
    }

    fn render_candidate(&mut self) -> Result<Option<Box<str>>, ErrorCode> {
        let worker = self.worker.as_ref().ok_or(ErrorCode::Fault)?;
        let result = OutputPort::render_pronounced(
            &[&self.source],
            NativePreparation {
                profile: worker.profile,
                dictionary: &worker.dictionary,
                stage_limit: worker.stage_limit,
            },
        );
        self.source.clear();
        match result {
            Ok(text) => Ok(Some(text)),
            Err(ErrorCode::Partial) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn freeze_fragment(&mut self, to: u64) -> Result<(), ErrorCode> {
        // No native document acquisition owner is retained while
        // an audible output is published or awaiting its terminal.
        drop(self.retained_fragment.take());
        let binding = PlainFragmentBinding {
            extent: self.extent(),
            from: self.completed,
            to,
            mark: self.next_mark,
        };
        if binding.from >= binding.to || binding.to > binding.extent.end {
            return Err(ErrorCode::InvalidBoundary);
        }
        let rendered = self.selected.take().ok_or(ErrorCode::Fault)?;
        drop(std::mem::take(&mut self.source));
        let DetachedRender {
            mut policy,
            profile,
            stage_limit,
            generation,
            dictionary,
            permit,
        } = self.worker.take().ok_or(ErrorCode::Fault)?;
        drop(dictionary);
        policy.plain_fragment = Some(binding);
        self.prepared = Some(PreparedPlainFragment {
            binding,
            policy,
            profile,
            stage_limit,
            generation,
            rendered: Some(rendered),
            permit,
        });
        Ok(())
    }

    fn publish_retained(&mut self, port: &OutputPort) -> Result<PlainReadingStep, ErrorCode> {
        let prepared = self.prepared.as_mut().ok_or(ErrorCode::Fault)?;
        let binding = prepared.binding;
        let next = self.next_mark.checked_add(1).ok_or(ErrorCode::Fault)?;
        let marks = [SpeechMark {
            id: binding.mark,
            byte_offset: 0,
        }];
        let ledger = port.ledger()?;
        let tag = port.finish_payload_retained(
            ledger,
            &self.session.origin,
            Priority::Reading,
            prepared.stage_limit,
            &marks,
            prepared.policy,
            Some(&prepared.permit),
            &mut prepared.rendered,
            Some((&prepared.generation, prepared.profile.manager_revision)),
            || {},
        )?;
        self.prepared = None;
        if let Some(plain) = self.owner.plain_continuation.as_mut() {
            plain.last_completed = None;
        }
        self.pending = Some(PendingPlainFragment { binding, tag });
        self.next_mark = next;
        Ok(PlainReadingStep::Published(tag))
    }

    /// Preflight every actual logical candidate, rewind the original
    /// reader once, then publish audible candidates using the existing
    /// scheduler. Busy retains the current bounded preparation, even at
    /// final publication. Demand/Unknown do not synthesize or advance
    /// input. No native operation happens here.
    pub fn advance(
        &mut self,
        port: &OutputPort,
        transaction: &DocumentTransaction,
        builder: &DocumentPlainFieldBuilder,
        manager: &TtsManager,
    ) -> Result<PlainReadingStep, ErrorCode> {
        let result = self.advance_inner(port, transaction, builder, manager);
        if result
            .as_ref()
            .is_err_and(|error| *error != ErrorCode::Busy)
        {
            self.fail();
        }
        result
    }

    fn advance_inner(
        &mut self,
        port: &OutputPort,
        transaction: &DocumentTransaction,
        builder: &DocumentPlainFieldBuilder,
        manager: &TtsManager,
    ) -> Result<PlainReadingStep, ErrorCode> {
        self.check_profile(port, transaction, manager)?;
        if self.phase == Phase::Complete {
            return Ok(PlainReadingStep::Completed(self.extent()));
        }
        if self.phase == Phase::Failed {
            return Err(ErrorCode::Stale);
        }
        if self.pending.is_some() {
            return Ok(PlainReadingStep::AwaitingTerminal);
        }
        if self.prepared.is_some() {
            return self.publish_retained(port);
        }
        self.reserve_worker(port, manager)?;
        if self.phase == Phase::Rewind {
            drop(self.retained_fragment.take());
            self.owner
                .binding
                .rewind_plain_unit(&port.0.admission, transaction, &mut self.reader)
                .map_err(rejection)?;
            self.scan = self.extent().start;
            self.phase = Phase::Rendering;
            return Ok(PlainReadingStep::Working);
        }
        match self.fill(port, transaction, builder)? {
            InputStep::Working => Ok(PlainReadingStep::Working),
            InputStep::Demand(desc) => Ok(PlainReadingStep::Demand(desc)),
            InputStep::Unknown(offset) => {
                drop(self.retained_fragment.take());
                Ok(PlainReadingStep::Unknown { offset })
            }
            InputStep::Candidate => {
                // Input consumption is not a new authorization.
                self.owner.check(port, self.session, transaction)?;
                let rendered = self.render_candidate()?;
                if self.phase == Phase::Preflight {
                    if rendered.is_some() {
                        self.audible_count =
                            self.audible_count.checked_add(1).ok_or(ErrorCode::Fault)?;
                    }
                } else if let Some(text) = rendered {
                    if self.selected.is_some() {
                        return Err(ErrorCode::Stale);
                    }
                    self.audible_seen = self.audible_seen.checked_add(1).ok_or(ErrorCode::Fault)?;
                    if self.audible_seen > self.audible_count {
                        return Err(ErrorCode::Stale);
                    }
                    self.selected = Some(text);
                    if self.audible_seen < self.audible_count {
                        self.freeze_fragment(self.scan)?;
                        return Ok(PlainReadingStep::Working);
                    }
                    // Last audible fragment remains charged while the
                    // exact silent suffix is consumed. No fake terminal.
                }
                Ok(PlainReadingStep::Working)
            }
            InputStep::Exhausted => {
                drop(self.retained_fragment.take());
                if self.phase == Phase::Preflight {
                    if self.audible_count == 0 {
                        return Err(ErrorCode::Partial);
                    }
                    self.phase = Phase::Rewind;
                    Ok(PlainReadingStep::Working)
                } else {
                    if self.barrier.is_none() && self.audible_seen == 0 {
                        return Err(ErrorCode::Partial);
                    }
                    if self.audible_seen != self.audible_count || self.selected.is_none() {
                        return Err(ErrorCode::Stale);
                    }
                    self.freeze_fragment(self.extent().end)?;
                    Ok(PlainReadingStep::Working)
                }
            }
        }
    }
}

/// Exclusive attachment of the existing W3 recovery owners to the
/// exact active W2 reader. No independent cache, query queue or
/// document authority. A native owner must validate its own provider
/// observation and keep actual acquisition within the borrowed reply.
#[must_use = "retain the original acquisition until installation or explicit retirement"]
pub struct FencedPlainRefetch<'a, 'session> {
    owner: &'a mut BoundDocumentReading,
    session: &'session ReadingSession,
    port: &'a OutputPort,
    transaction: &'a DocumentTransaction,
    builder: &'a mut DocumentPlainFieldBuilder,
    request: PlainRefetchRequest,
    credit: Option<PlainRefetchCredit>,
    pending: Option<PendingPlainRefetch>,
    observation: Option<PlainRefetchObservation>,
    acquisition_started: bool,
    reported_len: Option<usize>,
    installed: bool,
    validated: bool,
    reuse_slot: Option<&'a mut Option<RetainedPlainFragment>>,
    reused: bool,
}

impl BoundDocumentReading {
    /// Recover the original missing logical line closure before opening
    /// a unit. This is the same single-use recovery owner used for
    /// interior input, not a new source query or output authority.
    #[allow(clippy::too_many_arguments)]
    pub fn reserve_plain_line_refetch<'a, 'session>(
        &'a mut self,
        port: &'a OutputPort,
        session: &'session ReadingSession,
        transaction: &'a DocumentTransaction,
        builder: &'a mut DocumentPlainFieldBuilder,
        line: u64,
        descriptor: PlainPieceDescriptor,
        allowance: DocumentPageAllowance,
        scratch_bytes: usize,
    ) -> Result<FencedPlainRefetch<'a, 'session>, ErrorCode> {
        self.check(port, session, transaction)?;
        self.check_plain_line(line)?;
        if !matches!(self.binding.open_plain_unit(&port.0.admission, transaction,
            builder, PlainLogicalUnit::Line(line)).map_err(rejection)?,
            PlainUnitOpen::Demand(expected) if expected == descriptor)
        {
            return Err(ErrorCode::Stale);
        }
        FencedPlainRefetch::reserve(
            self,
            session,
            port,
            transaction,
            builder,
            descriptor,
            allowance,
            scratch_bytes,
            None,
        )
    }
}

impl<'session> BoundPlainUnitReading<'session> {
    /// Reserve recovery only for the exact original missing input,
    /// never for Unknown, arbitrary descriptor or a renewed origin.
    pub fn reserve_refetch<'a>(
        &'a mut self,
        port: &'a OutputPort,
        transaction: &'a DocumentTransaction,
        builder: &'a mut DocumentPlainFieldBuilder,
        descriptor: PlainPieceDescriptor,
        allowance: DocumentPageAllowance,
        scratch_bytes: usize,
    ) -> Result<FencedPlainRefetch<'a, 'session>, ErrorCode> {
        self.reserve_refetch_impl(
            port,
            transaction,
            builder,
            descriptor,
            allowance,
            scratch_bytes,
            false,
        )
    }

    /// Opt in to W3's adjacent exact-source replay optimization. A
    /// reused request never permits native_destination or a new reply.
    /// Finish/install it using the original frozen observation; Busy
    /// preserves the same W3 owner. At a traversal/output boundary or
    /// a different source record the original charge is released.
    pub fn reserve_refetch_reusing_fragment<'a>(
        &'a mut self,
        port: &'a OutputPort,
        transaction: &'a DocumentTransaction,
        builder: &'a mut DocumentPlainFieldBuilder,
        descriptor: PlainPieceDescriptor,
        allowance: DocumentPageAllowance,
        scratch_bytes: usize,
    ) -> Result<FencedPlainRefetch<'a, 'session>, ErrorCode> {
        self.reserve_refetch_impl(
            port,
            transaction,
            builder,
            descriptor,
            allowance,
            scratch_bytes,
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn reserve_refetch_impl<'a>(
        &'a mut self,
        port: &'a OutputPort,
        transaction: &'a DocumentTransaction,
        builder: &'a mut DocumentPlainFieldBuilder,
        descriptor: PlainPieceDescriptor,
        allowance: DocumentPageAllowance,
        scratch_bytes: usize,
        reuse: bool,
    ) -> Result<FencedPlainRefetch<'a, 'session>, ErrorCode> {
        self.owner.check(port, self.session, transaction)?;
        if !matches!(self.phase, Phase::Preflight | Phase::Rendering)
            || self.pending.is_some()
            || self.prepared.is_some()
        {
            return Err(ErrorCode::Unsupported);
        }
        if !matches!(self.owner.binding.plain_input(
            &port.0.admission, transaction, builder, &mut self.reader,
        ).map_err(rejection)?, PlainUnitInput::Demand(expected) if expected == descriptor)
        {
            return Err(ErrorCode::Stale);
        }
        let reuse_slot = if reuse {
            Some(&mut self.retained_fragment)
        } else {
            drop(self.retained_fragment.take());
            None
        };
        FencedPlainRefetch::reserve(
            self.owner,
            self.session,
            port,
            transaction,
            builder,
            descriptor,
            allowance,
            scratch_bytes,
            reuse_slot,
        )
    }
}

impl<'a, 'session> FencedPlainRefetch<'a, 'session> {
    #[allow(clippy::too_many_arguments)]
    fn reserve(
        owner: &'a mut BoundDocumentReading,
        session: &'session ReadingSession,
        port: &'a OutputPort,
        transaction: &'a DocumentTransaction,
        builder: &'a mut DocumentPlainFieldBuilder,
        descriptor: PlainPieceDescriptor,
        allowance: DocumentPageAllowance,
        scratch_bytes: usize,
        mut reuse_slot: Option<&'a mut Option<RetainedPlainFragment>>,
    ) -> Result<Self, ErrorCode> {
        owner.check(port, session, transaction)?;
        let mut reused = None;
        if let Some(slot) = reuse_slot.as_deref_mut() {
            if let Some(raw) = slot.as_mut() {
                match builder.reuse_plain_fragment(transaction, &mut raw.credit, descriptor) {
                    Ok(()) => reused = slot.take(),
                    Err(Rejection::Unsupported) => drop(slot.take()),
                    Err(error) => return Err(rejection(error)),
                }
            }
        }
        let (credit, observation) = match reused {
            Some(raw) => (raw.credit, Some(raw.observation)),
            None => (
                builder
                    .reserve_plain_refetch(transaction, descriptor, allowance, scratch_bytes)
                    .map_err(rejection)?,
                None,
            ),
        };
        let request = credit.request();
        let reused = observation.is_some();
        Ok(Self {
            owner,
            session,
            port,
            transaction,
            builder,
            request,
            credit: Some(credit),
            pending: None,
            observation,
            acquisition_started: reused,
            reported_len: reused.then_some(request.fragment().utf8_bytes),
            installed: false,
            validated: false,
            reuse_slot,
            reused,
        })
    }
}

impl FencedPlainRefetch<'_, '_> {
    pub fn request(&self) -> PlainRefetchRequest {
        self.request
    }

    /// True only when the original W3 reply was retargeted to the
    /// exact adjacent descriptor. No native query or new reply length
    /// is permitted. Call finish/install on this same owner.
    pub fn reuses_original_fragment(&self) -> bool {
        self.reused
    }

    fn check(&self) -> Result<(), ErrorCode> {
        self.owner.check(self.port, self.session, self.transaction)
    }

    /// Advisory original authority check immediately before the
    /// actual native provider call; no output ledger held across it.
    /// The native owner independently supplies before/after evidence.
    pub fn native_destination(&mut self) -> Result<(&DocumentCredit, &mut [u8]), ErrorCode> {
        if self.acquisition_started
            || self.reported_len.is_some()
            || self.pending.is_some()
            || self.installed
        {
            return Err(ErrorCode::Stale);
        }
        self.check()?;
        let destination = self
            .credit
            .as_mut()
            .ok_or(ErrorCode::Stale)?
            .native_destination()
            .map_err(rejection)?;
        self.acquisition_started = true;
        Ok(destination)
    }

    /// Even contention in the reading fence must not reopen a
    /// destination after the original native owner reports its reply.
    pub fn set_reply_len(&mut self, initialized: usize) -> Result<(), ErrorCode> {
        if self.reused
            || !self.acquisition_started
            || self
                .reported_len
                .is_some_and(|original| original != initialized)
        {
            return Err(ErrorCode::Stale);
        }
        self.reported_len = Some(initialized);
        self.check()?;
        self.credit
            .as_mut()
            .ok_or(ErrorCode::Stale)?
            .set_reply_len(initialized)
            .map_err(rejection)
    }

    pub fn prepare(&mut self, observation: &PlainRefetchObservation) -> Result<(), ErrorCode> {
        if self.reported_len.is_none() || self.pending.is_some() || self.installed {
            return Err(ErrorCode::Stale);
        }
        if self
            .observation
            .is_some_and(|original| original != *observation)
        {
            return Err(ErrorCode::Stale);
        }
        self.observation = Some(*observation);
        self.check()?;
        self.credit
            .as_mut()
            .ok_or(ErrorCode::Stale)?
            .prepare(observation)
            .map_err(rejection)
    }

    /// Seal the existing retained W3 reply. Busy preserves the same
    /// credit or immutable prepared piece; no acquisition retry.
    pub fn finish(&mut self) -> Result<(), ErrorCode> {
        self.check()?;
        if self.pending.is_some() {
            return Ok(());
        }
        if self.installed {
            return Err(ErrorCode::Stale);
        }
        let observation = self
            .observation
            .as_ref()
            .ok_or(ErrorCode::InvalidBoundary)?;
        let credit = self.credit.as_mut().ok_or(ErrorCode::Stale)?;
        let pending = if self.reuse_slot.is_some() && !self.request.descriptor().fragment_done {
            credit.finish_retaining_fragment(observation)
        } else {
            credit.finish(observation)
        }
        .map_err(rejection)?;
        self.pending = Some(pending);
        if self.reuse_slot.is_none() || self.request.descriptor().fragment_done {
            drop(self.credit.take());
        }
        Ok(())
    }

    /// The original cache owner chooses a resident piece to evict
    /// when installation is blocked by its unchanged resident limit.
    /// Retained closure/input pins remain charged by W3 independently.
    /// No forgetting metadata, eviction of the demand, or new query.
    pub fn evict_resident_piece(&mut self, ordinal: u64) -> Result<bool, ErrorCode> {
        self.check()?;
        if self.installed || ordinal == self.request.descriptor().ordinal {
            return Err(ErrorCode::Stale);
        }
        Ok(self.builder.evict_published_piece(ordinal).is_some())
    }

    /// Only the original W3 request can install the recovered piece.
    /// Post-install contention retains the installed state for retry,
    /// never reinstalls or converts cache admission to reading progress.
    pub fn install(&mut self) -> Result<(), ErrorCode> {
        self.check()?;
        if !self.installed {
            let pending = self.pending.as_ref().ok_or(ErrorCode::InvalidBoundary)?;
            self.builder
                .install_plain_refetch(self.transaction, pending)
                .map_err(rejection)?;
            self.installed = true;
            drop(self.pending.take());
        }
        self.check()?;
        if !self.validated {
            if let (Some(slot), Some(credit)) = (self.reuse_slot.as_deref_mut(), self.credit.take())
            {
                let observation = self.observation.ok_or(ErrorCode::Fault)?;
                *slot = Some(RetainedPlainFragment {
                    credit,
                    observation,
                });
            }
            self.validated = true;
        }
        Ok(())
    }
}

impl Drop for FencedPlainRefetch<'_, '_> {
    fn drop(&mut self) {
        if !self.installed {
            self.builder.abandon_plain_refetch(self.request);
        }
        // Withdrawing an unused request is harmless. Abandoning an
        // acquired reply, or an unvalidated installation, retires only
        // the original reading instead of silently reopening acquisition.
        if self.acquisition_started && !self.validated {
            self.owner.revocation.cancel();
        }
    }
}

impl Drop for BoundPlainUnitReading<'_> {
    fn drop(&mut self) {
        if self.phase != Phase::Complete {
            self.owner.revocation.cancel();
        }
    }
}

impl ReleasedNativeDispatch {
    /// Exact terminal receipt for a closed nonresident line. This
    /// commits source completion and exact W3 global extent at the final
    /// terminal; a host must not infer its cursor from transport offsets. Wrong routing retains the
    /// receipt, and the same native/backing drain gates apply.
    pub fn acknowledge_plain_completion(
        &mut self,
        port: &OutputPort,
        reading: &mut BoundPlainUnitReading<'_>,
        transaction: &DocumentTransaction,
    ) -> Result<CallbackDisposition, ErrorCode> {
        if self.acknowledged
            || !self.owner.ptr_eq(&Arc::downgrade(&port.0))
            || !reading
                .owner
                .revocation
                .owner
                .ptr_eq(&Arc::downgrade(&port.0))
            || reading.owner.revocation.id != reading.session.id
            || !reading.owner.binding.same_transfer(transaction)
        {
            return Err(ErrorCode::Stale);
        }
        let pending = reading.pending.ok_or(ErrorCode::Stale)?;
        if pending.tag != self.tag {
            return Err(ErrorCode::Stale);
        }
        let mut committed = false;
        let disposition = port.callback_with_completion(
            self.tag,
            self.terminal.event(),
            false,
            false,
            || {},
            |entry| {
                if entry.plain_fragment.as_deref() != Some(&pending.binding)
                    || !entry.completion_bound
                    || reading.completed != pending.binding.from
                    || reading.extent() != pending.binding.extent
                {
                    return Err(ErrorCode::Stale);
                }
                if pending.binding.to == reading.extent().end {
                    let global = reading
                        .owner
                        .binding
                        .plain_global_unit(&port.0.admission, transaction, &reading.reader)
                        .map_err(rejection)?;
                    let plain = reading
                        .owner
                        .plain_continuation
                        .as_mut()
                        .ok_or(ErrorCode::Stale)?;
                    if plain.next_line != global.line {
                        return Err(ErrorCode::Stale);
                    }
                    plain.next_line = global
                        .line
                        .checked_add(1)
                        .ok_or(ErrorCode::InvalidBoundary)?;
                    plain.last_completed = Some((self.tag, global));
                    reading.owner.next_mark = reading.next_mark;
                    reading.completed_global = Some(global);
                    reading.phase = Phase::Complete;
                }
                reading.completed = pending.binding.to;
                committed = true;
                Ok(())
            },
        )?;
        if disposition != CallbackDisposition::InvalidOrder {
            self.acknowledged = true;
            reading.pending = None;
            if !committed {
                reading.fail();
            }
        }
        Ok(disposition)
    }
}

#[cfg(test)]
mod tests;
