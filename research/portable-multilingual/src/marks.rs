//! Portable experiment: exact registered source marks through presentation
//! replacements, generated labels, and XML escaping. No native API or owner
//! scheduler. Native callback coordinate semantics must be qualified separately.
use super::{Offset, Sensitivity, MAX_FRAGMENT_BYTES, MAX_UNIT_BYTES};
use unicode_segmentation::UnicodeSegmentation;

pub const MAX_MARKS: usize = 64;
pub const MAX_TRANSFORMS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    PlainText,
    XmlEscapedText,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Affinity {
    Exact,
    BeforeGenerated,
    AfterGenerated,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarkRequest {
    pub id: u32,
    pub source_utf8: usize,
    pub affinity: Affinity,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit<'a> {
    Replace {
        start: usize,
        end: usize,
        text: &'a str,
    },
    Generate {
        at: usize,
        text: &'a str,
    },
}
impl Edit<'_> {
    fn start(&self) -> usize {
        match *self {
            Self::Replace { start, .. } => start,
            Self::Generate { at, .. } => at,
        }
    }
    fn end(&self) -> usize {
        match *self {
            Self::Replace { end, .. } => end,
            Self::Generate { at, .. } => at,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Owner {
    pub session: u64,
    pub utterance: u64,
    pub output_epoch: u64,
    pub source_revision: u64,
    pub profile_generation: u64,
    pub manager_generation: u64,
    pub child_stream: u64,
    pub child_ordinal: u32,
}
impl Owner {
    fn valid_parent(self) -> bool {
        self.session != 0
            && self.utterance != 0
            && self.output_epoch != 0
            && self.source_revision != 0
            && self.profile_generation != 0
            && self.manager_generation != 0
    }
    fn valid(self) -> bool {
        self.valid_parent() && self.child_stream != 0
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MappedMark {
    pub id: u32,
    pub source: Offset,
    pub prepared: Offset,
    pub payload: Offset,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapError {
    Redacted,
    InvalidOwner,
    SourceTooLarge,
    TooManyMarks,
    TooManyTransforms,
    InvalidBoundary,
    DuplicateMark,
    OutOfOrderMark,
    OverlappingEdit,
    InteriorOfReplacement,
    AmbiguousBoundary,
    InvalidChar,
    OutputTooLarge,
}
#[derive(Debug)]
pub struct Mapping {
    owner: Owner,
    source_bytes: usize,
    prepared: String,
    payload: String,
    marks: Vec<MappedMark>,
    format: Format,
}
impl Mapping {
    pub fn prepared(&self) -> &str {
        &self.prepared
    }
    pub fn payload(&self) -> &str {
        &self.payload
    }
    pub fn marks(&self) -> &[MappedMark] {
        &self.marks
    }
    pub fn owner(&self) -> Owner {
        self.owner
    }
    pub fn source_bytes(&self) -> usize {
        self.source_bytes
    }
    pub fn format(&self) -> Format {
        self.format
    }
    /// Backing capacity only: the actual shared runtime must charge retained
    /// outputs and any additional native buffers under the original owner.
    pub fn backing_bytes(&self) -> usize {
        self.prepared.capacity()
            + self.payload.capacity()
            + self.marks.capacity() * std::mem::size_of::<MappedMark>()
    }
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Both {
    prepared: Offset,
    payload: Offset,
}
fn coords(s: &str) -> Offset {
    Offset::default().advance(s)
}
fn add(a: Offset, b: Offset) -> Offset {
    Offset {
        utf8: a.utf8 + b.utf8,
        scalar: a.scalar + b.scalar,
        utf16: a.utf16 + b.utf16,
    }
}
fn escaped(ch: char) -> Option<&'static str> {
    match ch {
        '&' => Some("&amp;"),
        '<' => Some("&lt;"),
        '>' => Some("&gt;"),
        '"' => Some("&quot;"),
        '\'' => Some("&apos;"),
        _ => None,
    }
}
fn valid_char(ch: char) -> bool {
    // Conservatively reject C0 controls other than whitespace, NUL, and XML
    // 1.0 forbidden U+FFFE/U+FFFF. Do not invent or normalize source text.
    matches!(ch, '\t' | '\n' | '\r') || (ch >= '\u{20}' && !matches!(ch, '\u{fffe}' | '\u{ffff}'))
}
fn measure(text: &str, format: Format) -> Result<Both, MapError> {
    let mut payload = Offset::default();
    for c in text.chars() {
        if !valid_char(c) {
            return Err(MapError::InvalidChar);
        }
        if format == Format::XmlEscapedText {
            if let Some(e) = escaped(c) {
                payload = payload.advance(e);
                continue;
            }
        }
        payload = add(
            payload,
            Offset {
                utf8: c.len_utf8(),
                scalar: 1,
                utf16: c.len_utf16(),
            },
        );
        if payload.utf8 > MAX_UNIT_BYTES {
            return Err(MapError::OutputTooLarge);
        }
    }
    Ok(Both {
        prepared: coords(text),
        payload,
    })
}
fn plus(a: Both, b: Both) -> Both {
    Both {
        prepared: add(a.prepared, b.prepared),
        payload: add(a.payload, b.payload),
    }
}
#[derive(Debug, Clone, Copy, Default)]
struct Candidate {
    before: Option<Both>,
    after: Option<Both>,
}
impl Candidate {
    fn add(&mut self, c: Both) {
        // Segments are emitted in order, so earliest and latest witnesses
        // capture all boundary ambiguity, including several generated labels.
        if self.before.is_none() {
            self.before = Some(c);
        }
        self.after = Some(c);
    }
    fn resolve(&self, affinity: Affinity) -> Result<Both, MapError> {
        let a = self.before.ok_or(MapError::InteriorOfReplacement)?;
        let b = self.after.ok_or(MapError::InteriorOfReplacement)?;
        match affinity {
            Affinity::Exact if a == b => Ok(a),
            Affinity::Exact => Err(MapError::AmbiguousBoundary),
            Affinity::BeforeGenerated => Ok(a),
            Affinity::AfterGenerated => Ok(b),
        }
    }
}
struct Builder {
    prepared: String,
    payload: String,
    position: Both,
    format: Format,
}
impl Builder {
    fn new(format: Format) -> Self {
        Self {
            prepared: String::new(),
            payload: String::new(),
            position: Both::default(),
            format,
        }
    }
    fn append(&mut self, text: &str) -> Result<(Both, Both), MapError> {
        let begin = self.position;
        let end = plus(begin, measure(text, self.format)?);
        if end.prepared.utf8 > MAX_UNIT_BYTES || end.payload.utf8 > MAX_UNIT_BYTES {
            return Err(MapError::OutputTooLarge);
        }
        // Reserve exact incremental bytes (research probe, no native backing).
        self.prepared
            .reserve_exact(end.prepared.utf8 - self.prepared.len());
        self.payload
            .reserve_exact(end.payload.utf8 - self.payload.len());
        self.prepared.push_str(text);
        for c in text.chars() {
            if self.format == Format::XmlEscapedText {
                if let Some(e) = escaped(c) {
                    self.payload.push_str(e);
                    continue;
                }
            }
            self.payload.push(c);
        }
        self.position = end;
        Ok((begin, end))
    }
}
fn identity(
    source: &str,
    start: usize,
    end: usize,
    b: &mut Builder,
    requests: &[MarkRequest],
    candidates: &mut [Candidate],
) -> Result<(), MapError> {
    let (begin, _) = b.append(source.get(start..end).ok_or(MapError::InvalidBoundary)?)?;
    // Sparse incremental mapping; only registered source marks are retained.
    let mut prev = start;
    let mut pos = begin;
    for (i, r) in requests.iter().enumerate() {
        if r.source_utf8 >= start && r.source_utf8 <= end {
            pos = plus(
                pos,
                measure(
                    source
                        .get(prev..r.source_utf8)
                        .ok_or(MapError::InvalidBoundary)?,
                    b.format,
                )?,
            );
            candidates
                .get_mut(i)
                .ok_or(MapError::TooManyMarks)?
                .add(pos);
            prev = r.source_utf8;
        }
    }
    Ok(())
}
/// Render a single admitted original fragment, retaining only explicitly
/// registered original marks. Caller-generated labels have no source span;
/// their ambiguous boundary requires explicit affinity. Reject whole map on
/// any invalid point rather than inventing caret progress.
pub fn build(
    source: Sensitivity<'_>,
    owner: Owner,
    format: Format,
    edits: &[Edit<'_>],
    requests: &[MarkRequest],
) -> Result<Mapping, MapError> {
    if !matches!(source, Sensitivity::Ordinary(_)) {
        return Err(MapError::Redacted);
    }
    if !owner.valid() {
        return Err(MapError::InvalidOwner);
    }
    build_mapping(source, owner, format, edits, requests)
}

fn build_mapping(
    source: Sensitivity<'_>,
    owner: Owner,
    format: Format,
    edits: &[Edit<'_>],
    requests: &[MarkRequest],
) -> Result<Mapping, MapError> {
    let Sensitivity::Ordinary(source) = source else {
        return Err(MapError::Redacted);
    };
    if source.len() > MAX_FRAGMENT_BYTES {
        return Err(MapError::SourceTooLarge);
    }
    if edits.len() > MAX_TRANSFORMS {
        return Err(MapError::TooManyTransforms);
    }
    if requests.len() > MAX_MARKS {
        return Err(MapError::TooManyMarks);
    }
    let mut points = [0usize; MAX_TRANSFORMS * 2 + MAX_MARKS];
    let mut n = 0;
    let mut pos = 0;
    for e in edits {
        let (a, b) = (e.start(), e.end());
        if a < pos || b < a {
            return Err(MapError::OverlappingEdit);
        }
        if b > source.len() || (matches!(e, Edit::Replace { .. }) && a == b) {
            return Err(MapError::InvalidBoundary);
        }
        *points.get_mut(n).ok_or(MapError::TooManyTransforms)? = a;
        *points.get_mut(n + 1).ok_or(MapError::TooManyTransforms)? = b;
        n += 2;
        pos = b;
    }
    let mut last = 0;
    for (i, r) in requests.iter().enumerate() {
        if r.id == 0 || requests.iter().take(i).any(|x| x.id == r.id) {
            return Err(MapError::DuplicateMark);
        }
        if r.source_utf8 < last {
            return Err(MapError::OutOfOrderMark);
        }
        if r.source_utf8 > source.len() {
            return Err(MapError::InvalidBoundary);
        }
        *points.get_mut(n).ok_or(MapError::TooManyMarks)? = r.source_utf8;
        n += 1;
        last = r.source_utf8;
    }
    let points = points.get_mut(..n).ok_or(MapError::TooManyMarks)?;
    points.sort_unstable();
    let mut p = 0;
    for boundary in source
        .grapheme_indices(true)
        .map(|(b, _)| b)
        .chain(std::iter::once(source.len()))
    {
        if points.get(p).is_some_and(|p| *p < boundary) {
            return Err(MapError::InvalidBoundary);
        }
        while points.get(p) == Some(&boundary) {
            p += 1;
        }
    }
    if p != points.len() {
        return Err(MapError::InvalidBoundary);
    }
    // Validate even source material suppressed by a replacement.
    if !source.chars().all(valid_char) {
        return Err(MapError::InvalidChar);
    }
    let mut b = Builder::new(format);
    let mut candidates = [Candidate::default(); MAX_MARKS];
    let mut cursor = 0;
    for edit in edits {
        let (start, end) = (edit.start(), edit.end());
        identity(source, cursor, start, &mut b, requests, &mut candidates)?;
        let text = match *edit {
            Edit::Replace { text, .. } | Edit::Generate { text, .. } => text,
        };
        let (before, after) = b.append(text)?;
        for (i, r) in requests.iter().enumerate() {
            if r.source_utf8 > start && r.source_utf8 < end {
                return Err(MapError::InteriorOfReplacement);
            }
            if r.source_utf8 == start {
                candidates
                    .get_mut(i)
                    .ok_or(MapError::TooManyMarks)?
                    .add(before);
            }
            if r.source_utf8 == end {
                candidates
                    .get_mut(i)
                    .ok_or(MapError::TooManyMarks)?
                    .add(after);
            }
        }
        cursor = end;
    }
    identity(
        source,
        cursor,
        source.len(),
        &mut b,
        requests,
        &mut candidates,
    )?;
    let mut marks = Vec::with_capacity(requests.len());
    let mut original = Offset::default();
    for (i, r) in requests.iter().enumerate() {
        original = original.advance(
            source
                .get(original.utf8..r.source_utf8)
                .ok_or(MapError::InvalidBoundary)?,
        );
        let point = candidates
            .get(i)
            .ok_or(MapError::TooManyMarks)?
            .resolve(r.affinity)?;
        marks.push(MappedMark {
            id: r.id,
            source: original,
            prepared: point.prepared,
            payload: point.payload,
        });
    }
    // Duplicate source positions may be explicit, but native progress must
    // remain monotonic; disallow affinity reversal at the same source point.
    if marks
        .windows(2)
        .any(|w| matches!(w, [a,b] if a.payload.utf8 > b.payload.utf8))
    {
        return Err(MapError::OutOfOrderMark);
    }
    Ok(Mapping {
        owner,
        source_bytes: source.len(),
        prepared: b.prepared,
        payload: b.payload,
        marks,
        format,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    PreparedUtf8,
    PreparedScalar,
    PreparedUtf16,
    PayloadUtf8,
    PayloadScalar,
    PayloadUtf16,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Callback {
    MarkId(u32),
    Offset { unit: Unit, value: usize },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    StaleOwner,
    Cancelled,
    Unregistered,
    Ambiguous,
    DuplicateOrOutOfOrder,
}
impl Unit {
    fn at(self, m: &MappedMark) -> usize {
        match self {
            Self::PreparedUtf8 => m.prepared.utf8,
            Self::PreparedScalar => m.prepared.scalar,
            Self::PreparedUtf16 => m.prepared.utf16,
            Self::PayloadUtf8 => m.payload.utf8,
            Self::PayloadScalar => m.payload.scalar,
            Self::PayloadUtf16 => m.payload.utf16,
        }
    }
}
/// One child stream's registered marks, not a scheduler. Native callbacks
/// must be delivered by the existing owner and unit verified by provider.
pub struct Tracker<'a> {
    map: &'a Mapping,
    next: usize,
    cancelled: bool,
}
impl<'a> Tracker<'a> {
    pub fn new(map: &'a Mapping) -> Self {
        Self {
            map,
            next: 0,
            cancelled: false,
        }
    }
    pub fn owner(&self) -> Owner {
        self.map.owner
    }
    pub fn source_bytes(&self) -> usize {
        self.map.source_bytes
    }
    pub fn cancel(&mut self) {
        self.cancelled = true;
    }
    pub fn observe(&mut self, owner: Owner, event: Callback) -> Result<MappedMark, Rejection> {
        if owner != self.map.owner {
            return Err(Rejection::StaleOwner);
        }
        if self.cancelled {
            return Err(Rejection::Cancelled);
        }
        let mut matches = self
            .map
            .marks
            .iter()
            .enumerate()
            .filter(|(_, m)| match event {
                Callback::MarkId(id) => m.id == id,
                Callback::Offset { unit, value } => unit.at(m) == value,
            });
        let (index, mark) = matches.next().ok_or(Rejection::Unregistered)?;
        if matches.next().is_some() {
            return Err(Rejection::Ambiguous);
        }
        // A later report cannot silently skip an explicitly registered mark.
        if index != self.next {
            return Err(Rejection::DuplicateOrOutOfOrder);
        }
        self.next += 1;
        Ok(*mark)
    }
    /// Child completion is deliberately not parent completion or cursor advance.
    pub fn all_registered_observed(&self) -> bool {
        self.next == self.map.marks.len()
    }
}

/// Presentation data prepared before invoking the native API, when its stream
/// identity is not yet known. A tracker cannot be created from this type.
#[derive(Debug)]
pub struct PreparedMapping {
    child: crate::owner::Child,
    mapping: Mapping,
}

fn owner_for(child: crate::owner::Child, stream: u64) -> Owner {
    let p = child.parent;
    Owner {
        session: p.session,
        utterance: p.utterance,
        output_epoch: p.output_epoch,
        source_revision: p.source_revision,
        profile_generation: p.profile_generation,
        manager_generation: p.manager_generation,
        child_stream: stream,
        child_ordinal: child.ordinal,
    }
}

impl PreparedMapping {
    /// Exact prepared and native payloads are now available to charge and
    /// submit. The native stream is deliberately not invented at this stage.
    pub fn prepare(
        source: Sensitivity<'_>,
        child: crate::owner::Child,
        format: Format,
        edits: &[Edit<'_>],
        requests: &[MarkRequest],
    ) -> Result<Self, MapError> {
        if child.ordinal == 0 || !owner_for(child, 0).valid_parent() {
            return Err(MapError::InvalidOwner);
        }
        let mapping = build_mapping(source, owner_for(child, 0), format, edits, requests)?;
        Ok(Self { child, mapping })
    }
    pub fn prepared(&self) -> &str {
        self.mapping.prepared()
    }
    pub fn payload(&self) -> &str {
        self.mapping.payload()
    }
    pub fn backing_bytes(&self) -> usize {
        self.mapping.backing_bytes()
    }
    /// Consume the unbound mapping and bind the real provider stream. Wrong
    /// parent, ordinal or zero stream are rejected without exposing a tracker.
    /// The existing native lease still decides whether callbacks are admissible.
    pub fn bind(mut self, native: crate::owner::NativeChild) -> Result<Mapping, MapError> {
        if native.child != self.child || native.stream == 0 {
            return Err(MapError::InvalidOwner);
        }
        self.mapping.owner = owner_for(self.child, native.stream);
        Ok(self.mapping)
    }
}
