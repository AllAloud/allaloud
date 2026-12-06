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
pub enum PlainReadingOpen {
    Ready(BoundPlainUnitReading),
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

/// Short-lived access to the existing host-owned reading/session. Constructing
/// this context grants no authority; every operation checks the original
/// binding, session, port and transaction again.
pub struct PlainReadingContext<'a> {
    owner: &'a mut BoundDocumentReading,
    session: &'a ReadingSession,
    port: &'a OutputPort,
    transaction: &'a DocumentTransaction,
}

impl<'a> PlainReadingContext<'a> {
    pub fn new(
        owner: &'a mut BoundDocumentReading,
        session: &'a ReadingSession,
        port: &'a OutputPort,
        transaction: &'a DocumentTransaction,
    ) -> Self {
        Self {
            owner,
            session,
            port,
            transaction,
        }
    }

    fn check(&self) -> Result<(), ErrorCode> {
        self.owner.check(self.port, self.session, self.transaction)
    }
}

// Exact weak identity, not a new binding, reading authority or cache pin.
struct PlainAuthority {
    binding: Weak<DocumentReadingBinding>,
    revocation: ReadingRevocation,
}

impl PlainAuthority {
    fn new(owner: &BoundDocumentReading, session: &ReadingSession) -> Self {
        Self {
            binding: Arc::downgrade(&owner.binding),
            revocation: session.revocation(),
        }
    }

    // Structural match is deliberately independent of current authority:
    // cancelled native terminals and recovery withdrawal still need to drain.
    fn matches(&self, ctx: &PlainReadingContext<'_>) -> bool {
        let port = Arc::downgrade(&ctx.port.0);
        self.binding.ptr_eq(&Arc::downgrade(&ctx.owner.binding))
            && self.revocation.owner.ptr_eq(&port)
            && ctx.owner.revocation.owner.ptr_eq(&port)
            && ctx.session.origin.owner.ptr_eq(&port)
            && self.revocation.id == ctx.owner.revocation.id
            && self.revocation.id == ctx.session.id
            && ctx.owner.binding.same_transfer(ctx.transaction)
    }
}

/// Owned continuation of the one original input reader. No host borrow,
/// new cursor, queue or task is retained across service polls.
#[must_use = "retain the original unit until completion or retirement"]
pub struct BoundPlainUnitReading {
    authority: PlainAuthority,
    unit_mark: u64,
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
// semantic cursor or output queue. The exact active unit token prevents
// a second reader until final terminal or original session retirement.
pub(super) struct PlainContinuation {
    next_line: u64,
    route: Route,
    manager_revision: u64,
    stage_limit: usize,
    last_completed: Option<(OutputTag, PlainGlobalUnit)>,
    active_unit: Option<u64>,
}

impl BoundDocumentReading {
    fn check_plain_line(&self, line: u64) -> Result<(), ErrorCode> {
        if self.plain_refetch.is_some()
            || self
                .plain_continuation
                .as_ref()
                .is_some_and(|plain| plain.active_unit.is_some())
        {
            return Err(ErrorCode::Busy);
        }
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
    pub fn open_plain_line(
        &mut self,
        port: &OutputPort,
        session: &ReadingSession,
        transaction: &DocumentTransaction,
        builder: &DocumentPlainFieldBuilder,
        line: u64,
        manager: &TtsManager,
        route: Route,
        stage_limit: usize,
    ) -> Result<PlainReadingOpen, ErrorCode> {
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
                active_unit: None,
            });
        }
        let next_mark = self.next_mark;
        self.plain_continuation
            .as_mut()
            .ok_or(ErrorCode::Fault)?
            .active_unit = Some(next_mark);
        Ok(PlainReadingOpen::Ready(BoundPlainUnitReading {
            authority: PlainAuthority::new(self, session),
            unit_mark: next_mark,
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
            plain.active_unit.is_none()
                && self.plain_refetch.is_none()
                && plain.next_line == lines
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

impl BoundPlainUnitReading {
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
        ctx: &PlainReadingContext<'_>,
    ) -> Result<Option<PlainGlobalUnit>, ErrorCode> {
        if !self.authority.matches(ctx) {
            return Err(ErrorCode::Stale);
        }
        ctx.check()?;
        Ok(self.completed_global)
    }

    fn matches_active(&self, ctx: &PlainReadingContext<'_>) -> bool {
        self.authority.matches(ctx)
            && ctx
                .owner
                .plain_continuation
                .as_ref()
                .is_some_and(|plain| plain.active_unit == Some(self.unit_mark))
    }

    pub fn pending_tag(&self) -> Option<OutputTag> {
        self.pending.map(|pending| pending.tag)
    }

    fn fail(&mut self) {
        self.phase = Phase::Failed;
        self.authority.revocation.cancel();
        drop(self.retained_fragment.take());
        drop(std::mem::take(&mut self.source));
        drop(self.selected.take());
        drop(self.prepared.take());
        drop(self.worker.take());
    }

    fn check_profile(
        &self,
        ctx: &PlainReadingContext<'_>,
        manager: &TtsManager,
    ) -> Result<(), ErrorCode> {
        ctx.check()?;
        let prep = manager.fenced_preparation(self.route, true, self.stage_limit)?;
        if prep.profile.manager_revision != self.manager_revision {
            return Err(ErrorCode::Stale);
        }
        self.reader.validate(ctx.transaction).map_err(rejection)
    }

    fn reserve_worker(
        &mut self,
        ctx: &PlainReadingContext<'_>,
        manager: &TtsManager,
    ) -> Result<(), ErrorCode> {
        if self.worker.is_some() {
            return Ok(());
        }
        let prep = manager.fenced_preparation(self.route, true, self.stage_limit)?;
        let marks = [SpeechMark {
            id: self.next_mark,
            byte_offset: 0,
        }];
        let worker = ctx.port.reserve_detached_bytes(
            &ctx.session.origin,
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
        ctx: &PlainReadingContext<'_>,
        builder: &DocumentPlainFieldBuilder,
    ) -> Result<InputStep, ErrorCode> {
        let (start, end) = match ctx
            .owner
            .binding
            .plain_input(
                &ctx.port.0.admission,
                ctx.transaction,
                builder,
                &mut self.reader,
            )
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
        ctx.owner
            .binding
            .consume_plain_input(
                &ctx.port.0.admission,
                ctx.transaction,
                &mut self.reader,
                start,
                end,
            )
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

    fn publish_retained(
        &mut self,
        ctx: &mut PlainReadingContext<'_>,
    ) -> Result<PlainReadingStep, ErrorCode> {
        let prepared = self.prepared.as_mut().ok_or(ErrorCode::Fault)?;
        let binding = prepared.binding;
        let next = self.next_mark.checked_add(1).ok_or(ErrorCode::Fault)?;
        let marks = [SpeechMark {
            id: binding.mark,
            byte_offset: 0,
        }];
        let ledger = ctx.port.ledger()?;
        let tag = ctx.port.finish_payload_retained(
            ledger,
            &ctx.session.origin,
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
        if let Some(plain) = ctx.owner.plain_continuation.as_mut() {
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
        ctx: &mut PlainReadingContext<'_>,
        builder: &DocumentPlainFieldBuilder,
        manager: &TtsManager,
    ) -> Result<PlainReadingStep, ErrorCode> {
        // Wrong routing never revokes the genuine owner.
        if !self.authority.matches(ctx)
            || (self.phase != Phase::Complete && !self.matches_active(ctx))
        {
            return Err(ErrorCode::Stale);
        }
        if ctx.owner.plain_refetch.is_some() {
            return Err(ErrorCode::Busy);
        }
        let result = self.advance_inner(ctx, builder, manager);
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
        ctx: &mut PlainReadingContext<'_>,
        builder: &DocumentPlainFieldBuilder,
        manager: &TtsManager,
    ) -> Result<PlainReadingStep, ErrorCode> {
        self.check_profile(ctx, manager)?;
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
            return self.publish_retained(ctx);
        }
        self.reserve_worker(ctx, manager)?;
        if self.phase == Phase::Rewind {
            drop(self.retained_fragment.take());
            ctx.owner
                .binding
                .rewind_plain_unit(&ctx.port.0.admission, ctx.transaction, &mut self.reader)
                .map_err(rejection)?;
            self.scan = self.extent().start;
            self.phase = Phase::Rendering;
            return Ok(PlainReadingStep::Working);
        }
        match self.fill(ctx, builder)? {
            InputStep::Working => Ok(PlainReadingStep::Working),
            InputStep::Demand(desc) => Ok(PlainReadingStep::Demand(desc)),
            InputStep::Unknown(offset) => {
                drop(self.retained_fragment.take());
                Ok(PlainReadingStep::Unknown { offset })
            }
            InputStep::Candidate => {
                // Input consumption is not a new authorization.
                ctx.check()?;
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

/// Owned exact refetch. The original W3 builder is transferred out of the
/// host's slot only after successful reservation; no duplicate builder or
/// new cache is created. Install/withdraw returns it to that empty slot.
/// A lost recovery owner cancels only the original reading and abandons
/// its exact W3 demand before releasing the original builder.
#[must_use = "retain the original acquisition until installation or explicit withdrawal"]
pub struct FencedPlainRefetch {
    authority: PlainAuthority,
    unit_mark: Option<u64>,
    builder: Option<DocumentPlainFieldBuilder>,
    request: PlainRefetchRequest,
    credit: Option<PlainRefetchCredit>,
    pending: Option<PendingPlainRefetch>,
    observation: Option<PlainRefetchObservation>,
    acquisition_started: bool,
    reported_len: Option<usize>,
    installed: bool,
    retain_raw: bool,
    reused: bool,
}

impl BoundDocumentReading {
    /// Recover the exact missing original closure before opening a unit.
    /// Busy/error leaves the caller's original builder slot intact.
    pub fn reserve_plain_line_refetch(
        ctx: &mut PlainReadingContext<'_>,
        builder: &mut Option<DocumentPlainFieldBuilder>,
        line: u64,
        descriptor: PlainPieceDescriptor,
        allowance: DocumentPageAllowance,
        scratch_bytes: usize,
    ) -> Result<FencedPlainRefetch, ErrorCode> {
        ctx.check()?;
        ctx.owner.check_plain_line(line)?;
        let original = builder.as_ref().ok_or(ErrorCode::Busy)?;
        if !matches!(ctx.owner.binding.open_plain_unit(&ctx.port.0.admission, ctx.transaction,
            original, PlainLogicalUnit::Line(line)).map_err(rejection)?,
            PlainUnitOpen::Demand(expected) if expected == descriptor)
        {
            return Err(ErrorCode::Stale);
        }
        FencedPlainRefetch::reserve(
            ctx,
            builder,
            descriptor,
            allowance,
            scratch_bytes,
            None,
            None,
        )
    }
}

impl BoundPlainUnitReading {
    /// Reserve only the exact original missing input, never Unknown or
    /// a renewed origin. The existing builder is moved, not cloned.
    pub fn reserve_refetch(
        &mut self,
        ctx: &mut PlainReadingContext<'_>,
        builder: &mut Option<DocumentPlainFieldBuilder>,
        descriptor: PlainPieceDescriptor,
        allowance: DocumentPageAllowance,
        scratch_bytes: usize,
    ) -> Result<FencedPlainRefetch, ErrorCode> {
        self.reserve_refetch_impl(ctx, builder, descriptor, allowance, scratch_bytes, false)
    }

    /// Opt in to the existing W3 adjacent exact-source replay optimization.
    pub fn reserve_refetch_reusing_fragment(
        &mut self,
        ctx: &mut PlainReadingContext<'_>,
        builder: &mut Option<DocumentPlainFieldBuilder>,
        descriptor: PlainPieceDescriptor,
        allowance: DocumentPageAllowance,
        scratch_bytes: usize,
    ) -> Result<FencedPlainRefetch, ErrorCode> {
        self.reserve_refetch_impl(ctx, builder, descriptor, allowance, scratch_bytes, true)
    }

    fn reserve_refetch_impl(
        &mut self,
        ctx: &mut PlainReadingContext<'_>,
        builder: &mut Option<DocumentPlainFieldBuilder>,
        descriptor: PlainPieceDescriptor,
        allowance: DocumentPageAllowance,
        scratch_bytes: usize,
        reuse: bool,
    ) -> Result<FencedPlainRefetch, ErrorCode> {
        if !self.matches_active(ctx) {
            return Err(ErrorCode::Stale);
        }
        ctx.check()?;
        if ctx.owner.plain_refetch.is_some() {
            return Err(ErrorCode::Busy);
        }
        if !matches!(self.phase, Phase::Preflight | Phase::Rendering)
            || self.pending.is_some()
            || self.prepared.is_some()
        {
            return Err(ErrorCode::Unsupported);
        }
        let original = builder.as_ref().ok_or(ErrorCode::Busy)?;
        if !matches!(ctx.owner.binding.plain_input(
            &ctx.port.0.admission, ctx.transaction, original, &mut self.reader,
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
            ctx,
            builder,
            descriptor,
            allowance,
            scratch_bytes,
            Some(self.unit_mark),
            reuse_slot,
        )
    }
}

impl FencedPlainRefetch {
    fn reserve(
        ctx: &mut PlainReadingContext<'_>,
        builder: &mut Option<DocumentPlainFieldBuilder>,
        descriptor: PlainPieceDescriptor,
        allowance: DocumentPageAllowance,
        scratch_bytes: usize,
        unit_mark: Option<u64>,
        mut reuse_slot: Option<&mut Option<RetainedPlainFragment>>,
    ) -> Result<Self, ErrorCode> {
        ctx.check()?;
        if ctx.owner.plain_refetch.is_some() {
            return Err(ErrorCode::Busy);
        }
        let original = builder.as_mut().ok_or(ErrorCode::Busy)?;
        let mut reused = None;
        if let Some(slot) = reuse_slot.as_deref_mut() {
            if let Some(raw) = slot.as_mut() {
                match original.reuse_plain_fragment(ctx.transaction, &mut raw.credit, descriptor) {
                    Ok(()) => reused = slot.take(),
                    Err(Rejection::Unsupported) => drop(slot.take()),
                    Err(error) => return Err(rejection(error)),
                }
            }
        }
        let (credit, observation) = match reused {
            Some(raw) => (raw.credit, Some(raw.observation)),
            None => (
                original
                    .reserve_plain_refetch(ctx.transaction, descriptor, allowance, scratch_bytes)
                    .map_err(rejection)?,
                None,
            ),
        };
        let request = credit.request();
        let reused = observation.is_some();
        ctx.owner.plain_refetch = Some(request);
        Ok(Self {
            authority: PlainAuthority::new(ctx.owner, ctx.session),
            unit_mark,
            builder: builder.take(),
            request,
            credit: Some(credit),
            pending: None,
            observation,
            acquisition_started: reused,
            reported_len: reused.then_some(request.fragment().utf8_bytes),
            installed: false,
            retain_raw: reuse_slot.is_some(),
            reused,
        })
    }

    pub fn request(&self) -> PlainRefetchRequest {
        self.request
    }

    /// True only for the exact adjacent original retained reply.
    pub fn reuses_original_fragment(&self) -> bool {
        self.reused
    }

    fn matches(&self, ctx: &PlainReadingContext<'_>) -> bool {
        self.authority.matches(ctx)
            && self.builder.is_some()
            && ctx.owner.plain_refetch == Some(self.request)
            && ctx
                .owner
                .plain_continuation
                .as_ref()
                .and_then(|plain| plain.active_unit)
                == self.unit_mark
    }

    fn check(&self, ctx: &PlainReadingContext<'_>) -> Result<(), ErrorCode> {
        if !self.matches(ctx) {
            return Err(ErrorCode::Stale);
        }
        ctx.check()
    }

    /// Advisory original authority check immediately before actual native
    /// acquisition; no ledger held across it. The native owner supplies
    /// independent before/after observations.
    pub fn native_destination(
        &mut self,
        ctx: &PlainReadingContext<'_>,
    ) -> Result<(&DocumentCredit, &mut [u8]), ErrorCode> {
        if self.acquisition_started
            || self.reported_len.is_some()
            || self.pending.is_some()
            || self.installed
        {
            return Err(ErrorCode::Stale);
        }
        self.check(ctx)?;
        let destination = self
            .credit
            .as_mut()
            .ok_or(ErrorCode::Stale)?
            .native_destination()
            .map_err(rejection)?;
        self.acquisition_started = true;
        Ok(destination)
    }

    /// Busy must not reopen a destination after the owner reports length.
    pub fn set_reply_len(
        &mut self,
        ctx: &PlainReadingContext<'_>,
        initialized: usize,
    ) -> Result<(), ErrorCode> {
        if !self.matches(ctx)
            || self.reused
            || !self.acquisition_started
            || self
                .reported_len
                .is_some_and(|original| original != initialized)
        {
            return Err(ErrorCode::Stale);
        }
        self.reported_len = Some(initialized);
        self.check(ctx)?;
        self.credit
            .as_mut()
            .ok_or(ErrorCode::Stale)?
            .set_reply_len(initialized)
            .map_err(rejection)
    }

    pub fn prepare(
        &mut self,
        ctx: &PlainReadingContext<'_>,
        observation: &PlainRefetchObservation,
    ) -> Result<(), ErrorCode> {
        if !self.matches(ctx)
            || self.reported_len.is_none()
            || self.pending.is_some()
            || self.installed
            || self
                .observation
                .is_some_and(|original| original != *observation)
        {
            return Err(ErrorCode::Stale);
        }
        self.observation = Some(*observation);
        self.check(ctx)?;
        self.credit
            .as_mut()
            .ok_or(ErrorCode::Stale)?
            .prepare(observation)
            .map_err(rejection)
    }

    /// Seal the same retained reply; Busy preserves it across polls.
    pub fn finish(&mut self, ctx: &PlainReadingContext<'_>) -> Result<(), ErrorCode> {
        self.check(ctx)?;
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
        let pending = if self.retain_raw && !self.request.descriptor().fragment_done {
            credit.finish_retaining_fragment(observation)
        } else {
            credit.finish(observation)
        }
        .map_err(rejection)?;
        self.pending = Some(pending);
        if !self.retain_raw || self.request.descriptor().fragment_done {
            drop(self.credit.take());
        }
        Ok(())
    }

    /// Evict only an existing resident piece, never metadata or demand.
    pub fn evict_resident_piece(
        &mut self,
        ctx: &PlainReadingContext<'_>,
        ordinal: u64,
    ) -> Result<bool, ErrorCode> {
        self.check(ctx)?;
        if self.installed || ordinal == self.request.descriptor().ordinal {
            return Err(ErrorCode::Stale);
        }
        Ok(self
            .builder
            .as_mut()
            .ok_or(ErrorCode::Stale)?
            .evict_published_piece(ordinal)
            .is_some())
    }

    /// Install once, then rejoin the original builder and (if retained)
    /// exact raw fragment. Busy, including after installation, leaves
    /// ownership here. Wrong routing or occupied slot never transfers it.
    pub fn install(
        &mut self,
        ctx: &mut PlainReadingContext<'_>,
        builder: &mut Option<DocumentPlainFieldBuilder>,
        reading: Option<&mut BoundPlainUnitReading>,
    ) -> Result<(), ErrorCode> {
        self.check(ctx)?;
        if builder.is_some()
            || match (&reading, self.unit_mark) {
                (None, None) => false,
                (Some(unit), Some(mark)) => {
                    unit.unit_mark != mark
                        || !unit.matches_active(ctx)
                        || unit.retained_fragment.is_some()
                }
                _ => true,
            }
        {
            return Err(ErrorCode::Stale);
        }
        if !self.installed {
            let pending = self.pending.as_ref().ok_or(ErrorCode::InvalidBoundary)?;
            self.builder
                .as_mut()
                .ok_or(ErrorCode::Stale)?
                .install_plain_refetch(ctx.transaction, pending)
                .map_err(rejection)?;
            self.installed = true;
            drop(self.pending.take());
        }
        self.check(ctx)?;
        if let (Some(unit), Some(credit)) = (reading, self.credit.take()) {
            let observation = self.observation.ok_or(ErrorCode::Fault)?;
            unit.retained_fragment = Some(RetainedPlainFragment {
                credit,
                observation,
            });
        }
        *builder = self.builder.take();
        ctx.owner.plain_refetch = None;
        Ok(())
    }

    /// Return the same original builder even after cancellation. An
    /// unused withdrawal preserves reading; acquired or unvalidated
    /// work cancels only the original session. Never grants new input.
    pub fn withdraw(
        &mut self,
        ctx: &mut PlainReadingContext<'_>,
        builder: &mut Option<DocumentPlainFieldBuilder>,
    ) -> Result<(), ErrorCode> {
        if !self.matches(ctx) || builder.is_some() {
            return Err(ErrorCode::Stale);
        }
        if !self.installed {
            self.builder
                .as_mut()
                .ok_or(ErrorCode::Stale)?
                .abandon_plain_refetch(self.request);
        }
        if self.acquisition_started {
            self.authority.revocation.cancel();
        }
        drop(self.pending.take());
        drop(self.credit.take());
        *builder = self.builder.take();
        ctx.owner.plain_refetch = None;
        Ok(())
    }
}

impl Drop for FencedPlainRefetch {
    fn drop(&mut self) {
        if let Some(builder) = self.builder.as_mut() {
            self.authority.revocation.cancel();
            if !self.installed {
                builder.abandon_plain_refetch(self.request);
            }
        }
        drop(self.pending.take());
        drop(self.credit.take());
        drop(self.builder.take());
    }
}

impl Drop for BoundPlainUnitReading {
    fn drop(&mut self) {
        if self.phase != Phase::Complete {
            self.authority.revocation.cancel();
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
        ctx: &mut PlainReadingContext<'_>,
        reading: &mut BoundPlainUnitReading,
    ) -> Result<CallbackDisposition, ErrorCode> {
        if self.acknowledged
            || !self.owner.ptr_eq(&Arc::downgrade(&ctx.port.0))
            || !reading.matches_active(ctx)
        {
            return Err(ErrorCode::Stale);
        }
        let pending = reading.pending.ok_or(ErrorCode::Stale)?;
        if pending.tag != self.tag {
            return Err(ErrorCode::Stale);
        }
        let mut committed = false;
        let disposition = ctx.port.callback_with_completion(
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
                    let global = ctx
                        .owner
                        .binding
                        .plain_global_unit(&ctx.port.0.admission, ctx.transaction, &reading.reader)
                        .map_err(rejection)?;
                    let plain = ctx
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
                    plain.active_unit = None;
                    ctx.owner.next_mark = reading.next_mark;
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
