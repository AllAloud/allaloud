//! One owned plain reading continuation in the existing HostReading.
//! The W2 reader owns progression and exact completion; the native owner
//! retains its original W3 builder except during the sole fenced refetch.
use super::*;
use crate::events::document_publication::{
    DocumentCredit, DocumentPlainFieldBuilder, PlainGlobalUnit, PlainPieceDescriptor,
    PlainRefetchObservation, PlainRefetchRequest, PublishedPlainEndReceipt,
};
use crate::speech::output_port::{
    BoundPlainUnitReading, FencedPlainRefetch, PlainReadingContext, PlainReadingOpen,
    PlainReadingStep,
};
use okur_core::semantic_contract::DocumentPageAllowance;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum PlainReadingService {
    Working,
    Demand(PlainPieceDescriptor),
    WaitingForDemand,
    Queued(OutputTag),
    WaitingForOutput(OutputTag),
    Completed(PlainGlobalUnit),
    Unknown,
    End,
}

// Fixed one-slot metadata/ownership state; no extra payload cache or
// semantic cursor. The line request is derived only from W2 completion.
pub struct PlainReadingState {
    line: u64,
    route: Route,
    stage_limit: usize,
    active: Option<BoundPlainUnitReading>,
    demand: Option<PlainPieceDescriptor>,
    announced: bool,
    refetch: Option<FencedPlainRefetch>,
}

impl PlainReadingState {
    fn from_open(
        line: u64,
        route: Route,
        stage_limit: usize,
        opened: PlainReadingOpen,
    ) -> Result<Self, ErrorCode> {
        let (active, demand) = match opened {
            PlainReadingOpen::Ready(unit) => (Some(unit), None),
            PlainReadingOpen::Demand(descriptor) => (None, Some(descriptor)),
            PlainReadingOpen::Unknown => return Err(ErrorCode::Unsupported),
        };
        Ok(Self {
            line,
            route,
            stage_limit,
            active,
            demand,
            announced: false,
            refetch: None,
        })
    }

    pub(super) fn drained(&self) -> bool {
        self.demand.is_none() && self.refetch.is_none() && self.active.is_none()
    }

    pub(super) fn acknowledge_terminal(
        &mut self,
        reader: &mut BoundDocumentReading,
        session: &ReadingSession,
        port: &OutputPort,
        tx: &DocumentTransaction,
        receipt: &mut ReleasedNativeDispatch,
    ) -> Result<CallbackDisposition, ErrorCode> {
        let unit = self.active.as_mut().ok_or(ErrorCode::Stale)?;
        receipt.acknowledge_plain_completion(
            &mut PlainReadingContext::new(reader, session, port, tx),
            unit,
        )
    }

    fn announce(&mut self) -> PlainReadingService {
        match self.demand {
            Some(descriptor) if !self.announced => {
                self.announced = true;
                PlainReadingService::Demand(descriptor)
            }
            _ => PlainReadingService::WaitingForDemand,
        }
    }
}

impl AttachmentState {
    #[allow(clippy::too_many_arguments)]
    fn step_plain(
        &mut self,
        port: &OutputPort,
        tx: &DocumentTransaction,
        builder: &DocumentPlainFieldBuilder,
        manager: &TtsManager,
        route: Route,
        stage_limit: usize,
    ) -> Result<AttachProgress, ErrorCode> {
        // Never silently replace sentence/paragraph semantics by lines.
        self.select_kind(AttachmentKind::Plain)?;
        if self.unit != SayAllUnit::Line {
            return self.refuse(TerminalOutcome::Unsupported);
        }
        if let Some(progress) = self.prepare_original(port, tx)? {
            return Ok(progress);
        }
        let session = self.session.as_ref().ok_or(ErrorCode::Fault)?;
        let reader = self.reader.as_mut().ok_or(ErrorCode::Fault)?;
        let opened = match reader.open_plain_line(
            port,
            session,
            tx,
            builder,
            0,
            manager,
            route,
            stage_limit,
        ) {
            Ok(opened) => opened,
            Err(ErrorCode::Busy) => return Ok(AttachProgress::Busy),
            Err(error) => return self.reject_error(error),
        };
        match PlainReadingState::from_open(0, route, stage_limit, opened) {
            Ok(state) => self.accept_original(ReadingStart::Plain(Box::new(state))),
            Err(error) => self.reject_error(error),
        }
    }
}

impl HostReading {
    fn plain_parts(
        &mut self,
        tx: &DocumentTransaction,
    ) -> Result<(&mut AttachedReading, &OutputPort), ErrorCode> {
        if !self.binding.same_transfer(tx) {
            return Err(ErrorCode::Stale);
        }
        let attached = self.attached.as_mut().ok_or(ErrorCode::Stale)?;
        if !matches!(attached.start, ReadingStart::Plain(_)) {
            return Err(ErrorCode::Unsupported);
        }
        Ok((attached, &self.port))
    }

    /// Original registered C1 attachment, not a new command/session.
    /// No default selection of this path from an Unknown resident lookup.
    #[allow(clippy::too_many_arguments)]
    pub fn service_plain(
        &mut self,
        tx: &DocumentTransaction,
        builder: &mut Option<DocumentPlainFieldBuilder>,
        manager: &TtsManager,
        route: Route,
        stage_limit: usize,
        end: Option<&PublishedPlainEndReceipt>,
    ) -> Result<PlainReadingService, ErrorCode> {
        if self.retired || !self.binding.same_transfer(tx) {
            return Err(ErrorCode::Stale);
        }
        if self.attached.is_none() {
            let original = builder.as_ref().ok_or(ErrorCode::Busy)?;
            match self.binding.validate_transaction(&self.admission, tx) {
                Ok(()) => {}
                Err(okur_core::semantic_contract::DocumentAdmissionError::WouldBlock) => {
                    return Err(ErrorCode::Busy)
                }
                Err(_) => {
                    self.retire();
                    return Err(ErrorCode::Stale);
                }
            }
            let state = self.attachment.as_mut().ok_or(ErrorCode::Stale)?;
            match state.step_plain(&self.port, tx, original, manager, route, stage_limit)? {
                AttachProgress::Pending => return Ok(PlainReadingService::Working),
                AttachProgress::Busy => return Err(ErrorCode::Busy),
                AttachProgress::Accepted(attached) => {
                    self.attachment = None;
                    self.attached = Some(attached);
                }
                AttachProgress::Refused(_) => {
                    self.attachment = None;
                    self.retired = true;
                    return Err(ErrorCode::Unsupported);
                }
            }
        }
        let (attached, port) = self.plain_parts(tx)?;
        let result = attached.service_plain(port, tx, builder, manager, route, stage_limit, end);
        if matches!(
            result,
            Ok(PlainReadingService::End | PlainReadingService::Unknown)
        ) {
            self.retire();
        }
        result
    }

    /// Reserve only the announced original demand. On Busy the builder and
    /// demand stay exactly where W2 left them; no native destination reopen.
    pub fn reserve_plain_refetch(
        &mut self,
        tx: &DocumentTransaction,
        builder: &mut Option<DocumentPlainFieldBuilder>,
        descriptor: PlainPieceDescriptor,
        allowance: DocumentPageAllowance,
        scratch_bytes: usize,
    ) -> Result<(PlainRefetchRequest, bool), ErrorCode> {
        if self.retired {
            return Err(ErrorCode::Stale);
        }
        let (a, port) = self.plain_parts(tx)?;
        let ReadingStart::Plain(state) = &mut a.start else {
            return Err(ErrorCode::Fault);
        };
        if state.demand != Some(descriptor) || !state.announced || state.refetch.is_some() {
            return Err(ErrorCode::Stale);
        }
        let mut ctx = PlainReadingContext::new(&mut a.reader, &a.session, port, tx);
        let recovery = if let Some(unit) = state.active.as_mut() {
            unit.reserve_refetch_reusing_fragment(
                &mut ctx,
                builder,
                descriptor,
                allowance,
                scratch_bytes,
            )?
        } else {
            BoundDocumentReading::reserve_plain_line_refetch(
                &mut ctx,
                builder,
                state.line,
                descriptor,
                allowance,
                scratch_bytes,
            )?
        };
        let result = (recovery.request(), recovery.reuses_original_fragment());
        state.refetch = Some(recovery);
        Ok(result)
    }

    // Short per-turn authority context. Native callers never receive the
    // owned reader/builder or can rejoin it without host state transition.
    fn plain_recovery<'a>(
        &'a mut self,
        tx: &'a DocumentTransaction,
        request: PlainRefetchRequest,
    ) -> Result<(&'a mut FencedPlainRefetch, PlainReadingContext<'a>), ErrorCode> {
        if self.retired {
            return Err(ErrorCode::Stale);
        }
        let (a, port) = self.plain_parts(tx)?;
        let ReadingStart::Plain(state) = &mut a.start else {
            return Err(ErrorCode::Fault);
        };
        let refetch = state
            .refetch
            .as_mut()
            .filter(|r| r.request() == request)
            .ok_or(ErrorCode::Stale)?;
        Ok((
            refetch,
            PlainReadingContext::new(&mut a.reader, &a.session, port, tx),
        ))
    }

    /// Return the existing charged destination for exactly one bounded
    /// native acquisition. The native owner retains actual returned
    /// length and observation across Busy, never reopens a destination.
    pub fn plain_native_destination<'a>(
        &'a mut self,
        tx: &'a DocumentTransaction,
        request: PlainRefetchRequest,
    ) -> Result<(&'a DocumentCredit, &'a mut [u8]), ErrorCode> {
        let (recovery, ctx) = self.plain_recovery(tx, request)?;
        recovery.native_destination(&ctx)
    }

    pub fn plain_reply_len(
        &mut self,
        tx: &DocumentTransaction,
        request: PlainRefetchRequest,
        initialized: usize,
    ) -> Result<(), ErrorCode> {
        let (recovery, ctx) = self.plain_recovery(tx, request)?;
        recovery.set_reply_len(&ctx, initialized)
    }

    pub fn prepare_plain_refetch(
        &mut self,
        tx: &DocumentTransaction,
        request: PlainRefetchRequest,
        observation: &PlainRefetchObservation,
    ) -> Result<(), ErrorCode> {
        let (recovery, ctx) = self.plain_recovery(tx, request)?;
        recovery.prepare(&ctx, observation)
    }

    pub fn finish_plain_refetch(
        &mut self,
        tx: &DocumentTransaction,
        request: PlainRefetchRequest,
    ) -> Result<(), ErrorCode> {
        let (recovery, ctx) = self.plain_recovery(tx, request)?;
        recovery.finish(&ctx)
    }

    /// Optional bounded cache eviction, only original resident piece.
    pub fn evict_plain_refetch_resident(
        &mut self,
        tx: &DocumentTransaction,
        request: PlainRefetchRequest,
        ordinal: u64,
    ) -> Result<bool, ErrorCode> {
        let (recovery, ctx) = self.plain_recovery(tx, request)?;
        recovery.evict_resident_piece(&ctx, ordinal)
    }

    /// Only exact install rejoins the original builder to the native
    /// owner's slot; Busy retains the entire W2 recovery.
    pub fn install_plain_refetch(
        &mut self,
        tx: &DocumentTransaction,
        request: PlainRefetchRequest,
        builder: &mut Option<DocumentPlainFieldBuilder>,
    ) -> Result<(), ErrorCode> {
        if self.retired {
            return Err(ErrorCode::Stale);
        }
        let (a, port) = self.plain_parts(tx)?;
        let ReadingStart::Plain(state) = &mut a.start else {
            return Err(ErrorCode::Fault);
        };
        let refetch = state
            .refetch
            .as_mut()
            .filter(|r| r.request() == request)
            .ok_or(ErrorCode::Stale)?;
        let mut ctx = PlainReadingContext::new(&mut a.reader, &a.session, port, tx);
        refetch.install(&mut ctx, builder, state.active.as_mut())?;
        drop(state.refetch.take());
        state.demand = None;
        state.announced = false;
        Ok(())
    }

    /// After independent retirement the native owner withdraws and rejoins
    /// only its original recovery. Retain an active unit until the exact
    /// native terminal or ledger withdrawal clears its tag.
    pub fn withdraw_plain(
        &mut self,
        tx: &DocumentTransaction,
        builder: &mut Option<DocumentPlainFieldBuilder>,
    ) -> Result<bool, ErrorCode> {
        if !self.retired {
            return Err(ErrorCode::Unsupported);
        }
        if !self.binding.same_transfer(tx) {
            return Err(ErrorCode::Stale);
        }
        // Cancellation may win before the original C1 attachment is
        // accepted. No refetch could yet have moved the owner's builder.
        if self.attached.is_none() {
            return Ok(builder.is_some());
        }
        let (a, port) = self.plain_parts(tx)?;
        let ReadingStart::Plain(state) = &mut a.start else {
            return Err(ErrorCode::Fault);
        };
        if let Some(recovery) = state.refetch.as_mut() {
            let mut ctx = PlainReadingContext::new(&mut a.reader, &a.session, port, tx);
            recovery.withdraw(&mut ctx, builder)?;
            drop(state.refetch.take());
        }
        state.demand = None;
        state.announced = false;
        if a.pending_tag.is_none() {
            drop(state.active.take());
        }
        Ok(state.drained())
    }

    /// Actual final terminal only; intermediate native fragment marks
    /// and completion receipts cannot produce a global logical coordinate.
    pub fn completed_plain_unit(
        &self,
        tx: &DocumentTransaction,
        tag: OutputTag,
    ) -> Result<Option<PlainGlobalUnit>, ErrorCode> {
        if self.retired || !self.binding.same_transfer(tx) {
            return Err(ErrorCode::Stale);
        }
        let a = self.attached.as_ref().ok_or(ErrorCode::Stale)?;
        if !matches!(a.start, ReadingStart::Plain(_)) {
            return Err(ErrorCode::Unsupported);
        }
        a.reader
            .completed_plain_unit(&self.port, &a.session, tx, tag)
    }
}

impl AttachedReading {
    #[allow(clippy::too_many_arguments)]
    fn service_plain(
        &mut self,
        port: &OutputPort,
        tx: &DocumentTransaction,
        builder: &mut Option<DocumentPlainFieldBuilder>,
        manager: &TtsManager,
        route: Route,
        stage_limit: usize,
        end: Option<&PublishedPlainEndReceipt>,
    ) -> Result<PlainReadingService, ErrorCode> {
        if self.retired || !port.reading_session_current(&self.session)? {
            return Err(ErrorCode::Stale);
        }
        let ReadingStart::Plain(state) = &mut self.start else {
            return Err(ErrorCode::Unsupported);
        };
        if state.route != route || state.stage_limit != stage_limit {
            return Err(ErrorCode::Stale);
        }
        if let Some(tag) = self.pending_tag {
            return Ok(PlainReadingService::WaitingForOutput(tag));
        }
        if state.demand.is_some() {
            return Ok(state.announce());
        }
        let original = builder.as_ref().ok_or(ErrorCode::Busy)?;
        if state.active.is_none() {
            if let Some(end) = end {
                if self
                    .reader
                    .at_verified_plain_end(port, &self.session, tx, end)?
                {
                    return Ok(PlainReadingService::End);
                }
            }
            match self.reader.open_plain_line(
                port,
                &self.session,
                tx,
                original,
                state.line,
                manager,
                route,
                stage_limit,
            )? {
                PlainReadingOpen::Ready(unit) => state.active = Some(unit),
                PlainReadingOpen::Demand(desc) => {
                    state.demand = Some(desc);
                    return Ok(state.announce());
                }
                PlainReadingOpen::Unknown => return Ok(PlainReadingService::Unknown),
            }
        }
        let unit = state.active.as_mut().ok_or(ErrorCode::Fault)?;
        let mut ctx = PlainReadingContext::new(&mut self.reader, &self.session, port, tx);
        match unit.advance(&mut ctx, original, manager)? {
            PlainReadingStep::Working => Ok(PlainReadingService::Working),
            PlainReadingStep::Demand(desc) => {
                state.demand = Some(desc);
                state.announced = false;
                Ok(state.announce())
            }
            PlainReadingStep::Unknown { .. } => Ok(PlainReadingService::Unknown),
            PlainReadingStep::Published(tag) => {
                self.pending_tag = Some(tag);
                Ok(PlainReadingService::Queued(tag))
            }
            PlainReadingStep::AwaitingTerminal => Err(ErrorCode::Fault),
            PlainReadingStep::Completed(_) => {
                let global = unit.completed_global_unit(&ctx)?.ok_or(ErrorCode::Fault)?;
                if global.line != state.line {
                    return Err(ErrorCode::Stale);
                }
                state.line = global
                    .line
                    .checked_add(1)
                    .ok_or(ErrorCode::InvalidBoundary)?;
                drop(state.active.take());
                Ok(PlainReadingService::Completed(global))
            }
        }
    }
}
