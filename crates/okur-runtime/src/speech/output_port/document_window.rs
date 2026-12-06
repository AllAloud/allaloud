//! W2/W3 common review patch, requiring W3 94a31455 or its reviewed successor.
//! This attaches the actual original transfer binding, not a replacement
//! document model. The existing host/reducer owns the semantic cursor.
use super::*;
use crate::events::document_publication::{
    ClosedEndReceipt, ClosedLineLookup, ClosedRefetchRequest, ClosedWindowDescriptor,
    DocumentDirectory, DocumentReadingBinding, DocumentReadingOrigin, DocumentTransaction,
    PublishedDocumentSegment,
};
use crate::speech::TtsManager;
use okur_core::semantic_contract::{DocumentAdmissionError as Rejection, DocumentTerminal};
use okur_core::{VirtualBuffer, VirtualCursor};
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
    next_line: Option<u64>,
    last_progress: Option<u64>,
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
            next_line: None,
            last_progress: None,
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

struct PendingLine {
    tag: OutputTag,
    ordinal: u64,
    target: PageLineBinding,
    segment: Arc<PublishedDocumentSegment>,
    before: CursorBefore,
    progressed: bool,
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
    ordinal: u64,
    next: u64,
    target: PageLineBinding,
    before: CursorBefore,
    segment: Arc<PublishedDocumentSegment>,
    render: DetachedRender,
}

impl FencedWindowPreparation<'_> {
    pub fn run(self) -> Result<OutputTag, ErrorCode> {
        let line = self
            .segment
            .buffer()
            .lines
            .get(self.target.index)
            .ok_or(ErrorCode::Stale)?;
        let marks = [SpeechMark {
            id: self.target.mark,
            byte_offset: 0,
        }];
        let tag = self.render.run(
            &self.session.origin,
            Priority::Reading,
            &[&line.speech],
            &marks,
        )?;
        self.reader.next_line = Some(self.next);
        self.reader.pending = Some(PendingLine {
            tag,
            ordinal: self.ordinal,
            target: self.target,
            segment: self.segment,
            before: self.before,
            progressed: false,
        });
        Ok(tag)
    }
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

    fn cursor_at_line(cursor: &DocumentWindowCursor, ordinal: u64) -> bool {
        let Some(local) = cursor
            .buffer
            .segment
            .closed_position()
            .and_then(|p| ordinal.checked_sub(p.lines))
            .and_then(|n| usize::try_from(n).ok())
        else {
            return false;
        };
        cursor
            .buffer
            .segment
            .buffer()
            .lines
            .get(local)
            .is_some_and(|line| {
                line.line_index == local
                    && cursor.offset == line.start_offset
                    && cursor.current_node_id == Some(line.node_id)
            })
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
        if self.next_line.is_some() {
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
        cursor.move_to_line(local_line);
        self.next_line = Some(ordinal);
        Ok(cursor)
    }

    fn drained(&mut self, port: &OutputPort) -> Result<(), ErrorCode> {
        if let Some(pending) = &self.pending {
            let ledger = port.ledger()?;
            if ledger.entries.iter().any(|entry| entry.tag == pending.tag) {
                return Err(ErrorCode::Busy);
            }
            if !pending.progressed {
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
            || !Self::cursor_at_line(cursor, self.last_progress.unwrap_or(ordinal))
        {
            self.revocation.cancel();
            return Err(ErrorCode::Stale);
        }
        let (segment, local_line) =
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
            };
        let line = segment
            .buffer()
            .lines
            .get(local_line)
            .ok_or(ErrorCode::InvalidBoundary)?;
        if line.line_index != local_line
            || !segment.buffer().text.is_char_boundary(line.start_offset)
        {
            return Err(ErrorCode::InvalidBoundary);
        }
        let next = ordinal.checked_add(1).ok_or(ErrorCode::Fault)?;
        let target = PageLineBinding {
            index: local_line,
            offset: line.start_offset,
            node: line.node_id,
            mark: next,
            paragraph: None,
            sentence: None,
        };
        let marks = [SpeechMark {
            id: target.mark,
            byte_offset: 0,
        }];
        let before = CursorBefore {
            segment: Arc::downgrade(&cursor.buffer.segment),
            offset: cursor.offset,
            node: cursor.current_node_id,
        };
        let render = port.reserve_detached(
            &session.origin,
            Priority::Reading,
            &[&line.speech],
            &marks,
            manager.fenced_preparation(route, true, stage_limit)?,
            &manager.dictionary,
            &manager.manager_revision,
            AdmissionPolicy {
                page_line: Some(target),
                document_window: true,
                ..AdmissionPolicy::default()
            },
        )?;
        Ok(WindowReadingStep::Ready(FencedWindowPreparation {
            reader: self,
            session,
            ordinal,
            next,
            target,
            before,
            segment,
            render,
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
        Ok(self.next_line == Some(end)
            && self.last_progress.and_then(|n| n.checked_add(1)) == Some(end))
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
        if pending.tag != self.tag || pending.target.mark != mark || pending.progressed {
            return Ok(CallbackDisposition::InvalidOrder);
        }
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
        let old = std::mem::replace(
            &mut cursor.buffer,
            ResidentDocumentBuffer {
                segment: pending.segment.clone(),
                binding: Arc::downgrade(&reader.binding),
            },
        );
        cursor.move_to_line(pending.target.index);
        pending.progressed = true;
        reader.last_progress = Some(pending.ordinal);
        drop(ledger);
        drop(old);
        self.consume();
        Ok(CallbackDisposition::Current)
    }
}
