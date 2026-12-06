//! Bounded semantic work over original admitted fragments. The caller must
//! establish that the occurrence is a plain paragraph in the existing
//! linearizer's context; this is not arbitrary role classification or speech
//! authority. The worker neither owns nor reconstructs a complete field.
use super::*;
use okur_core::linearize::{PlainLineProgress, PlainParagraphStream, WordBoundaryStream};
use okur_core::semantic_contract::{DocumentTextField, ObjectRef};

pub struct DocumentPlainFieldBuilder {
    state: Arc<TransferState>,
    sink: EventSink,
    object: ObjectRef,
    occurrence: u64,
    stream: PlainParagraphStream,
    words: WordBoundaryStream,
    output: Vec<u8>,
    raw_end: u64,
    normalized_end: u64,
    line: u64,
    current: Option<(Sequence, usize, usize)>,
    previous: Option<(Sequence, usize)>,
    finished: bool,
    failed: bool,
    ready: Option<ReadyPiece>,
    _lease: CacheLease,
}

#[derive(Clone, Copy)]
struct ReadyPiece {
    sequence: Sequence,
    record: usize,
    utf8_start: u64,
    line_ordinal: u64,
    written: usize,
    line_end: bool,
    fragment_done: bool,
    field_done: bool,
}

pub struct DocumentPlainPiece<'a> {
    /// Normalized logical offset, not a native offset or complete line.
    pub utf8_start: u64,
    pub line_ordinal: u64,
    pub text: &'a str,
    pub line_end: bool,
    pub fragment_done: bool,
    pub field_done: bool,
}

impl LinkedDocumentConsumer<'_> {
    /// Reserve actual output capacity and builder metadata before allocation.
    /// Input remains owned by the admitted page's original lease.
    pub fn reserve_plain_field(
        &self,
        object: ObjectRef,
        occurrence: u64,
        output_bytes: usize,
    ) -> Result<DocumentPlainFieldBuilder, Rejection> {
        self.transaction.state.validate(&self.transaction.sink)?;
        if !object.belongs_to(self.transaction.state.key.scope)
            || !(4..=DOCUMENT_PAGE_BYTES).contains(&output_bytes)
        {
            return Err(Rejection::InvalidChunk);
        }
        let charge = |capacity: usize| {
            capacity
                .checked_add(std::mem::size_of::<DocumentPlainFieldBuilder>())
                .and_then(|bytes| bytes.checked_add(32))
                .ok_or(Rejection::InvalidChunk)
        };
        let reserved = charge(output_bytes)?;
        let lease = CacheBudget::reserve(&self.transaction.state._lease.0, reserved)?;
        let mut output = Vec::new();
        output
            .try_reserve_exact(output_bytes)
            .map_err(|_| Rejection::WouldBlock)?;
        if charge(output.capacity())? > reserved {
            return Err(Rejection::InvalidChunk);
        }
        output.resize(output_bytes, 0);
        self.transaction.state.validate(&self.transaction.sink)?;
        Ok(DocumentPlainFieldBuilder {
            state: self.transaction.state.clone(),
            sink: self.transaction.sink.clone(),
            object,
            occurrence,
            stream: PlainParagraphStream::default(),
            words: WordBoundaryStream::default(),
            output,
            raw_end: 0,
            normalized_end: 0,
            line: 0,
            current: None,
            previous: None,
            finished: false,
            failed: false,
            ready: None,
            _lease: lease,
        })
    }
}

impl DocumentPlainFieldBuilder {
    /// Advance only over the same admitted fragment until fully consumed.
    /// Duplicate, wrong-occurrence, wrong-field and out-of-order input cannot
    /// advance the stream. No fabricated line break at a page boundary.
    pub fn next_piece(
        &mut self,
        page: &AdmittedDocumentPage,
        index: usize,
    ) -> Result<DocumentPlainPiece<'_>, Rejection> {
        if self.ready.is_none() {
            self.prepare_piece(page, index)?;
        }
        self.take_piece(page, index)
    }

    /// Same exact admitted piece, plus complete word ranges in the logical
    /// line's UTF-8 coordinates. No word text copy or unbounded word vector.
    /// The callback receives staging metadata only, never speech authority.
    pub fn next_piece_with_words(
        &mut self,
        page: &AdmittedDocumentPage,
        index: usize,
        emit: impl FnMut(u64, u64, u64),
    ) -> Result<DocumentPlainPiece<'_>, Rejection> {
        if self.ready.is_none() {
            self.prepare_piece(page, index)?;
        }
        self.take_piece_with_words(page, index, emit)
    }

    /// Work may be done off-engine before the final authority fence. A busy
    /// delivery leaves the prepared piece and original input position intact.
    pub fn prepare_piece(
        &mut self,
        page: &AdmittedDocumentPage,
        index: usize,
    ) -> Result<(), Rejection> {
        self.state.validate(&self.sink)?;
        if self.ready.is_some() {
            return Err(Rejection::WouldBlock);
        }
        if !Arc::ptr_eq(&self.state, page.state()) {
            return Err(Rejection::Stale);
        }
        if self.finished || self.failed {
            return Err(Rejection::InvalidChunk);
        }
        let (occurrence, fragment) = page.fragment_at(index)?;
        if occurrence != self.occurrence
            || fragment.object != self.object
            || fragment.field != DocumentTextField::Text
        {
            return Err(Rejection::InvalidChunk);
        }
        let sequence = page.header().sequence;
        let consumed = match self.current {
            Some((seq, record, consumed)) if seq == sequence && record == index => consumed,
            Some(_) => return Err(Rejection::InvalidChunk),
            None => {
                if fragment.utf8_start != self.raw_end
                    || self.previous.is_some_and(|(seq, record)| {
                        sequence.get() < seq.get() || (sequence == seq && index <= record)
                    })
                {
                    return Err(Rejection::InvalidChunk);
                }
                0
            }
        };
        let input = fragment
            .text
            .get(consumed..)
            .ok_or(Rejection::InvalidChunk)?;
        let PlainLineProgress {
            consumed: advanced,
            written,
            line_end,
            finished,
        } = match self.stream.push(input, fragment.last, &mut self.output) {
            Ok(progress) => progress,
            Err(_) => {
                self.failed = true;
                return Err(Rejection::Unsupported);
            }
        };
        let next_consumed = consumed
            .checked_add(advanced)
            .ok_or(Rejection::InvalidChunk)?;
        let fragment_done = next_consumed == fragment.text.len() && (!fragment.last || finished);
        if fragment_done {
            self.raw_end = fragment
                .utf8_start
                .checked_add(fragment.text.len() as u64)
                .ok_or(Rejection::InvalidChunk)?;
            self.current = None;
            self.previous = Some((sequence, index));
        } else {
            self.current = Some((sequence, index, next_consumed));
        }
        let utf8_start = self.normalized_end;
        self.normalized_end = self
            .normalized_end
            .checked_add(written as u64)
            .ok_or(Rejection::InvalidChunk)?;
        let line_ordinal = self.line;
        if line_end {
            self.line = self.line.checked_add(1).ok_or(Rejection::InvalidChunk)?;
        }
        self.finished = finished;
        self.ready = Some(ReadyPiece {
            sequence,
            record: index,
            utf8_start,
            line_ordinal,
            written,
            line_end,
            fragment_done,
            field_done: finished,
        });
        Ok(())
    }

    /// A prepared result is staging, not publication. Preserve it on Busy;
    /// stale/protected authority irrevocably discards it.
    pub fn take_piece(
        &mut self,
        page: &AdmittedDocumentPage,
        index: usize,
    ) -> Result<DocumentPlainPiece<'_>, Rejection> {
        self.take_piece_with_words(page, index, |_, _, _| {})
    }

    /// Deliver prepared word boundaries only after the same authority
    /// check as the original text piece. Busy preserves both scanner and
    /// piece state; retry never emits the same word twice.
    pub fn take_piece_with_words(
        &mut self,
        page: &AdmittedDocumentPage,
        index: usize,
        mut emit: impl FnMut(u64, u64, u64),
    ) -> Result<DocumentPlainPiece<'_>, Rejection> {
        if !Arc::ptr_eq(&self.state, page.state()) {
            return Err(Rejection::Stale);
        }
        let ready = self.ready.ok_or(Rejection::InvalidChunk)?;
        if ready.sequence != page.header().sequence || ready.record != index {
            return Err(Rejection::InvalidChunk);
        }
        match self.state.validate(&self.sink) {
            Ok(()) => {}
            Err(Rejection::WouldBlock) => return Err(Rejection::WouldBlock),
            Err(reason) => {
                self.ready = None;
                self.failed = true;
                return Err(reason);
            }
        }
        self.ready = None;
        let text = std::str::from_utf8(
            self.output
                .get(..ready.written)
                .ok_or(Rejection::InvalidChunk)?,
        )
        .map_err(|_| Rejection::InvalidChunk)?;
        if self
            .words
            .push(text, ready.line_end, |start, end| {
                emit(ready.line_ordinal, start, end)
            })
            .is_err()
        {
            self.failed = true;
            return Err(Rejection::InvalidChunk);
        }
        if ready.line_end {
            self.words = WordBoundaryStream::default();
        }
        Ok(DocumentPlainPiece {
            utf8_start: ready.utf8_start,
            line_ordinal: ready.line_ordinal,
            text,
            line_end: ready.line_end,
            fragment_done: ready.fragment_done,
            field_done: ready.field_done,
        })
    }
}
