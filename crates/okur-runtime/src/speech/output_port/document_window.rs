//! W2/W3 common review patch, requiring W3 94a31455 or its reviewed successor.
//! This attaches the actual original transfer binding, not a replacement
//! document model. The existing host/reducer owns the semantic cursor.
use super::*;
mod plain_reading;
use crate::events::document_publication::{
    ClosedCursorAnchor, ClosedEndReceipt, ClosedLineLookup, ClosedRefetchRequest,
    ClosedWindowDescriptor, DocumentDirectory, DocumentReadingBinding, DocumentReadingOrigin,
    DocumentTransaction, PublishedDocumentSegment,
};
use crate::speech::TtsManager;
use okur_core::semantic_contract::{DocumentAdmissionError as Rejection, DocumentTerminal};
use okur_core::settings::SayAllUnit;
use okur_core::{VirtualBuffer, VirtualCursor};
pub use plain_reading::{
    BoundPlainUnitReading, FencedPlainRefetch, PlainReadingContext, PlainReadingOpen,
    PlainReadingStep,
};
use std::borrow::Borrow;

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
    unit: SayAllUnit,
    next_line: Option<u64>,
    next_sentence: usize,
    next_mark: u64,
    expected_cursor: Option<CursorBefore>,
    has_progress: bool,
    completed_window: Option<(OutputTag, ClosedCursorAnchor)>,
    plain_continuation: Option<plain_reading::PlainContinuation>,
    plain_refetch: Option<crate::events::document_publication::PlainRefetchRequest>,
    whole: Option<WholeUnitProgress>,
    pending: Option<PendingLine>,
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
        self.attach_reading_document(session, binding.clone(), true)?;
        Ok(BoundDocumentReading {
            binding,
            revocation: session.revocation(),
            unit: SayAllUnit::Line,
            next_line: None,
            next_sentence: 0,
            next_mark: 1,
            expected_cursor: None,
            has_progress: false,
            completed_window: None,
            plain_continuation: None,
            plain_refetch: None,
            whole: None,
            pending: None,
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

    /// Observe the most recent exact completed resident unit's original
    /// global coordinate. The host keeps its sole existing cursor. No
    /// position may be supplied by the caller, and a start mark alone,
    /// partial fragment, cancelled session or another tag cannot mint
    /// this evidence. The coordinate is not a renewed action authority.
    pub fn completed_window_anchor(
        &self,
        port: &OutputPort,
        session: &ReadingSession,
        transaction: &DocumentTransaction,
        tag: OutputTag,
    ) -> Result<Option<ClosedCursorAnchor>, ErrorCode> {
        self.check(port, session, transaction)?;
        Ok(self
            .completed_window
            .filter(|(original, _)| *original == tag)
            .map(|(_, anchor)| anchor))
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
        if self.whole.is_some() {
            return Err(ErrorCode::Busy);
        }
        self.check(port, session, transaction)?;
        if let Some(line) = self.next_line {
            if !matches!(self.line(port, session, transaction, directory, line)?,
                ClosedLineLookup::Demand(expected) if expected == descriptor)
            {
                return Err(ErrorCode::Stale);
            }
        }
        directory
            .request_closed_refetch(transaction, descriptor)
            .map_err(rejection)
    }

    /// Driven by the existing independent supervisor, not the native
    /// callback or output ledger. Exact terminal revokes only this
    /// original session; a delayed result cannot cancel a replacement.
    pub fn revoked(&self) -> impl std::future::Future<Output = DocumentTerminal> + Send + 'static {
        let binding = self.binding.clone();
        let revocation = ReadingRevocation {
            owner: self.revocation.owner.clone(),
            id: self.revocation.id,
        };
        async move {
            let terminal = binding.revoked().await;
            revocation.cancel();
            terminal
        }
    }
}

// This owner contains the existing W3 cache-charged Arc, not a copy of
// its buffer. The same core VirtualCursor owns it and uses the same
// position reducer as the legacy owned-buffer cursor.
pub struct ResidentDocumentBuffer {
    segment: Arc<PublishedDocumentSegment>,
    binding: Weak<DocumentReadingBinding>,
}

impl Borrow<VirtualBuffer> for ResidentDocumentBuffer {
    fn borrow(&self) -> &VirtualBuffer {
        self.segment.buffer()
    }
}

pub type DocumentWindowCursor = VirtualCursor<ResidentDocumentBuffer>;

struct CursorBefore {
    segment: Weak<PublishedDocumentSegment>,
    offset: usize,
    node: Option<usize>,
}

impl CursorBefore {
    fn capture(cursor: &DocumentWindowCursor) -> Self {
        Self {
            segment: Arc::downgrade(&cursor.buffer.segment),
            offset: cursor.offset,
            node: cursor.current_node_id,
        }
    }
    fn matches(&self, cursor: &DocumentWindowCursor) -> bool {
        self.segment.ptr_eq(&Arc::downgrade(&cursor.buffer.segment))
            && self.offset == cursor.offset
            && self.node == cursor.current_node_id
    }
}

// One complete original logical unit, pinned through its last native
// completion. This is fixed metadata, not a second output queue.
struct WholeUnitProgress {
    segment: Arc<PublishedDocumentSegment>,
    plan: okur_core::pronounce::WholeUnitPlan,
    local_line: usize,
    offset: usize,
    stage_limit: usize,
    manager_revision: u64,
}

#[derive(Clone, Copy)]
struct UnitFragment {
    plan: okur_core::pronounce::WholeUnitPlan,
    from: usize,
    start: usize,
    end: usize,
    next: usize,
    source_len: usize,
    stage_limit: usize,
    manager_revision: u64,
}

struct PendingLine {
    tag: OutputTag,
    target: PageLineBinding,
    segment: Arc<PublishedDocumentSegment>,
    before: CursorBefore,
    progressed: bool,
    fragment: Option<UnitFragment>,
    next_line: u64,
    next_sentence: usize,
    completed: bool,
}

/// No guessed range, no implied end, no second queue. One original
/// resident line can own the existing preparation reservation at once.
#[allow(clippy::large_enum_variant)]
pub enum WindowReadingStep<'a> {
    Ready(FencedWindowPreparation<'a>),
    Demand(ClosedWindowDescriptor),
    Unknown { line: u64 },
}

#[must_use = "run or drop the original charged window preparation"]
pub struct FencedWindowPreparation<'a> {
    reader: &'a mut BoundDocumentReading,
    session: &'a ReadingSession,
    next: u64,
    next_sentence: usize,
    next_mark: u64,
    target: PageLineBinding,
    before: CursorBefore,
    segment: Arc<PublishedDocumentSegment>,
    render: DetachedRender,
    fragment: Option<UnitFragment>,
}

impl FencedWindowPreparation<'_> {
    pub fn run(self) -> Result<OutputTag, ErrorCode> {
        let marks = [SpeechMark {
            id: self.target.mark,
            byte_offset: 0,
        }];
        let piece = whole_window_piece(
            self.segment.buffer(),
            self.reader.unit,
            self.target.index,
            self.target.sentence.unwrap_or(0),
            self.target.mark,
        )?;
        if piece.binding != self.target {
            return Err(ErrorCode::Stale);
        }
        let mut fragment = self.fragment;
        let tag = if let Some(fragment) = fragment.as_mut() {
            if piece.bytes != fragment.source_len {
                return Err(ErrorCode::Stale);
            }
            let (tag, selected) = self.render.run_with_fragment(
                &self.session.origin,
                Priority::Reading,
                &piece.chunks,
                &marks,
                Some(FragmentRender {
                    plan: fragment.plan,
                    parts: piece.chunks,
                    from: fragment.from,
                    preflight_all: self.reader.whole.is_none(),
                }),
            )?;
            let selected = selected.ok_or(ErrorCode::Fault)?;
            fragment.start = selected.start;
            fragment.end = selected.end;
            fragment.next = selected.next;
            tag
        } else {
            self.render.run(
                &self.session.origin,
                Priority::Reading,
                &piece.chunks,
                &marks,
            )?
        };
        if let Some(fragment) = fragment {
            if self.reader.whole.is_none() {
                self.reader.whole = Some(WholeUnitProgress {
                    segment: self.segment.clone(),
                    plan: fragment.plan,
                    local_line: self.target.index,
                    offset: 0,
                    stage_limit: fragment.stage_limit,
                    manager_revision: fragment.manager_revision,
                });
            }
            // Producer position remains on the whole unit until actual
            // completion; no advance from preparation or start mark.
        } else {
            self.reader.next_line = Some(self.next);
            self.reader.next_sentence = self.next_sentence;
        }
        self.reader.next_mark = self.next_mark;
        self.reader.completed_window = None;
        self.reader.pending = Some(PendingLine {
            tag,
            target: self.target,
            segment: self.segment,
            before: self.before,
            progressed: false,
            fragment,
            next_line: self.next,
            next_sentence: self.next_sentence,
            completed: false,
        });
        Ok(tag)
    }
}

/// Share the existing borrowed Line/Paragraph/Sentence selection.
/// Only the complete admitted resident window is supplied, never a
/// transport fragment. One session-local mark per selected logical unit.
fn window_piece(
    buffer: &VirtualBuffer,
    unit: SayAllUnit,
    line: usize,
    sentence: usize,
    mark: u64,
) -> Result<ReadingPiece<'_>, ErrorCode> {
    let mut piece = reading_piece_from(buffer, unit, line, sentence, mark)?;
    piece.binding.mark = mark;
    piece.next_mark = mark.checked_add(1).ok_or(ErrorCode::Fault)?;
    Ok(piece)
}

// The same existing unit selector is used for both ordinary and
// continued resident units. Borrow all three sentence slices without
// flattening the whole sentence. No artificial boundary between them.
fn whole_window_piece(
    buffer: &VirtualBuffer,
    unit: SayAllUnit,
    line: usize,
    sentence: usize,
    mark: u64,
) -> Result<ReadingPiece<'_>, ErrorCode> {
    if unit == SayAllUnit::Sentence {
        return window_piece(buffer, unit, line, sentence, mark);
    }
    let (mut binding, next_line, source) = page_reading_piece(buffer, unit, line)?;
    binding.mark = mark;
    Ok(ReadingPiece {
        binding,
        chunks: [source, "", ""],
        next_line,
        next_sentence: 0,
        next_mark: mark.checked_add(1).ok_or(ErrorCode::Fault)?,
        bytes: source.len(),
    })
}

impl Drop for BoundDocumentReading {
    fn drop(&mut self) {
        // A lost producer cannot leave pending logical progress eligible.
        self.revocation.cancel();
    }
}

impl BoundDocumentReading {
    fn cursor_current(&self, cursor: &DocumentWindowCursor) -> bool {
        cursor.buffer.binding.ptr_eq(&Arc::downgrade(&self.binding))
            && !cursor.forms_mode_active
            && !cursor.virtual_off
            && cursor.active_modal_root.is_none()
            && cursor.selection.is_none()
    }

    /// Adopt a resident window at the reducer's original starting line.
    /// This initializes the existing cursor view, not spoken progress.
    /// Demand/Unknown must be resolved by the existing W3 owner first.
    pub fn initial_cursor(
        &mut self,
        port: &OutputPort,
        session: &ReadingSession,
        transaction: &DocumentTransaction,
        directory: &DocumentDirectory,
        ordinal: u64,
    ) -> Result<DocumentWindowCursor, ErrorCode> {
        self.initial_cursor_for_unit(
            port,
            session,
            transaction,
            directory,
            ordinal,
            SayAllUnit::Line,
        )
    }

    /// Start at the reducer's original line, with a fixed reading
    /// mode. Paragraph mode includes lines outside paragraphs as the
    /// legacy renderer does. Sentence mode starts with that line's
    /// first sentence; arbitrary in-line start anchors are not inferred.
    #[allow(clippy::too_many_arguments)]
    pub fn initial_cursor_for_unit(
        &mut self,
        port: &OutputPort,
        session: &ReadingSession,
        transaction: &DocumentTransaction,
        directory: &DocumentDirectory,
        ordinal: u64,
        unit: SayAllUnit,
    ) -> Result<DocumentWindowCursor, ErrorCode> {
        self.initialize_cursor(port, session, transaction, directory, ordinal, unit, None)
    }

    /// Start at the original reducer's exact logical UTF-8 position in
    /// an admitted resident line. This is not native-anchor resolution.
    /// The existing sentence selector chooses the containing sentence;
    /// unavailable previous-window context remains Partial, not a guess.
    #[allow(clippy::too_many_arguments)]
    pub fn initial_cursor_at_resident_offset(
        &mut self,
        port: &OutputPort,
        session: &ReadingSession,
        transaction: &DocumentTransaction,
        directory: &DocumentDirectory,
        ordinal: u64,
        global_utf8: u64,
        unit: SayAllUnit,
    ) -> Result<DocumentWindowCursor, ErrorCode> {
        self.initialize_cursor(
            port,
            session,
            transaction,
            directory,
            ordinal,
            unit,
            Some(global_utf8),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn initialize_cursor(
        &mut self,
        port: &OutputPort,
        session: &ReadingSession,
        transaction: &DocumentTransaction,
        directory: &DocumentDirectory,
        ordinal: u64,
        unit: SayAllUnit,
        global_utf8: Option<u64>,
    ) -> Result<DocumentWindowCursor, ErrorCode> {
        if self.plain_continuation.is_some()
            || self.plain_refetch.is_some()
            || self.next_line.is_some()
        {
            return Err(ErrorCode::Busy);
        }
        let ClosedLineLookup::Resident {
            segment,
            local_line,
        } = self.line(port, session, transaction, directory, ordinal)?
        else {
            return Err(ErrorCode::Partial);
        };
        let mut cursor = VirtualCursor::with_buffer(ResidentDocumentBuffer {
            segment,
            binding: Arc::downgrade(&self.binding),
        });
        let (start_line, sentence) = if let Some(global_utf8) = global_utf8 {
            let buffer: &VirtualBuffer = cursor.buffer.borrow();
            let position = cursor
                .buffer
                .segment
                .closed_position()
                .ok_or(ErrorCode::InvalidBoundary)?;
            let local = global_utf8
                .checked_sub(position.utf8)
                .and_then(|offset| usize::try_from(offset).ok())
                .ok_or(ErrorCode::InvalidBoundary)?;
            let line = buffer
                .lines
                .get(local_line)
                .ok_or(ErrorCode::InvalidBoundary)?;
            // The reducer supplies its original logical UTF-8 position.
            // Neither transport offsets nor guessed/provider offsets are
            // accepted; never silently round an invalid byte boundary.
            if local < line.start_offset
                || local > line.end_offset
                || local >= buffer.text.len()
                || !buffer.text.is_char_boundary(local)
                || buffer
                    .lines
                    .partition_point(|l| l.start_offset <= local)
                    .checked_sub(1)
                    != Some(local_line)
            {
                return Err(ErrorCode::InvalidBoundary);
            }
            let (line, sentence) = if unit == SayAllUnit::Sentence {
                sentence_start_in(buffer, local, position.lines == 0)?
            } else {
                (local_line, 0)
            };
            let start_line = position
                .lines
                .checked_add(u64::try_from(line).map_err(|_| ErrorCode::InvalidBoundary)?)
                .ok_or(ErrorCode::InvalidBoundary)?;
            cursor.move_to(local);
            (start_line, sentence)
        } else {
            cursor.move_to_line(local_line);
            (ordinal, 0)
        };
        // Recheck the actual original transfer after selecting the
        // bounded unit. Do not install a producer on a retired pin.
        self.check(port, session, transaction)?;
        self.unit = unit;
        self.next_line = Some(start_line);
        self.next_sentence = sentence;
        self.expected_cursor = Some(CursorBefore::capture(&cursor));
        Ok(cursor)
    }

    fn drained(&mut self, port: &OutputPort) -> Result<(), ErrorCode> {
        if let Some(pending) = &self.pending {
            let ledger = port.ledger()?;
            if ledger.entries.iter().any(|entry| entry.tag == pending.tag) {
                return Err(ErrorCode::Busy);
            }
            if !pending.progressed || (pending.fragment.is_some() && !pending.completed) {
                self.revocation.cancel();
                return Err(ErrorCode::Stale);
            }
            drop(ledger);
            self.pending = None;
        }
        Ok(())
    }

    /// Prepare exactly the next complete line. One pending unit until
    /// exact progress and terminal drain; no allocation of a page list.
    /// The worker has no native engine or cursor borrow.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_next_line<'a>(
        &'a mut self,
        port: &OutputPort,
        session: &'a ReadingSession,
        transaction: &DocumentTransaction,
        directory: &DocumentDirectory,
        cursor: &DocumentWindowCursor,
        manager: &TtsManager,
        route: Route,
        stage_limit: usize,
    ) -> Result<WindowReadingStep<'a>, ErrorCode> {
        self.check(port, session, transaction)?;
        self.drained(port)?;
        let ordinal = self.next_line.ok_or(ErrorCode::Partial)?;
        if !self.cursor_current(cursor)
            || !self
                .expected_cursor
                .as_ref()
                .is_some_and(|expected| expected.matches(cursor))
        {
            self.revocation.cancel();
            return Err(ErrorCode::Stale);
        }
        let (segment, local_line) = if let Some(whole) = &self.whole {
            (whole.segment.clone(), whole.local_line)
        } else {
            match self.line(port, session, transaction, directory, ordinal)? {
                ClosedLineLookup::Resident {
                    segment,
                    local_line,
                } => (segment, local_line),
                ClosedLineLookup::Demand(descriptor) => {
                    return Ok(WindowReadingStep::Demand(descriptor))
                }
                ClosedLineLookup::Unknown { line } => {
                    return Ok(WindowReadingStep::Unknown { line })
                }
            }
        };
        let preparation = manager.fenced_preparation(route, true, stage_limit)?;
        let mut fragment = None;
        let mut piece = whole_window_piece(
            segment.buffer(),
            self.unit,
            local_line,
            self.next_sentence,
            self.next_mark,
        )?;
        if self.whole.is_some() || piece.bytes > stage_limit {
            let (plan, offset) = if let Some(whole) = &self.whole {
                if whole.stage_limit != stage_limit
                    || whole.manager_revision != preparation.profile.manager_revision
                {
                    return Err(ErrorCode::Stale);
                }
                (whole.plan, whole.offset)
            } else {
                (
                    okur_core::pronounce::WholeUnitPlan::new_parts(
                        piece.chunks,
                        preparation.profile.processing,
                        preparation.dictionary,
                        stage_limit,
                    )?,
                    0,
                )
            };
            let (range, next) = plan
                .next_parts(piece.chunks, offset)?
                .ok_or(ErrorCode::Partial)?;
            fragment = Some(UnitFragment {
                plan,
                from: offset,
                start: range.start,
                end: range.end,
                next,
                source_len: piece.bytes,
                stage_limit,
                manager_revision: preparation.profile.manager_revision,
            });
            piece.chunks = okur_core::pronounce::WholeUnitPlan::slice_parts(piece.chunks, range)?;
        }
        let next = segment
            .closed_position()
            .ok_or(ErrorCode::InvalidBoundary)?
            .lines
            .checked_add(u64::try_from(piece.next_line).map_err(|_| ErrorCode::InvalidBoundary)?)
            .ok_or(ErrorCode::InvalidBoundary)?;
        let target = piece.binding;
        let next_sentence = piece.next_sentence;
        let next_mark = piece.next_mark;
        let marks = [SpeechMark {
            id: target.mark,
            byte_offset: 0,
        }];
        let before = CursorBefore::capture(cursor);
        let render = port.reserve_detached(
            &session.origin,
            Priority::Reading,
            &piece.chunks,
            &marks,
            preparation,
            &manager.dictionary,
            &manager.manager_revision,
            AdmissionPolicy {
                page_line: Some(target),
                document_window: true,
                completion_bound: fragment.is_some(),
                ..AdmissionPolicy::default()
            },
        )?;
        Ok(WindowReadingStep::Ready(FencedWindowPreparation {
            reader: self,
            session,
            next,
            next_sentence,
            next_mark,
            target,
            before,
            segment,
            render,
            fragment,
        }))
    }

    /// End is only an exact independently verified W3 end receipt plus
    /// sequentially committed progress, never Unknown or eviction.
    pub fn at_verified_end(
        &mut self,
        port: &OutputPort,
        session: &ReadingSession,
        transaction: &DocumentTransaction,
        directory: &DocumentDirectory,
        receipt: &ClosedEndReceipt,
    ) -> Result<bool, ErrorCode> {
        self.check(port, session, transaction)?;
        self.drained(port)?;
        directory
            .validate_end(transaction, receipt)
            .map_err(rejection)?;
        let end = receipt.coverage().position().lines;
        self.check(port, session, transaction)?;
        Ok(self.whole.is_none()
            && self.next_line == Some(end)
            && self.next_sentence == 0
            && self.has_progress)
    }
}

impl NativeProgressReceipt {
    /// Consume the actual retained mark only at the existing cursor's
    /// final mutation boundary. The old resident owner is dropped
    /// outside the ledger. No cursor movement on Busy/stale/lookup.
    pub fn acknowledge_window_line(
        &mut self,
        port: &OutputPort,
        reader: &mut BoundDocumentReading,
        session: &ReadingSession,
        transaction: &DocumentTransaction,
        cursor: &mut DocumentWindowCursor,
    ) -> Result<CallbackDisposition, ErrorCode> {
        self.acknowledge_window_line_at_boundary(port, reader, session, transaction, cursor, || {})
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn acknowledge_window_line_at_boundary(
        &mut self,
        port: &OutputPort,
        reader: &mut BoundDocumentReading,
        session: &ReadingSession,
        transaction: &DocumentTransaction,
        cursor: &mut DocumentWindowCursor,
        before_commit: impl FnOnce(),
    ) -> Result<CallbackDisposition, ErrorCode> {
        self.check(port)?;
        let NativeProgress::Mark(mark) = self.event else {
            return Err(ErrorCode::Unsupported);
        };
        // Reject routing errors before checking whether the original
        // authority retired. A different reader/transfer/cursor is
        // not evidence that this exact native operation is stale.
        if reader.revocation.id != session.id
            || !reader.revocation.owner.ptr_eq(&Arc::downgrade(&port.0))
            || !session.origin.owner.ptr_eq(&Arc::downgrade(&port.0))
            || !reader.binding.same_transfer(transaction)
            || !cursor
                .buffer
                .binding
                .ptr_eq(&Arc::downgrade(&reader.binding))
        {
            return Err(ErrorCode::Stale);
        }
        let pending = reader.pending.as_ref().ok_or(ErrorCode::Stale)?;
        if pending.tag != self.tag || pending.target.mark != mark || pending.progressed {
            return Ok(CallbackDisposition::InvalidOrder);
        }
        // Preserve exact Busy. A definitely stale original transfer
        // cannot advance any cursor, even if its pin remains resident.
        match reader.check(port, session, transaction) {
            Ok(()) => {}
            Err(ErrorCode::Stale) => {
                self.consume();
                return Ok(CallbackDisposition::Stale);
            }
            Err(error) => return Err(error),
        }
        let cursor_current = reader.cursor_current(cursor);
        let pending = reader.pending.as_mut().ok_or(ErrorCode::Stale)?;
        if !cursor_current
            || !pending
                .before
                .segment
                .ptr_eq(&Arc::downgrade(&cursor.buffer.segment))
            || pending.before.offset != cursor.offset
            || pending.before.node != cursor.current_node_id
        {
            reader.revocation.cancel();
            self.consume();
            return Ok(CallbackDisposition::Stale);
        }
        let mut ledger = port.ledger()?;
        let Some(index) = ledger
            .entries
            .iter()
            .position(|entry| entry.tag == self.tag)
        else {
            self.consume();
            return Ok(CallbackDisposition::Stale);
        };
        let entry = ledger.entries.get(index).ok_or(ErrorCode::Fault)?;
        if entry.page_line != Some(pending.target)
            || entry.stage != Stage::Started
            || entry.last_mark.is_some()
            || entry.preempted
            || entry.native_pitch.is_none()
            || !matches!(&entry.origin.authority, Authority::Reading { session: id, .. } if *id == session.id)
            || port.0.native_manager_owner.load(Ordering::Acquire) == 0
        {
            return Ok(CallbackDisposition::InvalidOrder);
        }
        before_commit();
        if !port.presentation_current(&ledger, &entry.origin, entry.priority)?
            || port.0.native_owner.load(Ordering::Acquire) != self.tag.id
        {
            drop(ledger);
            self.consume();
            return Ok(CallbackDisposition::Stale);
        }
        let entry = ledger.entries.get_mut(index).ok_or(ErrorCode::Fault)?;
        entry.last_mark = Some(mark);
        pending.progressed = true;
        if pending.fragment.is_some() {
            // Fragment start is genuine native progress but is not
            // whole-unit cursor progress.
            drop(ledger);
        } else {
            let old = install_progress_cursor(reader.unit, &reader.binding, pending, cursor);
            reader.expected_cursor = Some(CursorBefore::capture(cursor));
            reader.has_progress = true;
            drop(ledger);
            drop(old);
        }
        self.consume();
        Ok(CallbackDisposition::Current)
    }
}

fn install_progress_cursor(
    unit: SayAllUnit,
    binding: &Arc<DocumentReadingBinding>,
    pending: &PendingLine,
    cursor: &mut DocumentWindowCursor,
) -> ResidentDocumentBuffer {
    let old = std::mem::replace(
        &mut cursor.buffer,
        ResidentDocumentBuffer {
            segment: pending.segment.clone(),
            binding: Arc::downgrade(binding),
        },
    );
    match unit {
        SayAllUnit::Line => cursor.move_to_line(pending.target.index),
        SayAllUnit::Paragraph | SayAllUnit::Sentence => cursor.move_to(pending.target.offset),
    }
    old
}

impl ReleasedNativeDispatch {
    /// Route the original terminal of any bound window unit. Normal
    /// units retain their start-mark cursor semantics. For a fragmented
    /// whole unit only the final completed fragment commits its cursor.
    /// Busy retains the exact receipt without repeat speech.
    pub fn acknowledge_window_completion(
        &mut self,
        port: &OutputPort,
        reader: &mut BoundDocumentReading,
        session: &ReadingSession,
        transaction: &DocumentTransaction,
        cursor: &mut DocumentWindowCursor,
    ) -> Result<CallbackDisposition, ErrorCode> {
        self.acknowledge_window_completion_at_boundary(
            port,
            reader,
            session,
            transaction,
            cursor,
            || {},
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn acknowledge_window_completion_at_boundary(
        &mut self,
        port: &OutputPort,
        reader: &mut BoundDocumentReading,
        session: &ReadingSession,
        transaction: &DocumentTransaction,
        cursor: &mut DocumentWindowCursor,
        before_commit: impl FnOnce(),
    ) -> Result<CallbackDisposition, ErrorCode> {
        if self.acknowledged
            || !self.owner.ptr_eq(&Arc::downgrade(&port.0))
            || reader.revocation.id != session.id
            || !reader.revocation.owner.ptr_eq(&Arc::downgrade(&port.0))
            || !session.origin.owner.ptr_eq(&Arc::downgrade(&port.0))
            || !reader.binding.same_transfer(transaction)
            || !cursor
                .buffer
                .binding
                .ptr_eq(&Arc::downgrade(&reader.binding))
        {
            return Err(ErrorCode::Stale);
        }
        let pending = reader.pending.as_ref().ok_or(ErrorCode::Stale)?;
        if pending.tag != self.tag || pending.completed {
            return Err(ErrorCode::Stale);
        }
        let ordinary = pending.fragment.is_none();
        if !reader.cursor_current(cursor)
            || if ordinary {
                !reader
                    .expected_cursor
                    .as_ref()
                    .is_some_and(|expected| expected.matches(cursor))
            } else {
                !pending.before.matches(cursor)
            }
        {
            reader.revocation.cancel();
        }
        if ordinary {
            let disposition = port.callback_with_completion(
                self.tag,
                self.terminal.event(),
                false,
                true,
                before_commit,
                |entry| {
                    let pending = reader.pending.as_ref().ok_or(ErrorCode::Stale)?;
                    if !pending.progressed || entry.page_line != Some(pending.target) {
                        return Err(ErrorCode::Stale);
                    }
                    let anchor = mapped_window_anchor(
                        &reader.binding,
                        port,
                        transaction,
                        &cursor.buffer.segment,
                        cursor.offset,
                    )?;
                    reader.completed_window = anchor.map(|anchor| (self.tag, anchor));
                    Ok(())
                },
            )?;
            self.acknowledged = disposition != CallbackDisposition::InvalidOrder;
            return Ok(disposition);
        }
        let mut old_cursor = None;
        let mut old_whole = None;
        let disposition = port.callback_with_completion(
            self.tag,
            self.terminal.event(),
            false,
            false,
            before_commit,
            |entry| {
                let pending = reader.pending.as_mut().ok_or(ErrorCode::Stale)?;
                let fragment = pending.fragment.ok_or(ErrorCode::Stale)?;
                let whole = reader.whole.as_mut().ok_or(ErrorCode::Stale)?;
                if !pending.progressed
                    || entry.page_line != Some(pending.target)
                    || !entry.completion_bound
                    || !Arc::ptr_eq(&whole.segment, &pending.segment)
                    || whole.offset != fragment.from
                    || fragment.start < fragment.from
                    || fragment.next <= whole.offset
                    || whole.stage_limit != fragment.stage_limit
                    || whole.manager_revision != fragment.manager_revision
                {
                    return Err(ErrorCode::Stale);
                }
                if fragment.next == fragment.source_len {
                    let anchor = mapped_window_anchor(
                        &reader.binding,
                        port,
                        transaction,
                        &pending.segment,
                        pending.target.offset,
                    )?;
                    old_cursor = Some(install_progress_cursor(
                        reader.unit,
                        &reader.binding,
                        pending,
                        cursor,
                    ));
                    reader.expected_cursor = Some(CursorBefore::capture(cursor));
                    reader.has_progress = true;
                    reader.completed_window = anchor.map(|anchor| (self.tag, anchor));
                    reader.next_line = Some(pending.next_line);
                    reader.next_sentence = pending.next_sentence;
                    old_whole = reader.whole.take();
                } else {
                    whole.offset = fragment.next;
                }
                pending.completed = true;
                Ok(())
            },
        )?;
        // Actual pin destruction is outside the output ledger.
        drop(old_cursor);
        drop(old_whole);
        self.acknowledged = disposition != CallbackDisposition::InvalidOrder;
        Ok(disposition)
    }
}

// An independently admitted original mapping is optional for older
// resident providers. Unsupported stays absent, never guessed.
fn mapped_window_anchor(
    binding: &DocumentReadingBinding,
    port: &OutputPort,
    transaction: &DocumentTransaction,
    segment: &PublishedDocumentSegment,
    offset: usize,
) -> Result<Option<ClosedCursorAnchor>, ErrorCode> {
    match binding.pinned_cursor_anchor(&port.0.admission, transaction, segment, offset) {
        Ok(anchor) => Ok(Some(anchor)),
        Err(Rejection::Unsupported) => Ok(None),
        Err(error) => Err(rejection(error)),
    }
}
