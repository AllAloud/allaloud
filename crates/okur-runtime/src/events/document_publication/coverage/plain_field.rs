//! Bounded semantic work over original admitted fragments. The caller must
//! establish that the occurrence is a plain paragraph in the existing
//! linearizer's context; this is not arbitrary role classification or speech
//! authority. The worker neither owns nor reconstructs a complete field.
use super::*;
mod history;
pub use history::*;
use history::{FragmentCheckpoint, PieceCheckpoint, PlainHistory};
use okur_core::linearize::{PlainLineProgress, PlainParagraphStream, WordBoundaryStream};
use okur_core::semantic_contract::{DocumentFieldPresence, DocumentTextField, ObjectRef};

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
    line_start: u64,
    publication: Option<Publication>,
    fragment_checkpoint: Option<FragmentCheckpoint>,
    _lease: CacheLease,
}

#[derive(Clone, Copy)]
struct ReadyPiece {
    sequence: Sequence,
    record: usize,
    utf8_start: u64,
    line_ordinal: u64,
    written: usize,
    line_start: u64,
    raw_start: u64,
    raw_end: u64,
    line_end: bool,
    fragment_done: bool,
    field_done: bool,
    checkpoint: Option<PieceCheckpoint>,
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
            line_start: 0,
            publication: None,
            fragment_checkpoint: None,
            _lease: lease,
        })
    }

    /// Isolated oversized-field publication candidate: an actually admitted
    /// sole plain child of an unnamed document. No arbitrary rich classification, global document index or
    /// speech grant. The one-shot claim prevents a parallel publisher.
    pub fn reserve_published_plain_field(
        &self,
        page: &AdmittedDocumentPage,
        enter_index: usize,
        output_bytes: usize,
    ) -> Result<DocumentPlainFieldBuilder, Rejection> {
        self.reserve_published_plain_field_with_history(page, enter_index, output_bytes, 0)
    }

    /// The same exclusive publisher with bounded optional resident history.
    /// Capacity zero keeps the original streaming-only behavior.
    pub fn reserve_published_plain_field_with_history(
        &self,
        page: &AdmittedDocumentPage,
        enter_index: usize,
        output_bytes: usize,
        capacity: usize,
    ) -> Result<DocumentPlainFieldBuilder, Rejection> {
        if capacity > 256 {
            return Err(Rejection::InvalidChunk);
        }
        self.reserve_published_plain_field_with_replay_history(
            page,
            enter_index,
            output_bytes,
            capacity,
            capacity,
        )
    }

    /// Optional bounded replay metadata for two-pass logical unit reading.
    /// The resident owner limit stays at most 256; exact evicted
    /// checkpoints may remain in the same charged ledger up to the
    /// explicitly reserved metadata capacity. No guessed source ranges.
    pub fn reserve_published_plain_field_with_replay_history(
        &self,
        page: &AdmittedDocumentPage,
        enter_index: usize,
        output_bytes: usize,
        resident_capacity: usize,
        metadata_capacity: usize,
    ) -> Result<DocumentPlainFieldBuilder, Rejection> {
        if !Arc::ptr_eq(&self.transaction.state, page.state()) {
            return Err(Rejection::Stale);
        }
        let Some(DocumentPageRecord::Enter(enter)) = page.records().get(enter_index) else {
            return Err(Rejection::InvalidChunk);
        };
        let plain_header = |occurrence, object, role| {
            page.aom_headers().iter().any(|h| {
                h.occurrence == occurrence
                    && h.object == object
                    && h.node.role == role
                    && h.node.states == Default::default()
                    && h.node.attributes.is_empty()
                    && h.node.formatting.is_none()
                    && h.node.name.is_none()
                    && h.node.text.is_none()
                    && h.node.value.is_none()
                    && h.node.children.is_empty()
                    && h.node.level.is_none()
                    && h.node.value_min.is_none()
                    && h.node.value_max.is_none()
                    && h.node.value_now.is_none()
            })
        };
        let root = self.transaction.state.key.root.object;
        let single_child = enter.occurrence == 1
            && enter.parent_occurrence == Some(0)
            && enter.position.parent == Some(root)
            && enter.position.ordinal == 0
            && plain_header(0, root, okur_core::Role::Document)
            && page.records().iter().any(|record| {
                matches!(record, DocumentPageRecord::Enter(parent)
                if parent.occurrence == 0 && parent.position.object == root
                    && parent.known_children == Some(1)
                    && parent.fields.name == DocumentFieldPresence::Absent
                    && parent.fields.text == DocumentFieldPresence::Absent
                    && parent.fields.value == DocumentFieldPresence::Absent)
            });
        if !single_child
            || enter.known_children != Some(0)
            || enter.fields.text != DocumentFieldPresence::Present
            || enter.fields.name != DocumentFieldPresence::Absent
            || enter.fields.value != DocumentFieldPresence::Absent
            || !plain_header(
                enter.occurrence,
                enter.position.object,
                okur_core::Role::Paragraph,
            )
        {
            return Err(Rejection::Unsupported);
        }
        let mut builder =
            self.reserve_plain_field(enter.position.object, enter.occurrence, output_bytes)?;
        let history = PlainHistory::new(
            &self.transaction.state,
            resident_capacity,
            metadata_capacity,
        )?;
        self.transaction
            .state
            .publication_created
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| Rejection::InvalidChunk)?;
        builder.publication = Some(Publication {
            committed: PlainFieldProgress::default(),
            pending: None,
            history,
        });
        Ok(builder)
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
        if self.ready.is_some()
            || self.publication.as_ref().is_some_and(|p| {
                p.pending.is_some()
                    || p.history
                        .as_ref()
                        .is_some_and(|history| !history.can_append())
            })
        {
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
        // Snapshot the constant-size original linearizer state before
        // consuming anything. Hash the admitted fragment only once, even
        // when it produces thousands of tiny output pieces.
        let checkpoint = if self
            .publication
            .as_ref()
            .is_some_and(|p| p.history.is_some())
        {
            if self.current.is_none() {
                self.fragment_checkpoint = Some(FragmentCheckpoint::new(&fragment));
            }
            Some(PieceCheckpoint {
                fragment: self.fragment_checkpoint.ok_or(Rejection::InvalidChunk)?,
                consumed,
                output_bytes: self.output.len(),
                stream: self.stream,
                words: self.words,
            })
        } else {
            None
        };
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
        let line_start = self.line_start;
        if line_end {
            self.line = self.line.checked_add(1).ok_or(Rejection::InvalidChunk)?;
            self.line_start = self.normalized_end;
        }
        self.finished = finished;
        self.ready = Some(ReadyPiece {
            sequence,
            record: index,
            utf8_start,
            line_ordinal,
            written,
            line_start,
            raw_start: fragment
                .utf8_start
                .checked_add(consumed as u64)
                .ok_or(Rejection::InvalidChunk)?,
            raw_end: fragment
                .utf8_start
                .checked_add(next_consumed as u64)
                .ok_or(Rejection::InvalidChunk)?,
            line_end,
            fragment_done,
            field_done: finished,
            checkpoint,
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
        emit: impl FnMut(u64, u64, u64),
    ) -> Result<DocumentPlainPiece<'_>, Rejection> {
        if self.publication.is_some() {
            return Err(Rejection::Unsupported);
        }
        self.take_piece_inner(page, index, emit)
    }

    fn take_piece_inner(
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

struct Publication {
    committed: PlainFieldProgress,
    pending: Option<Arc<PublishedPlainPiece>>,
    history: Option<PlainHistory>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PlainFieldProgress {
    pub pieces: u64,
    pub raw_bytes: u64,
    pub normalized_bytes: u64,
    pub lines: u64,
    pub words: u64,
    pub final_sequence: Option<Sequence>,
}

impl PlainFieldProgress {
    fn appended(self, piece: &PublishedPlainPiece) -> Result<Self, Rejection> {
        let desc = piece.descriptor();
        if self.final_sequence.is_some()
            || desc.ordinal != self.pieces
            || desc.word_ordinal_start != self.words
            || desc.raw_start != self.raw_bytes
            || desc.raw_end < desc.raw_start
            || desc.utf8_start != self.normalized_bytes
            || desc.line_ordinal != self.lines
            || (desc.field_done && !desc.fragment_done)
        {
            return Err(Rejection::InvalidChunk);
        }
        Ok(Self {
            pieces: self.pieces.checked_add(1).ok_or(Rejection::InvalidChunk)?,
            raw_bytes: desc.raw_end,
            normalized_bytes: self
                .normalized_bytes
                .checked_add(piece.text().len() as u64)
                .ok_or(Rejection::InvalidChunk)?,
            lines: self
                .lines
                .checked_add(u64::from(desc.line_end))
                .ok_or(Rejection::InvalidChunk)?,
            words: self
                .words
                .checked_add(piece.words().len() as u64)
                .ok_or(Rejection::InvalidChunk)?,
            final_sequence: desc.field_done.then_some(desc.source_page.sequence),
        })
    }
}

/// Verified semantic totals for the restricted single-field document.
/// Does not prove independent provider exhaustion or authorize output.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PublishedPlainCoverage {
    key: DocumentTransferKey,
    progress: PlainFieldProgress,
    final_sequence: Sequence,
}
impl PublishedPlainCoverage {
    pub fn key(self) -> DocumentTransferKey {
        self.key
    }
    /// Structural end can occupy a later page than the field's final bytes.
    pub fn final_sequence(self) -> Sequence {
        self.final_sequence
    }
    pub fn progress(self) -> PlainFieldProgress {
        self.progress
    }
}

/// Immutable field-local piece, NOT a complete VirtualBuffer line. All
/// text/word offsets are normalized field or logical-line coordinates, not
/// native action targets. Original raw extent may be empty while flushing
/// buffered whitespace. Closed words may start in an earlier piece.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlainPieceDescriptor {
    pub object: ObjectRef,
    pub occurrence: u64,
    pub ordinal: u64,
    pub word_ordinal_start: u64,
    pub source_page: DocumentPageHeader,
    pub source_record: usize,
    pub raw_start: u64,
    pub raw_end: u64,
    /// Concatenated normalized field bytes, excluding line separators.
    pub utf8_start: u64,
    pub line_ordinal: u64,
    pub line_start: u64,
    pub line_end: bool,
    pub fragment_done: bool,
    pub field_done: bool,
}

pub struct PublishedPlainPiece {
    state: Arc<TransferState>,
    descriptor: PlainPieceDescriptor,
    text: String,
    words: Vec<(u64, u64)>,
    checkpoint: Option<PieceCheckpoint>,
    digest: [u8; 32],
    _lease: CacheLease,
}
impl PublishedPlainPiece {
    pub fn key(&self) -> DocumentTransferKey {
        self.state.key
    }
    pub fn descriptor(&self) -> PlainPieceDescriptor {
        self.descriptor
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn words(&self) -> &[(u64, u64)] {
        &self.words
    }
    pub fn charged_bytes(&self) -> usize {
        self._lease.bytes
    }
    pub fn validate(&self, transaction: &DocumentTransaction) -> Result<(), Rejection> {
        if !Arc::ptr_eq(&self.state, &transaction.state) {
            return Err(Rejection::Stale);
        }
        self.state.validate(&transaction.sink)
    }
}

impl DocumentPlainFieldBuilder {
    /// Prepare under the existing cache ledger and atomically hand off
    /// immutable ownership under the original C1/transfer fence. Busy
    /// preserves the exact pending piece, without re-reading or re-scanning
    /// source text. No new queue, resident directory or speech engine.
    pub fn publish_next_piece(
        &mut self,
        page: &AdmittedDocumentPage,
        index: usize,
    ) -> Result<Arc<PublishedPlainPiece>, Rejection> {
        if !Arc::ptr_eq(&self.state, page.state()) {
            return Err(Rejection::Stale);
        }
        let publication = self.publication.as_ref().ok_or(Rejection::Unsupported)?;
        if publication
            .history
            .as_ref()
            .is_some_and(|history| !history.can_append())
        {
            return Err(Rejection::WouldBlock);
        }
        if publication.pending.is_none() {
            if self.ready.is_none() {
                self.prepare_piece(page, index)?;
            }
            let ready = self.ready.ok_or(Rejection::InvalidChunk)?;
            if ready.sequence != page.header().sequence || ready.record != index {
                return Err(Rejection::InvalidChunk);
            }
            let word_ordinal_start = self
                .publication
                .as_ref()
                .ok_or(Rejection::Unsupported)?
                .committed
                .words;
            let ordinal = self
                .publication
                .as_ref()
                .ok_or(Rejection::Unsupported)?
                .committed
                .pieces;
            ordinal.checked_add(1).ok_or(Rejection::InvalidChunk)?;
            // At most one range per input byte plus one delayed scalar/open
            // word from the preceding piece; reserve actual vector capacity
            // before allocation. No whole logical word allocation.
            let count = ready
                .written
                .checked_add(2)
                .ok_or(Rejection::InvalidChunk)?;
            let charge = |text: usize, words: usize| {
                words
                    .checked_mul(std::mem::size_of::<(u64, u64)>())?
                    .checked_add(text)?
                    .checked_add(std::mem::size_of::<PublishedPlainPiece>())?
                    .checked_add(128)
            };
            let bytes = charge(ready.written, count).ok_or(Rejection::InvalidChunk)?;
            let lease = CacheBudget::reserve(&self.state._lease.0, bytes)?;
            let mut text = String::new();
            let mut words = Vec::new();
            text.try_reserve_exact(ready.written)
                .map_err(|_| Rejection::WouldBlock)?;
            words
                .try_reserve_exact(count)
                .map_err(|_| Rejection::WouldBlock)?;
            if charge(text.capacity(), words.capacity()).is_none_or(|n| n > bytes) {
                return Err(Rejection::InvalidChunk);
            }
            let mut overflow = false;
            let piece = self.take_piece_inner(page, index, |_, start, end| {
                if words.len() < words.capacity() {
                    words.push((start, end));
                } else {
                    overflow = true;
                }
            })?;
            text.push_str(piece.text);
            if overflow {
                self.failed = true;
                return Err(Rejection::InvalidChunk);
            }
            let digest = history::digest_content(&text, &words);
            let sealed = Arc::new(PublishedPlainPiece {
                state: self.state.clone(),
                descriptor: PlainPieceDescriptor {
                    object: self.object,
                    occurrence: self.occurrence,
                    ordinal,
                    word_ordinal_start,
                    source_page: page.header(),
                    source_record: index,
                    raw_start: ready.raw_start,
                    raw_end: ready.raw_end,
                    utf8_start: ready.utf8_start,
                    line_ordinal: ready.line_ordinal,
                    line_start: ready.line_start,
                    line_end: ready.line_end,
                    fragment_done: ready.fragment_done,
                    field_done: ready.field_done,
                },
                text,
                words,
                checkpoint: ready.checkpoint,
                digest,
                _lease: lease,
            });
            self.publication
                .as_mut()
                .ok_or(Rejection::Unsupported)?
                .pending = Some(sealed);
        }
        self.commit_published_piece(page, index)
    }

    fn commit_published_piece(
        &mut self,
        page: &AdmittedDocumentPage,
        index: usize,
    ) -> Result<Arc<PublishedPlainPiece>, Rejection> {
        let publication = self.publication.as_mut().ok_or(Rejection::Unsupported)?;
        let pending = publication
            .pending
            .as_ref()
            .ok_or(Rejection::InvalidChunk)?
            .clone();
        if pending.descriptor.source_page != page.header()
            || pending.descriptor.source_record != index
        {
            return Err(Rejection::InvalidChunk);
        }
        let committed = publication.committed.appended(&pending)?;
        let result = (|| {
            self.state.validate(&self.sink)?;
            let live = self
                .sink
                .live
                .try_read()
                .map_err(|_| Rejection::WouldBlock)?;
            validate_locked(
                &self.sink,
                &live,
                self.state.key,
                self.state.generation,
                self.state.epoch,
            )?;
            let _commit = self
                .state
                .commit
                .try_lock()
                .map_err(|_| Rejection::WouldBlock)?;
            if self.state.terminal.get().is_some() {
                return Err(Rejection::Stale);
            }
            if let Some(history) = &mut publication.history {
                history.append(&pending, publication.committed.words)?;
            }
            let piece = publication.pending.take().ok_or(Rejection::InvalidChunk)?;
            publication.committed = committed;
            Ok(piece)
        })();
        if matches!(result, Err(Rejection::Stale | Rejection::Protected)) {
            publication.pending = None;
            self.failed = true;
        }
        result
    }

    /// Only count committed immutable pieces. A staged or pending retry is
    /// never included, even though the normalization worker has advanced.
    pub fn published_progress(&self) -> Option<PlainFieldProgress> {
        self.publication.as_ref().map(|p| p.committed)
    }

    /// Bind field publication to the original accepted structural proof.
    /// This narrow shape has exactly two nodes and a single declared text
    /// field. Provider-end attestation remains a separate gate.
    pub fn published_coverage(
        &self,
        consumer: &LinkedDocumentConsumer<'_>,
    ) -> Result<PublishedPlainCoverage, Rejection> {
        let transaction = consumer.transaction();
        // Obtain proof from the actual original consumer, not a Copy proof
        // from an identically keyed but unrelated runtime.
        if !Arc::ptr_eq(&self.state, &transaction.state) {
            return Err(Rejection::Stale);
        }
        let structural = consumer.accepted_coverage()?;
        self.state.validate(&transaction.sink)?;
        let publication = self.publication.as_ref().ok_or(Rejection::Unsupported)?;
        let progress = publication.committed;
        let proof = structural.proof();
        if self.failed
            || !self.finished
            || self.ready.is_some()
            || publication.pending.is_some()
            || !transaction.declared_end()
            || progress
                .final_sequence
                .is_none_or(|seq| seq.get() > structural.final_sequence().get())
            || proof.key() != self.state.key
            || proof.nodes() != 2
            || proof.utf8_bytes() != progress.raw_bytes
            || self.raw_end != progress.raw_bytes
            || self.normalized_end != progress.normalized_bytes
            || self.line != progress.lines
        {
            return Err(Rejection::InvalidChunk);
        }
        Ok(PublishedPlainCoverage {
            key: self.state.key,
            progress,
            final_sequence: structural.final_sequence(),
        })
    }
}

/// Exact original end metadata for the sole plain-field document. It
/// establishes verified totals only, not resident history or output.
pub struct PublishedPlainEndReceipt {
    state: Arc<TransferState>,
    coverage: PublishedPlainCoverage,
    _lease: CacheLease,
}

impl PublishedPlainEndReceipt {
    pub fn coverage(&self) -> PublishedPlainCoverage {
        self.coverage
    }

    pub fn validate(&self, transaction: &DocumentTransaction) -> Result<(), Rejection> {
        if !Arc::ptr_eq(&self.state, &transaction.state) {
            return Err(Rejection::Stale);
        }
        self.state.validate(&transaction.sink)
    }
}

impl DocumentPlainFieldBuilder {
    pub fn confirm_published_provider_end(
        &self,
        consumer: &LinkedDocumentConsumer<'_>,
        observation: ClosedProviderEndObservation,
    ) -> Result<PublishedPlainEndReceipt, Rejection> {
        let coverage = self.published_coverage(consumer)?;
        let lease = consumer.transaction().confirm_observed_end(
            observation,
            coverage.final_sequence(),
            2,
            coverage.progress().raw_bytes,
            std::mem::size_of::<PublishedPlainEndReceipt>() + 32,
        )?;
        Ok(PublishedPlainEndReceipt {
            state: self.state.clone(),
            coverage,
            _lease: lease,
        })
    }
}

impl Drop for DocumentPlainFieldBuilder {
    fn drop(&mut self) {
        if self.publication.as_ref().is_some_and(|p| {
            self.failed || p.pending.is_some() || p.committed.final_sequence.is_none()
        }) {
            self.state.terminate(DocumentTerminal::Cancelled);
        }
    }
}
