//! Bounded, opt-in portable multilingual speech planning. No native playback.
//! Borrowed, bounded semantic unit, sparse original spans and reusable output.
//! No native speech, file I/O, external service or scheduler.
#![forbid(unsafe_code)]
use unicode_general_category::{get_general_category as category, GeneralCategory as C};
use unicode_script::{Script, ScriptExtension, UnicodeScript};
use unicode_segmentation::{GraphemeIndices, UnicodeSegmentation};

pub const MAX_UNIT_BYTES: usize = 16 * 1024;
pub const MAX_FRAGMENT_BYTES: usize = 4096;
pub const MAX_RUNS: usize = 16;
pub const MAX_HINTS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    En,
    He,
    Ru,
    Unknown,
    Unsupported,
}
impl Language {
    fn index(self) -> Option<usize> {
        match self {
            Self::En => Some(0),
            Self::He => Some(1),
            Self::Ru => Some(2),
            _ => None,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Auto,
    MetadataOnly,
    Off,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Evidence {
    Script,
    Neutral,
    UnknownScript,
    Mixed,
    Exact,
    Inherited,
    ScriptConflict,
    ScriptOverInherited,
    UnsupportedTag,
    ConflictingUnknown,
    Manual,
    MetadataDefault,
    Literal,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sensitivity<'a> {
    Ordinary(&'a str),
    Protected,
    Unknown,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Voice<'a> {
    pub provider: &'a str,
    pub opaque_id: &'a str,
    pub rate: i16,
    pub available: bool,
    pub offline: bool,
}
#[derive(Debug, Clone, Copy)]
pub struct Profile<'a> {
    pub mode: Mode,
    pub default: Language,
    pub fallback: Option<Language>,
    pub voices: [Option<Voice<'a>>; 3],
    pub generation: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolution {
    Selected,
    Fallback,
    Unavailable,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Route {
    pub requested: Language,
    pub effective: Option<Language>,
    pub resolution: Resolution,
}
impl Profile<'_> {
    fn selectable(&self, lang: Language) -> bool {
        lang.index()
            .and_then(|i| self.voices.get(i).copied().flatten())
            .is_some_and(|v| {
                v.available
                    && v.offline
                    && !v.provider.is_empty()
                    && !v.opaque_id.is_empty()
                    && (-10..=10).contains(&v.rate)
            })
    }
    fn resolve(&self, requested: Language) -> Route {
        if self.selectable(requested) {
            return Route {
                requested,
                effective: Some(requested),
                resolution: Resolution::Selected,
            };
        }
        if let Some(f) = self.fallback.filter(|&f| self.selectable(f)) {
            return Route {
                requested,
                effective: Some(f),
                resolution: Resolution::Fallback,
            };
        }
        Route {
            requested,
            effective: None,
            resolution: Resolution::Unavailable,
        }
    }
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Offset {
    pub utf8: usize,
    pub scalar: usize,
    pub utf16: usize,
}
impl Offset {
    fn advance(self, s: &str) -> Self {
        Self {
            utf8: self.utf8 + s.len(),
            scalar: self.scalar + s.chars().count(),
            utf16: self.utf16 + s.encode_utf16().count(),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provenance {
    Exact,
    Inherited,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hint {
    /// Already normalized by source owner, not native offsets.
    pub start_utf8: usize,
    pub end_utf8: usize,
    pub lang: Language,
    pub provenance: Provenance,
    pub revision: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Literal {
    pub start_utf8: usize,
    pub end_utf8: usize,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: Offset,
    pub end: Offset,
    pub hypothesis: Language,
    pub evidence: Evidence,
    pub route: Route,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    pub start: Offset,
    pub end: Offset,
    pub effective: Option<Language>,
}
#[derive(Debug)]
pub struct Fragment {
    pub runs: Vec<Run>,
    pub profile_generation: u64,
    pub source_revision: u64,
}
impl Default for Fragment {
    fn default() -> Self {
        Self {
            runs: Vec::with_capacity(MAX_RUNS),
            profile_generation: 0,
            source_revision: 0,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    UnitTooLarge,
    TooManyHints,
    InvalidProfile,
    InvalidManual,
    InvalidHint,
    ConflictingHints,
    InvalidLiteral,
    OversizedGrapheme { offset: Offset },
    StaleOwner,
    InvalidFragmentLimits,
}
pub enum Plan<'a> {
    Redacted,
    Bypass,
    Active(Box<Planner<'a>>),
}

fn letter(c: C) -> bool {
    matches!(
        c,
        C::UppercaseLetter
            | C::LowercaseLetter
            | C::TitlecaseLetter
            | C::ModifierLetter
            | C::OtherLetter
    )
}
fn mark(c: C) -> bool {
    matches!(c, C::NonspacingMark | C::SpacingMark | C::EnclosingMark)
}
fn neutral_script(s: Script) -> bool {
    matches!(s, Script::Common | Script::Inherited)
}
fn classify(cluster: &str) -> (Language, Evidence) {
    let mut base: Option<ScriptExtension> = None;
    for ch in cluster.chars().filter(|&c| letter(category(c))) {
        let script = ch.script();
        let ext = if neutral_script(script) {
            ch.script_extension()
        } else {
            ScriptExtension::from(script)
        };
        base = Some(base.map_or(ext, |prev| prev.intersection(ext)));
    }
    let Some(b) = base else {
        return (Language::Unknown, Evidence::Neutral);
    };
    if b.len() != 1 || b.is_common() || b.is_inherited() {
        return (Language::Unknown, Evidence::UnknownScript);
    }
    let Some(script) = b.iter().next() else {
        return (Language::Unknown, Evidence::UnknownScript);
    };
    for ch in cluster.chars().filter(|&c| mark(category(c))) {
        if !neutral_script(ch.script()) && !ch.script_extension().contains_script(script) {
            return (Language::Unknown, Evidence::Mixed);
        }
    }
    match script {
        Script::Latin => (Language::En, Evidence::Script),
        Script::Hebrew => (Language::He, Evidence::Script),
        Script::Cyrillic => (Language::Ru, Evidence::Script),
        _ => (Language::Unknown, Evidence::UnknownScript),
    }
}
#[derive(Clone, Copy)]
struct Decision {
    lang: Language,
    evidence: Evidence,
    wanted: Option<Language>,
}
fn decision(
    profile: Profile<'_>,
    hints: &[Hint],
    literals: &[Literal],
    manual: Option<Language>,
    at: usize,
    cluster: &str,
) -> Decision {
    let end = at + cluster.len();
    let exact = hints
        .iter()
        .find(|h| h.provenance == Provenance::Exact && h.start_utf8 <= at && end <= h.end_utf8)
        .map(|h| h.lang);
    let inherited = hints
        .iter()
        .find(|h| h.provenance == Provenance::Inherited && h.start_utf8 <= at && end <= h.end_utf8)
        .map(|h| h.lang);
    if let Some(lang) = manual {
        return Decision {
            lang,
            evidence: Evidence::Manual,
            wanted: Some(lang),
        };
    }
    if profile.mode == Mode::MetadataOnly {
        let lang = exact.or(inherited).unwrap_or(Language::Unknown);
        let evidence = if exact.is_some() {
            Evidence::Exact
        } else if inherited.is_some() {
            Evidence::Inherited
        } else {
            Evidence::MetadataDefault
        };
        return Decision {
            lang,
            evidence,
            wanted: Some(if lang == Language::Unknown {
                profile.default
            } else {
                lang
            }),
        };
    }
    let (lang, evidence) = classify(cluster);
    if let Some(x) = exact {
        if x == Language::Unsupported {
            return Decision {
                lang: x,
                evidence: Evidence::UnsupportedTag,
                wanted: Some(x),
            };
        }
        if matches!(evidence, Evidence::UnknownScript | Evidence::Mixed) {
            return Decision {
                lang: Language::Unknown,
                evidence: Evidence::ConflictingUnknown,
                wanted: Some(Language::Unknown),
            };
        }
        if lang == x || evidence == Evidence::Neutral {
            return Decision {
                lang: x,
                evidence: Evidence::Exact,
                wanted: Some(x),
            };
        }
        return Decision {
            lang,
            evidence: Evidence::ScriptConflict,
            wanted: Some(lang),
        };
    }
    if literals
        .iter()
        .any(|l| l.start_utf8 <= at && end <= l.end_utf8)
    {
        return Decision {
            lang: Language::Unknown,
            evidence: Evidence::Literal,
            wanted: None,
        };
    }
    if lang.index().is_some() {
        return Decision {
            lang,
            evidence: if inherited.is_some_and(|h| h != lang) {
                Evidence::ScriptOverInherited
            } else {
                evidence
            },
            wanted: Some(lang),
        };
    }
    Decision {
        lang,
        evidence,
        wanted: if evidence == Evidence::Neutral {
            None
        } else {
            Some(Language::Unknown)
        },
    }
}

/// No text is accessed for protected/unknown inputs. Off bypasses the planner.
/// Oversized units must be continued by the original source owner, not truncated.
pub fn plan<'a>(
    source: Sensitivity<'a>,
    profile: Profile<'a>,
    hints: &'a [Hint],
    literals: &'a [Literal],
    revision: u64,
    manual: Option<Language>,
) -> Result<Plan<'a>, Error> {
    let Sensitivity::Ordinary(text) = source else {
        return Ok(Plan::Redacted);
    };
    if profile.mode == Mode::Off {
        return Ok(Plan::Bypass);
    }
    if text.len() > MAX_UNIT_BYTES {
        return Err(Error::UnitTooLarge);
    }
    if profile.default.index().is_none()
        || profile.fallback.is_some_and(|l| l.index().is_none())
        || profile.generation == 0
    {
        return Err(Error::InvalidProfile);
    }
    if manual.is_some_and(|l| l.index().is_none()) {
        return Err(Error::InvalidManual);
    }
    if hints.len() > MAX_HINTS || literals.len() > MAX_HINTS {
        return Err(Error::TooManyHints);
    }
    // Boundary witness storage is bounded by hint count, not by source scalars.
    let mut points = [0usize; MAX_HINTS * 4];
    let mut n = 0;
    for h in hints {
        if h.revision != revision
            || h.lang == Language::Unknown
            || h.start_utf8 >= h.end_utf8
            || h.end_utf8 > text.len()
        {
            return Err(Error::InvalidHint);
        }
        *points.get_mut(n).ok_or(Error::TooManyHints)? = h.start_utf8;
        *points.get_mut(n + 1).ok_or(Error::TooManyHints)? = h.end_utf8;
        n += 2;
    }
    for (i, h) in hints.iter().enumerate() {
        for k in hints.iter().skip(i + 1) {
            if h.provenance == k.provenance
                && h.lang != k.lang
                && h.start_utf8 < k.end_utf8
                && k.start_utf8 < h.end_utf8
            {
                return Err(Error::ConflictingHints);
            }
        }
    }
    for l in literals {
        if l.start_utf8 >= l.end_utf8 || l.end_utf8 > text.len() {
            return Err(Error::InvalidLiteral);
        }
        *points.get_mut(n).ok_or(Error::TooManyHints)? = l.start_utf8;
        *points.get_mut(n + 1).ok_or(Error::TooManyHints)? = l.end_utf8;
        n += 2;
    }
    if n > 0 {
        let points = points.get_mut(..n).ok_or(Error::TooManyHints)?;
        points.sort_unstable();
        let mut i = 0;
        for b in text
            .grapheme_indices(true)
            .map(|(b, _)| b)
            .chain(std::iter::once(text.len()))
        {
            if points.get(i).is_some_and(|p| *p < b) {
                return Err(Error::InvalidHint);
            }
            while points.get(i) == Some(&b) {
                i += 1;
            }
            if i == points.len() {
                break;
            }
        }
        if i != points.len() {
            return Err(Error::InvalidHint);
        }
    }
    // Only leading neutral needs forward evidence. Bounded one-time lookahead
    // stops at the first supported route; no O(N²) neutral rescans.
    let leading = text
        .grapheme_indices(true)
        .find_map(|(i, g)| {
            let d = decision(profile, hints, literals, manual, i, g);
            d.wanted.filter(|l| l.index().is_some())
        })
        .or_else(|| {
            hints
                .iter()
                .find(|h| h.provenance == Provenance::Inherited && h.lang.index().is_some())
                .map(|h| h.lang)
        })
        .unwrap_or(profile.default);
    Ok(Plan::Active(Box::new(Planner {
        iter: text.grapheme_indices(true).peekable(),
        profile,
        hints,
        literals,
        manual,
        revision,
        leading,
        previous: None,
        offset: Offset::default(),
    })))
}

pub struct Planner<'a> {
    iter: std::iter::Peekable<GraphemeIndices<'a>>,
    profile: Profile<'a>,
    hints: &'a [Hint],
    literals: &'a [Literal],
    manual: Option<Language>,
    revision: u64,
    leading: Language,
    previous: Option<Language>,
    offset: Offset,
}
impl Planner<'_> {
    pub fn offset(&self) -> Offset {
        self.offset
    }

    /// Reuse the same output buffer. Evidence is emitted sparsely to a synchronous
    /// observer (one pending span retained) and never forces extra native runs. Never partially consume an indivisible
    /// grapheme or return old-generation spans. Check original owner/revision
    /// again before native submission; this is planning, not native authority.
    pub fn next_fragment(
        &mut self,
        current_revision: u64,
        current_profile_generation: u64,
        out: &mut Fragment,
        emit_evidence: impl FnMut(Span),
    ) -> Result<bool, Error> {
        self.next_fragment_with_limits(
            current_revision,
            current_profile_generation,
            out,
            MAX_FRAGMENT_BYTES,
            MAX_RUNS,
            emit_evidence,
        )
    }

    pub fn next_fragment_with_limits(
        &mut self,
        current_revision: u64,
        current_profile_generation: u64,
        out: &mut Fragment,
        byte_limit: usize,
        run_limit: usize,
        mut emit_evidence: impl FnMut(Span),
    ) -> Result<bool, Error> {
        out.runs.clear();
        if !(1..=MAX_FRAGMENT_BYTES).contains(&byte_limit) || !(1..=MAX_RUNS).contains(&run_limit) {
            return Err(Error::InvalidFragmentLimits);
        }
        out.source_revision = self.revision;
        out.profile_generation = self.profile.generation;
        if current_revision != self.revision
            || current_profile_generation != self.profile.generation
        {
            return Err(Error::StaleOwner);
        }
        let start = self.offset.utf8;
        let mut pending_evidence: Option<Span> = None;
        while let Some(&(at, g)) = self.iter.peek() {
            let begin = self.offset;
            if g.len() > byte_limit {
                if out.runs.is_empty() {
                    return Err(Error::OversizedGrapheme { offset: begin });
                }
                break;
            }
            let end = begin.advance(g);
            let d = decision(self.profile, self.hints, self.literals, self.manual, at, g);
            let route = self
                .profile
                .resolve(d.wanted.unwrap_or(self.previous.unwrap_or(self.leading)));
            let span_same = pending_evidence.as_ref().is_some_and(|s| {
                s.hypothesis == d.lang && s.evidence == d.evidence && s.route == route
            });
            let run_same = out
                .runs
                .last()
                .is_some_and(|r| r.effective == route.effective);
            if end.utf8 - start > byte_limit || (!run_same && out.runs.len() == run_limit) {
                break;
            }
            if span_same {
                if let Some(span) = pending_evidence.as_mut() {
                    span.end = end;
                }
            } else {
                if let Some(span) = pending_evidence.take() {
                    emit_evidence(span);
                }
                pending_evidence = Some(Span {
                    start: begin,
                    end,
                    hypothesis: d.lang,
                    evidence: d.evidence,
                    route,
                });
            }
            if let Some(last) = out
                .runs
                .last_mut()
                .filter(|r| r.effective == route.effective)
            {
                last.end = end;
            } else {
                out.runs.push(Run {
                    start: begin,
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
                self.previous = d.wanted;
            }
            self.offset = end;
            self.iter.next();
        }
        if let Some(span) = pending_evidence {
            emit_evidence(span);
        }
        Ok(!out.runs.is_empty())
    }
}

pub mod marks;

pub mod document;

pub mod owner;

pub mod session;
