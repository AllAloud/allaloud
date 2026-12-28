//! Bounded incremental read-all experiment. Caller supplies bytes from the
//! original revision-bound source; no I/O, native speech, new scheduler or
//! unbounded document storage. A fragment owns a small reusable copy, with
//! absolute original coordinates and an explicit bounded leading-neutral policy.
use super::{
    decision, Evidence, Hint, Language, Literal, Mode, Offset, Profile, Provenance, Run, Span,
    MAX_FRAGMENT_BYTES, MAX_HINTS, MAX_RUNS, MAX_UNIT_BYTES,
};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    Ordinary,
    Protected,
    Unknown,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    NeedInput,
    Fragment,
    Done,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentError {
    Redacted,
    Bypass,
    InvalidProfile,
    InvalidManual,
    InvalidHint,
    ConflictingHints,
    InvalidLiteral,
    TooManyHints,
    StaleOwner,
    Cancelled,
    AfterEof,
    BufferFull,
    InvalidUtf8,
    InvalidBoundary { utf8: usize },
    OversizedGrapheme { offset: Offset },
    OffsetOverflow,
}
#[derive(Debug)]
pub struct DocumentFragment {
    pub text: String,
    pub runs: Vec<Run>,
    pub start: Offset,
    pub end: Offset,
    pub source_revision: u64,
    pub profile_generation: u64,
    /// Initial neutral prefix exhausted bounded lookahead and explicitly used
    /// the configured default. This is not a language-recognition claim.
    pub bounded_initial_default: bool,
}
impl Default for DocumentFragment {
    fn default() -> Self {
        Self {
            text: String::with_capacity(MAX_FRAGMENT_BYTES),
            runs: Vec::with_capacity(MAX_RUNS),
            start: Offset::default(),
            end: Offset::default(),
            source_revision: 0,
            profile_generation: 0,
            bounded_initial_default: false,
        }
    }
}
pub struct DocumentPlanner<'a> {
    profile: Profile<'a>,
    hints: &'a [Hint],
    literals: &'a [Literal],
    manual: Option<Language>,
    revision: u64,
    buffer: Vec<u8>,
    head: usize,
    validated: usize,
    leading_scanned: usize,
    eof: bool,
    cancelled: bool,
    offset: Offset,
    leading: Option<Language>,
    previous: Option<Language>,
    bounded_initial_default: bool,
}
impl<'a> DocumentPlanner<'a> {
    pub fn new(
        admission: Admission,
        profile: Profile<'a>,
        hints: &'a [Hint],
        literals: &'a [Literal],
        revision: u64,
        manual: Option<Language>,
    ) -> Result<Self, DocumentError> {
        if admission != Admission::Ordinary {
            return Err(DocumentError::Redacted);
        }
        if profile.mode == Mode::Off {
            return Err(DocumentError::Bypass);
        }
        if revision == 0
            || profile.generation == 0
            || profile.default.index().is_none()
            || profile.fallback.is_some_and(|l| l.index().is_none())
        {
            return Err(DocumentError::InvalidProfile);
        }
        if manual.is_some_and(|l| l.index().is_none()) {
            return Err(DocumentError::InvalidManual);
        }
        if hints.len() > MAX_HINTS || literals.len() > MAX_HINTS {
            return Err(DocumentError::TooManyHints);
        }
        for (i, h) in hints.iter().enumerate() {
            if h.revision != revision || h.lang == Language::Unknown || h.start_utf8 >= h.end_utf8 {
                return Err(DocumentError::InvalidHint);
            }
            if hints.iter().skip(i + 1).any(|k| {
                h.provenance == k.provenance
                    && h.lang != k.lang
                    && h.start_utf8 < k.end_utf8
                    && k.start_utf8 < h.end_utf8
            }) {
                return Err(DocumentError::ConflictingHints);
            }
        }
        if literals.iter().any(|l| l.start_utf8 >= l.end_utf8) {
            return Err(DocumentError::InvalidLiteral);
        }
        Ok(Self {
            profile,
            hints,
            literals,
            manual,
            revision,
            buffer: Vec::with_capacity(MAX_UNIT_BYTES),
            head: 0,
            validated: 0,
            leading_scanned: 0,
            eof: false,
            cancelled: false,
            offset: Offset::default(),
            leading: None,
            previous: None,
            bounded_initial_default: false,
        })
    }
    pub fn offset(&self) -> Offset {
        self.offset
    }
    pub fn room(&self) -> usize {
        MAX_UNIT_BYTES - (self.buffer.len() - self.head)
    }
    pub fn buffered_bytes(&self) -> usize {
        self.buffer.len() - self.head
    }
    pub fn buffer_capacity(&self) -> usize {
        self.buffer.capacity()
    }
    pub fn cancel(&mut self) {
        self.cancelled = true;
        self.buffer.fill(0);
        self.buffer.clear();
        self.head = 0;
        self.validated = 0;
    }
    fn check(&self, revision: u64, generation: u64) -> Result<(), DocumentError> {
        if self.cancelled {
            return Err(DocumentError::Cancelled);
        }
        if revision != self.revision || generation != self.profile.generation {
            return Err(DocumentError::StaleOwner);
        }
        Ok(())
    }
    /// Transactional feed. Invalid complete UTF-8 and an incomplete final scalar
    /// are rejected without consuming the newly supplied bytes. All transport
    /// chunk boundaries, including those inside a scalar or EGC, are allowed.
    pub fn feed(
        &mut self,
        revision: u64,
        generation: u64,
        bytes: &[u8],
        eof: bool,
    ) -> Result<(), DocumentError> {
        self.check(revision, generation)?;
        if self.eof {
            return Err(DocumentError::AfterEof);
        }
        if bytes.len() > self.room() {
            return Err(DocumentError::BufferFull);
        }
        if self.head > 0 && self.buffer.len() + bytes.len() > MAX_UNIT_BYTES {
            let len = self.buffer.len() - self.head;
            self.buffer.copy_within(self.head.., 0);
            self.buffer
                .get_mut(len..)
                .ok_or(DocumentError::InvalidUtf8)?
                .fill(0);
            self.buffer.truncate(len);
            self.validated -= self.head;
            self.head = 0;
        }
        let old = self.buffer.len();
        self.buffer.extend_from_slice(bytes);
        match std::str::from_utf8(
            self.buffer
                .get(self.validated..)
                .ok_or(DocumentError::InvalidUtf8)?,
        ) {
            Ok(_) => self.validated = self.buffer.len(),
            Err(e) if e.error_len().is_none() && !eof => self.validated += e.valid_up_to(),
            Err(_) => {
                self.buffer
                    .get_mut(old..)
                    .ok_or(DocumentError::InvalidUtf8)?
                    .fill(0);
                self.buffer.truncate(old);
                return Err(DocumentError::InvalidUtf8);
            }
        }
        self.eof = eof;
        Ok(())
    }
    fn boundary(&self, start: usize, end: usize) -> Result<(), DocumentError> {
        let inside = |p| start < p && p < end;
        if self
            .hints
            .iter()
            .any(|h| inside(h.start_utf8) || inside(h.end_utf8))
            || self
                .literals
                .iter()
                .any(|l| inside(l.start_utf8) || inside(l.end_utf8))
        {
            return Err(DocumentError::InvalidBoundary { utf8: start });
        }
        Ok(())
    }
    fn finish_boundary(&self, end: usize) -> Result<(), DocumentError> {
        if self.hints.iter().any(|h| h.end_utf8 > end)
            || self.literals.iter().any(|l| l.end_utf8 > end)
        {
            return Err(DocumentError::InvalidBoundary { utf8: end });
        }
        Ok(())
    }
    /// Consume only proven complete EGCs. The last cluster remains buffered
    /// until a later scalar establishes its boundary or true EOF. Ordinary
    /// read-all batches wait for 4 KiB or EOF, avoiding per-byte rescans.
    pub fn next_fragment(
        &mut self,
        revision: u64,
        generation: u64,
        out: &mut DocumentFragment,
        mut emit: impl FnMut(Span),
    ) -> Result<Status, DocumentError> {
        out.text.clear();
        out.runs.clear();
        out.start = self.offset;
        out.end = self.offset;
        out.source_revision = self.revision;
        out.profile_generation = self.profile.generation;
        out.bounded_initial_default = false;
        self.check(revision, generation)?;
        let buffered = self.buffered_bytes();
        if buffered == 0 {
            if self.eof {
                self.finish_boundary(self.offset.utf8)?;
                return Ok(Status::Done);
            }
            return Ok(Status::NeedInput);
        }
        if !self.eof && buffered < MAX_FRAGMENT_BYTES {
            return Ok(Status::NeedInput);
        }
        let valid = std::str::from_utf8(
            self.buffer
                .get(self.head..self.validated)
                .ok_or(DocumentError::InvalidUtf8)?,
        )
        .map_err(|_| DocumentError::InvalidUtf8)?;
        if self.eof {
            self.finish_boundary(
                self.offset
                    .utf8
                    .checked_add(valid.len())
                    .ok_or(DocumentError::OffsetOverflow)?,
            )?;
        }
        let safe = if self.eof {
            valid.len()
        } else {
            valid
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        };
        if safe == 0 {
            if valid.len() > MAX_FRAGMENT_BYTES {
                return Err(DocumentError::OversizedGrapheme {
                    offset: self.offset,
                });
            }
            return Ok(Status::NeedInput);
        }
        // Bounded initial lookahead happens only when no supported route has
        // been admitted yet. Refuse to fabricate certainty; on full window
        // default routing of neutral text is explicit and recorded.
        if self.leading.is_none() {
            let mut found = None;
            for (i, g) in valid
                .get(self.leading_scanned..safe)
                .ok_or(DocumentError::InvalidUtf8)?
                .grapheme_indices(true)
            {
                let i = i + self.leading_scanned;
                let a = self
                    .offset
                    .utf8
                    .checked_add(i)
                    .ok_or(DocumentError::OffsetOverflow)?;
                let e = a
                    .checked_add(g.len())
                    .ok_or(DocumentError::OffsetOverflow)?;
                self.boundary(a, e)?;
                let d = decision(self.profile, self.hints, self.literals, self.manual, a, g);
                if let Some(l) = d.wanted.filter(|l| l.index().is_some()) {
                    found = Some(l);
                    break;
                }
            }
            if let Some(l) = found {
                self.leading = Some(l);
            } else if self.eof {
                self.leading = Some(
                    self.hints
                        .iter()
                        .find(|h| h.provenance == Provenance::Inherited && h.lang.index().is_some())
                        .map_or(self.profile.default, |h| h.lang),
                );
            } else if buffered == MAX_UNIT_BYTES {
                self.leading = Some(self.profile.default);
                self.bounded_initial_default = true;
            } else {
                self.leading_scanned = safe;
                return Ok(Status::NeedInput);
            }
        }
        out.bounded_initial_default = self.bounded_initial_default;
        let mut consumed = 0;
        let mut pos = self.offset;
        let mut pending: Option<Span> = None;
        let mut previous = self.previous;
        for (i, g) in valid
            .get(..safe)
            .ok_or(DocumentError::InvalidUtf8)?
            .grapheme_indices(true)
        {
            if g.len() > MAX_FRAGMENT_BYTES {
                if consumed == 0 {
                    return Err(DocumentError::OversizedGrapheme { offset: pos });
                }
                break;
            }
            if consumed + g.len() > MAX_FRAGMENT_BYTES {
                break;
            }
            let a = self
                .offset
                .utf8
                .checked_add(i)
                .ok_or(DocumentError::OffsetOverflow)?;
            let e = a
                .checked_add(g.len())
                .ok_or(DocumentError::OffsetOverflow)?;
            if let Err(err) = self.boundary(a, e) {
                if consumed == 0 {
                    return Err(err);
                }
                break;
            }
            let end = Offset {
                utf8: e,
                scalar: pos
                    .scalar
                    .checked_add(g.chars().count())
                    .ok_or(DocumentError::OffsetOverflow)?,
                utf16: pos
                    .utf16
                    .checked_add(g.encode_utf16().count())
                    .ok_or(DocumentError::OffsetOverflow)?,
            };
            let d = decision(self.profile, self.hints, self.literals, self.manual, a, g);
            let route = self.profile.resolve(
                d.wanted
                    .unwrap_or(previous.or(self.leading).unwrap_or(self.profile.default)),
            );
            let same = out
                .runs
                .last()
                .is_some_and(|r| r.effective == route.effective);
            if !same && out.runs.len() == MAX_RUNS {
                break;
            }
            if let Some(span) = pending
                .as_mut()
                .filter(|s| s.hypothesis == d.lang && s.evidence == d.evidence && s.route == route)
            {
                span.end = end;
            } else {
                if let Some(span) = pending.take() {
                    emit(span);
                }
                pending = Some(Span {
                    start: pos,
                    end,
                    hypothesis: d.lang,
                    evidence: d.evidence,
                    route,
                });
            }
            if let Some(run) = out
                .runs
                .last_mut()
                .filter(|r| r.effective == route.effective)
            {
                run.end = end;
            } else {
                out.runs.push(Run {
                    start: pos,
                    end,
                    effective: route.effective,
                });
            }
            if d.lang.index().is_some()
                && !matches!(
                    d.evidence,
                    Evidence::Neutral | Evidence::Literal | Evidence::MetadataDefault
                )
            {
                previous = d.wanted;
            }
            out.text.push_str(g);
            consumed += g.len();
            pos = end;
        }
        if let Some(span) = pending {
            emit(span);
        }
        if consumed == 0 {
            return Ok(Status::NeedInput);
        }
        // The emitted copy is explicitly bounded and owned only by the caller.
        self.buffer
            .get_mut(self.head..self.head + consumed)
            .ok_or(DocumentError::InvalidUtf8)?
            .fill(0);
        self.head += consumed;
        self.offset = pos;
        self.previous = previous;
        out.end = pos;
        Ok(Status::Fragment)
    }
}

impl Drop for DocumentPlanner<'_> {
    fn drop(&mut self) {
        // Best-effort clearing of retained input; the caller owns and must
        // retire/clear its emitted fragment and any native backing.
        self.cancel();
    }
}
