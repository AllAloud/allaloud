//! W2 native output checkpoint. No native call, payload logging or second
//! semantic reducer lives here. Native owners must drain/cancel independently.
mod document_window;
pub use document_window::{
    BoundDocumentReading, BoundPlainUnitReading, DocumentWindowCursor, FencedPlainRefetch,
    FencedWindowPreparation, PlainReadingContext, PlainReadingOpen, PlainReadingStep,
    WindowReadingStep,
};

use crate::command_admission::{
    CommandAdmission, CommandId, CommandOutputOrigin, OutputAvailability, OutputState,
};
use crate::events::{AdmittedObservation, LiveLease};
use atomic_waker::AtomicWaker;
use okur_core::announcement::Announcement;
use okur_core::semantic_contract::{
    offset_to_byte, Capability, ErrorCode, Fact, LiveMetadata, ObjectRef, OffsetUnit, ProviderFact,
    ProviderKind, RevisionRef, ScopeState, Sensitivity, SessionId, SourceRef, SourceSequence,
};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::task::Waker;
use std::time::{Duration, Instant};

pub const MAX_OUTPUTS: usize = 64;
pub const MAX_OUTPUT_BYTES: usize = 256 * 1024;
pub const MAX_UTTERANCE_BYTES: usize = 16 * 1024;
pub const MAX_UTTERANCE_MARKS: usize = 64;
/// Bound line/part traversal for already built typed presentations.
pub const MAX_ANNOUNCEMENT_ITEMS: usize = 1024;
pub const MAX_HISTORY_ENTRIES: usize = 32;
pub const MAX_HISTORY_BYTES: usize = 64 * 1024;
const MAX_HISTORY_TEXT: usize = 2048;
const MAX_MARK_BYTES: usize = MAX_UTTERANCE_MARKS * std::mem::size_of::<SpeechMark>();
pub const OUTPUT_HEALTH_LEASE: Duration = Duration::from_millis(250);
// Conservatively reserve the fixed native dispatch header along with
// the ledger header. The text allocation itself is transferred, not copied.
const ENTRY_CHARGE: usize =
    std::mem::size_of::<Entry>() + std::mem::size_of::<NativeDispatch>() + 64;
// Reserve two maximum-sized utterances and slots for each essential class.
// These are shared accounting limits, not native buffer guarantees.
const CRITICAL_RESERVED_SLOTS: usize = 2;
const CRITICAL_RESERVED_BYTES: usize =
    CRITICAL_RESERVED_SLOTS * (MAX_UTTERANCE_BYTES + MAX_MARK_BYTES + ENTRY_CHARGE);
const INTERACTIVE_RESERVED_SLOTS: usize = 2;
const INTERACTIVE_RESERVED_BYTES: usize =
    INTERACTIVE_RESERVED_SLOTS * (MAX_UTTERANCE_BYTES + MAX_MARK_BYTES + ENTRY_CHARGE);
const MAX_CRITICAL_BURST: usize = 4;
// Two state bits in the existing exact native-owner atomic. No new
// inventory: a failure claim blocks replacement until it is resolved.
const NATIVE_FAILURE_CLAIM: u64 = 1 << 63;
const NATIVE_TERMINAL_SEEN: u64 = 1 << 62;
const NATIVE_ID_MASK: u64 = NATIVE_TERMINAL_SEEN - 1;
static NEXT_PORT: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Route {
    pub backend_revision: u64,
    pub settings_revision: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Priority {
    Background,
    Reading,
    Interactive,
    Critical,
}

/// Structural tag only; no native handle or private content.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OutputTag {
    port: u64,
    session: SessionId,
    id: u64,
    epoch: u64,
    document_epoch: u64,
    route: Route,
}

impl OutputTag {
    pub fn session(self) -> SessionId {
        self.session
    }
    pub fn id(self) -> u64 {
        self.id
    }
    pub fn epoch(self) -> u64 {
        self.epoch
    }
    pub fn route(self) -> Route {
        self.route
    }
    pub fn document_epoch(self) -> u64 {
        self.document_epoch
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FactStatus {
    Known,
    Absent,
    Unknown,
    Unsupported,
    Denied,
    Protected,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScalarFactIdentity {
    pub source: SourceRef,
    pub provider_kind: ProviderKind,
    pub capability: Capability,
    pub status: FactStatus,
}

impl ScalarFactIdentity {
    fn from_fact<T>(fact: &ProviderFact<T>) -> Self {
        Self {
            source: fact.source,
            provider_kind: fact.provider_kind,
            capability: fact.capability,
            status: match &fact.fact {
                Fact::Known(_) => FactStatus::Known,
                Fact::Absent => FactStatus::Absent,
                Fact::Unknown => FactStatus::Unknown,
                Fact::Unsupported => FactStatus::Unsupported,
                Fact::Denied => FactStatus::Denied,
                Fact::Protected => FactStatus::Protected,
                Fact::Unavailable => FactStatus::Unavailable,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FocusProvenance {
    pub role: ScalarFactIdentity,
    pub name: ScalarFactIdentity,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OriginIdentity {
    pub scope: ScopeState,
    pub generation: u64,
    pub command: Option<CommandId>,
    pub observation: Option<LiveMetadata>,
    pub correlated_observation: Option<LiveMetadata>,
    pub focus: Option<FocusProvenance>,
    pub sensitivity: Sensitivity,
}

#[derive(Clone)]
enum Authority {
    Command(CommandOutputOrigin),
    Reading {
        original: CommandOutputOrigin,
        session: u64,
    },
    Observation {
        lease: LiveLease,
        document_epoch: u64,
        paired: Option<LiveLease>,
    },
}

/// Original authority and immutable output context. No public field may
/// be refreshed from the currently focused object.
#[derive(Clone)]
pub struct OutputOrigin {
    owner: Weak<Inner>,
    authority: Authority,
    epoch: u64,
    reading_generation: u64,
    route: Route,
    expires_at: Instant,
    identity: OriginIdentity,
}

impl OutputOrigin {
    pub fn identity(&self) -> OriginIdentity {
        self.identity
    }
}

/// A single-use Say All start produces one independently revocable
/// session, retaining original provenance. No constructor or refresh
/// API; the existing producer keeps this token and validates logical
/// units against the pinned document and anchor.
pub struct ReadingSession {
    origin: OutputOrigin,
    root: RevisionRef,
    anchor: ObjectRef,
    id: u64,
}

impl ReadingSession {
    pub fn root(&self) -> RevisionRef {
        self.root
    }
    pub fn anchor(&self) -> ObjectRef {
        self.anchor
    }
    /// An exact weak revocation handle for the independently supervised
    /// original transfer. It retains no document or native resources.
    pub fn revocation(&self) -> ReadingRevocation {
        ReadingRevocation {
            owner: self.origin.owner.clone(),
            id: self.id,
        }
    }

    pub fn cancel(&self) {
        self.revocation().cancel();
    }
}

/// A delayed document terminal may cancel only the original session,
/// never a newer reading session of the same root or output epoch.
pub struct ReadingRevocation {
    owner: Weak<Inner>,
    id: u64,
}

impl ReadingRevocation {
    pub fn cancel(&self) -> bool {
        let Some(owner) = self.owner.upgrade() else {
            return false;
        };
        if owner
            .active_reading
            .compare_exchange(self.id, 0, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return false;
        }
        owner.selective_cancel.wake();
        owner.work.wake();
        true
    }
}

/// Narrow, runtime-internal seam for the original cache-charged W3
/// DocumentReadingBinding. The common integration owns the sole real
/// implementation. No generic application callback, native work,
/// allocation or blocking lock may run here. Validation never grants
/// speech independently of W1/C1 and W2's original session.
pub(crate) trait ReadingDocumentFence: Send + Sync {
    fn current(&self, admission: &CommandAdmission) -> Result<bool, ErrorCode>;
}

struct BoundReadingDocument {
    session: u64,
    requires_window: bool,
    fence: Arc<dyn ReadingDocumentFence>,
}

impl Drop for ReadingSession {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Isolated full-buffer line-reading adapter for the existing semantic
/// reducer. The exclusive cursor borrow pins the original buffer and
/// prevents replacement or navigation behind this adapter. No new queue,
/// buffer copy, native caret action, or automatic refresh. Production W3
/// window/anchor integration must use its committed coverage authority.
pub struct FencedPageReading<'a> {
    session: ReadingSession,
    cursor: &'a mut okur_core::VirtualCursor,
    next_line: usize,
    next_sentence: usize,
    next_sentence_mark: u64,
    unit: okur_core::settings::SayAllUnit,
}

impl FencedPageReading<'_> {
    pub fn root(&self) -> RevisionRef {
        self.session.root()
    }

    pub fn next_line(&self) -> usize {
        self.next_line
    }

    pub fn cursor_offset(&self) -> usize {
        self.cursor.offset
    }

    pub fn cancel(&self) {
        self.session.cancel();
    }
}

struct ReadingPiece<'a> {
    binding: PageLineBinding,
    chunks: [&'a str; 3],
    next_line: usize,
    next_sentence: usize,
    next_mark: u64,
    bytes: usize,
}

fn reading_piece<'a>(reading: &'a FencedPageReading<'_>) -> Result<ReadingPiece<'a>, ErrorCode> {
    reading_piece_from(
        &reading.cursor.buffer,
        reading.unit,
        reading.next_line,
        reading.next_sentence,
        reading.next_sentence_mark,
    )
}

fn reading_piece_from(
    buffer: &okur_core::VirtualBuffer,
    unit: okur_core::settings::SayAllUnit,
    line_index: usize,
    sentence_index: usize,
    mark: u64,
) -> Result<ReadingPiece<'_>, ErrorCode> {
    if unit != okur_core::settings::SayAllUnit::Sentence {
        let (binding, next_line, text) = page_reading_piece(buffer, unit, line_index)?;
        if text.is_empty() || text.len() > MAX_UTTERANCE_BYTES {
            return Err(ErrorCode::InvalidBudget);
        }
        return Ok(ReadingPiece {
            binding,
            chunks: [text, "", ""],
            next_line,
            next_sentence: sentence_index,
            next_mark: mark,
            bytes: text.len(),
        });
    }
    let index = line_index;
    let line = buffer.lines.get(index).ok_or(ErrorCode::Partial)?;
    if line.line_index != index {
        return Err(ErrorCode::InvalidBoundary);
    }
    let mut pieces = buffer
        .bounded_sentence_pieces(index, MAX_UTTERANCE_BYTES)?
        .skip(sentence_index)
        .peekable();
    let (offset, chunks) = pieces.next().ok_or(ErrorCode::Partial)?;
    if !buffer.text.is_char_boundary(offset)
        || offset < line.start_offset
        || offset > line.end_offset
    {
        return Err(ErrorCode::InvalidBoundary);
    }
    let bytes = chunks
        .iter()
        .try_fold(0usize, |total, chunk| total.checked_add(chunk.len()))
        .filter(|n| *n != 0 && *n <= MAX_UTTERANCE_BYTES)
        .ok_or(ErrorCode::InvalidBudget)?;
    let (next_line, next_sentence) = if pieces.peek().is_some() {
        (
            index,
            sentence_index.checked_add(1).ok_or(ErrorCode::Fault)?,
        )
    } else {
        (index.checked_add(1).ok_or(ErrorCode::Fault)?, 0)
    };
    let next_mark = mark.checked_add(1).ok_or(ErrorCode::Fault)?;
    let binding = PageLineBinding {
        index,
        offset,
        node: line.node_id,
        mark,
        paragraph: None,
        sentence: Some(sentence_index),
    };
    Ok(ReadingPiece {
        binding,
        chunks,
        next_line,
        next_sentence,
        next_mark,
        bytes,
    })
}

/// Bind native progress to the exact original logical line at admission.
/// Only fixed structural data, included in the existing Entry charge.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct PageLineBinding {
    index: usize,
    offset: usize,
    node: usize,
    mark: u64,
    paragraph: Option<usize>,
    sentence: Option<usize>,
}

/// Borrow the exact stored speech selected by the legacy paragraph
/// iterator. Advance by indexed ranges, not by copying all page units.
/// The existing VirtualBuffer guarantees sorted line/paragraph offsets.
fn page_reading_piece(
    buffer: &okur_core::VirtualBuffer,
    unit: okur_core::settings::SayAllUnit,
    index: usize,
) -> Result<(PageLineBinding, usize, &str), ErrorCode> {
    use okur_core::settings::SayAllUnit;
    let lines = &buffer.lines;
    let line = lines.get(index).ok_or(ErrorCode::Partial)?;
    if line.line_index != index {
        return Err(ErrorCode::InvalidBoundary);
    }
    let next = index.checked_add(1).ok_or(ErrorCode::Fault)?;
    let mark = u64::try_from(next).map_err(|_| ErrorCode::Fault)?;
    let mut binding = PageLineBinding {
        index,
        offset: line.start_offset,
        node: line.node_id,
        mark,
        paragraph: None,
        sentence: None,
    };
    let (next, text) = match unit {
        SayAllUnit::Line => (next, line.speech.as_str()),
        SayAllUnit::Sentence => return Err(ErrorCode::Unsupported),
        SayAllUnit::Paragraph => {
            let paragraphs = &buffer.paragraphs;
            let after = paragraphs.partition_point(|p| p.start_offset <= line.start_offset);
            let paragraph = after
                .checked_sub(1)
                .and_then(|i| paragraphs.get(i).map(|p| (i, p)))
                .filter(|(_, p)| line.start_offset < p.end_offset);
            if let Some((i, p)) = paragraph {
                binding.offset = p.start_offset;
                binding.node = p.node_id;
                binding.paragraph = Some(i);
                let boundary = paragraphs.get(after).map_or(p.end_offset, |following| {
                    p.end_offset.min(following.start_offset)
                });
                // Legacy emits this paragraph only once across its lines.
                // A following paragraph start may supersede this range.
                let next = lines
                    .partition_point(|l| l.start_offset < boundary)
                    .max(next);
                (next, p.speech.as_str())
            } else {
                (next, line.speech.as_str())
            }
        }
    };
    if text.is_empty() {
        return Err(ErrorCode::Partial);
    }
    if !buffer.text.is_char_boundary(binding.offset) {
        return Err(ErrorCode::InvalidBoundary);
    }
    Ok((binding, next, text))
}

/// Select the legacy starting sentence without materializing the page.
fn sentence_start(cursor: &okur_core::VirtualCursor) -> Result<(usize, usize), ErrorCode> {
    sentence_start_in(&cursor.buffer, cursor.offset, true)
}

/// Select the inherited start sentence in an already committed buffer.
/// An unavailable preceding window is not equivalent to document start.
fn sentence_start_in(
    buffer: &okur_core::VirtualBuffer,
    offset: usize,
    starts_document: bool,
) -> Result<(usize, usize), ErrorCode> {
    let lines = &buffer.lines;
    let index = lines
        .partition_point(|l| l.start_offset <= offset)
        .saturating_sub(1);
    let pieces = buffer.bounded_sentence_pieces(index, MAX_UTTERANCE_BYTES)?;
    let within = pieces
        .enumerate()
        .filter(|(_, (start, _))| *start <= offset)
        .map(|(ordinal, _)| ordinal)
        .last();
    if let Some(ordinal) = within {
        return Ok((index, ordinal));
    }
    if let Some(previous) = index.checked_sub(1) {
        let count = buffer
            .bounded_sentence_pieces(previous, MAX_UTTERANCE_BYTES)?
            .count();
        return count
            .checked_sub(1)
            .map(|ordinal| (previous, ordinal))
            .ok_or(ErrorCode::Partial);
    }
    if !starts_document {
        return Err(ErrorCode::Partial);
    }
    Ok((index, 0))
}

/// Obtained BEFORE independently reading native facts. The original
/// lease and output epoch survive acquisition, admission and reduction.
pub struct ObservationCapture {
    owner: Weak<Inner>,
    lease: LiveLease,
    document_epoch: u64,
    source: SourceRef,
    sequence: SourceSequence,
    epoch: u64,
    reading_generation: u64,
    route: Route,
    expires_at: Instant,
}

impl ObservationCapture {
    fn validate(
        &self,
        generation: u64,
        document_epoch: u64,
        metadata: LiveMetadata,
    ) -> Result<(), ErrorCode> {
        if metadata.sensitivity != Sensitivity::Ordinary
            || self.lease.context.sensitivity != Sensitivity::Ordinary
        {
            return Err(ErrorCode::Protected);
        }
        if metadata.source != self.source
            || metadata.source_seq != self.sequence
            || generation != self.lease.generation
            || document_epoch != self.document_epoch
        {
            return Err(ErrorCode::Stale);
        }
        metadata.validate(&self.lease.context.resolved)
    }

    /// Consume actual C1 reduction receipt and original capture ticket(s).
    /// A positively paired observation must carry both original tickets
    /// with the same epoch and route. Text and timing are never proof.
    pub fn admitted(
        self,
        receipt: AdmittedObservation,
        correlated: Option<Self>,
    ) -> Result<OutputOrigin, ErrorCode> {
        let owner = self.owner.upgrade().ok_or(ErrorCode::Stale)?;
        if !owner.admission.output_receipt_belongs(&receipt) {
            return Err(ErrorCode::Stale);
        }
        let (generation, document_epoch, metadata, paired_metadata) = receipt.parts();
        self.validate(generation, document_epoch, metadata)?;
        let mut expires_at = self.expires_at.min(self.lease.expires_at);
        let mut reading_generation = self.reading_generation;
        let paired = match (paired_metadata, correlated) {
            (Some(metadata), Some(other)) => {
                other.validate(generation, document_epoch, metadata)?;
                if !self.owner.ptr_eq(&other.owner)
                    || self.epoch != other.epoch
                    || self.route != other.route
                {
                    return Err(ErrorCode::Stale);
                }
                expires_at = expires_at.min(other.expires_at).min(other.lease.expires_at);
                // Preserve independent alert correlation across a selective
                // reading interruption, but never upgrade reading authority.
                reading_generation = reading_generation.min(other.reading_generation);
                Some(other.lease)
            }
            (None, None) => None,
            _ => return Err(ErrorCode::Stale),
        };
        Ok(OutputOrigin {
            owner: self.owner,
            identity: OriginIdentity {
                scope: self.lease.context.resolved,
                generation: self.lease.generation,
                command: None,
                observation: Some(metadata),
                correlated_observation: paired_metadata,
                focus: None,
                sensitivity: metadata.sensitivity,
            },
            authority: Authority::Observation {
                lease: self.lease,
                document_epoch: self.document_epoch,
                paired,
            },
            epoch: self.epoch,
            reading_generation,
            route: self.route,
            expires_at,
        })
    }
}

/// Health evidence is acquired independently of queue activity. A native
/// owner obtains this ticket before probing the actual selected route.
#[derive(Clone, Copy)]
pub struct HealthTicket {
    port: u64,
    probe: u64,
    issued_at: Instant,
    state: OutputState,
    route: Route,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HealthEvidence {
    SelectedUsable { observed_at: Instant },
    Muted,
    Unavailable,
    Unknown,
}

/// Optional modality discovery is intentionally not delivery authority.
/// The existing speech-only admission must not treat either observation
/// as a qualified alternative output. No native ownership or queue here.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuxiliaryModality {
    Cue,
    Tactile,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuxiliaryStatus {
    Disabled,
    Unknown,
    Unavailable,
    PresentUnqualified,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuxiliaryEvidence {
    Unknown,
    Unavailable,
    PresentUnqualified,
}

/// One exact selected-modality discovery ticket. Speech route changes,
/// mute and optional modality changes are independently versioned.
#[derive(Clone, Copy)]
pub struct AuxiliaryProbe {
    port: u64,
    modality: AuxiliaryModality,
    selection: u64,
    probe: u64,
    issued_at: Instant,
}

// Fixed independent lifecycle metadata; never a second payload queue,
// device-memory allowance or qualified alternate output route.
#[derive(Default)]
struct AuxiliaryLifetime {
    selected: AtomicU64,
    owner: AtomicU64,
    wake: AtomicWaker,
}

/// One selected optional-modality owner. A token is only lifecycle
/// ownership, not permission to deliver output or acquire uncharged
/// native resources. The actual provider remains responsible for all
/// native allocations, scoped cancellation and resource release.
#[must_use = "retain until actual optional-modality owner drain"]
pub struct AuxiliaryOwner {
    port: Weak<Inner>,
    modality: AuxiliaryModality,
    selection: u64,
    route: Route,
    released: bool,
}

impl AuxiliaryOwner {
    pub fn route(&self) -> Route {
        self.route
    }

    /// Register the existing optional owner supervisor, then check
    /// cancellation_requested to close the registration race.
    pub fn register_waker(&self, waker: &Waker) {
        if let Some(port) = self.port.upgrade() {
            port.auxiliary_lifetime(self.modality).wake.register(waker);
        }
    }

    pub fn cancellation_requested(&self) -> bool {
        self.released
            || self.port.upgrade().is_none_or(|port| {
                let lifetime = port.auxiliary_lifetime(self.modality);
                lifetime.selected.load(Ordering::Acquire) != self.selection
                    || lifetime.owner.load(Ordering::Acquire) != self.selection
                    || !port.admission.output_session_alive()
            })
    }

    /// Actual owner calls only after independently establishing complete
    /// resource drain. Selection retirement alone is not release.
    pub fn release(mut self) -> Result<(), ErrorCode> {
        let port = self.port.upgrade().ok_or(ErrorCode::Stale)?;
        let lifetime = port.auxiliary_lifetime(self.modality);
        lifetime
            .owner
            .compare_exchange(self.selection, 0, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| ErrorCode::Stale)?;
        self.released = true;
        port.work.wake();
        Ok(())
    }
}

impl Drop for AuxiliaryOwner {
    fn drop(&mut self) {
        // Losing the exact owner cannot certify native drain. Keep
        // replacement blocked for this session; no automatic retry.
        if !self.released {
            if let Some(port) = self.port.upgrade() {
                port.auxiliary_lifetime(self.modality).wake.wake();
                port.work.wake();
            }
        }
    }
}

#[derive(Default)]
struct AuxiliarySelection {
    route: Option<Route>,
    revision: u64,
    next_probe: u64,
    last_reported: u64,
    observed_at: Option<Instant>,
    evidence: Option<AuxiliaryEvidence>,
}

impl AuxiliarySelection {
    fn status(&self, now: Instant) -> AuxiliaryStatus {
        if self.route.is_none() {
            return AuxiliaryStatus::Disabled;
        }
        if !self.observed_at.is_some_and(|at| {
            now.checked_duration_since(at)
                .is_some_and(|age| age < OUTPUT_HEALTH_LEASE)
        }) {
            return AuxiliaryStatus::Unknown;
        }
        match self.evidence {
            Some(AuxiliaryEvidence::PresentUnqualified) => AuxiliaryStatus::PresentUnqualified,
            Some(AuxiliaryEvidence::Unavailable) => AuxiliaryStatus::Unavailable,
            _ => AuxiliaryStatus::Unknown,
        }
    }
}

/// The existing user's speech policy, separate from backend availability.
/// On-demand does not infer command authority from text or priority.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum SpeechPolicy {
    #[default]
    Full,
    OnDemand,
    Muted,
}

impl SpeechPolicy {
    fn from_settings(
        mode: okur_core::settings::SpeechMode,
        less: okur_core::settings::LessSpeech,
    ) -> Self {
        use okur_core::settings::{LessSpeech, SpeechMode};
        match (mode, less) {
            (SpeechMode::Full, _) => Self::Full,
            (SpeechMode::Less, LessSpeech::OnDemand) => Self::OnDemand,
            (SpeechMode::Less, LessSpeech::Muted) => Self::Muted,
        }
    }

    fn allows(self, origin: &OutputOrigin) -> bool {
        match self {
            Self::Full => true,
            Self::Muted => false,
            Self::OnDemand => match &origin.authority {
                Authority::Command(command)
                | Authority::Reading {
                    original: command, ..
                } => command.speaks_on_demand(),
                Authority::Observation { .. } => false,
            },
        }
    }
}

#[derive(Clone, Copy)]
struct Health {
    epoch: u64,
    observed_at: Instant,
    expires_at: Instant,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Stage {
    Pending,
    Prepared,
    NativeReady,
    Attempted,
    Accepted,
    Started,
    Paused,
}

/// A marker in the exact submitted UTF-8 payload. The ID is opaque to
/// W2; the existing semantic owner retains the revision-pinned anchor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SpeechMark {
    pub id: u64,
    pub byte_offset: usize,
}

fn valid_marks(text: &str, marks: &[SpeechMark]) -> bool {
    marks.len() <= MAX_UTTERANCE_MARKS
        && marks.iter().all(|mark| {
            mark.id != 0 && mark.byte_offset < text.len() && text.is_char_boundary(mark.byte_offset)
        })
        && marks.windows(2).all(|pair| {
            if let [first, second] = pair {
                first.id < second.id && first.byte_offset < second.byte_offset
            } else {
                false
            }
        })
}

/// Explicit presentation form chosen by the existing semantic owner.
/// Never infer it from text length or use it as command authority.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SpeechForm {
    #[default]
    Running,
    Symbols,
    Character,
    Phonetic,
}

/// Native-ready pitch is frozen at the original presentation route.
/// Only the existing TTS owner may create this plan. The logical
/// history string is not replaced or logged by this adapter.
#[derive(Clone, Copy)]
pub(crate) struct NativePronunciation {
    pub form: SpeechForm,
    pub route: Route,
    pub manager_revision: u64,
    pub level: okur_core::settings::Punctuation,
    pub processing: okur_core::settings::TextProcessing,
    pub pitch: i32,
}

#[derive(Clone, Copy)]
pub(crate) struct NativePreparation<'a> {
    pub profile: NativePronunciation,
    pub dictionary: &'a [okur_core::dictionary::DictionaryEntry],
    pub stage_limit: usize,
}

#[derive(Clone, Copy)]
struct NativeSpeechPlan {
    pitch: i32,
    manager_revision: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct PlainFragmentBinding {
    extent: crate::events::document_publication::PlainUnitExtent,
    from: u64,
    to: u64,
    mark: u64,
}

const PLAIN_FRAGMENT_CHARGE: usize = std::mem::size_of::<PlainFragmentBinding>() + 32;

struct Entry {
    tag: OutputTag,
    origin: OutputOrigin,
    priority: Priority,
    stage: Stage,
    preempted: bool,
    // Some(true) pause requested; Some(false) resume requested.
    // Playback stage changes only on an independent native observation.
    pending_control: Option<bool>,
    last_mark: Option<u64>,
    page_line: Option<PageLineBinding>,
    plain_fragment: Option<Box<PlainFragmentBinding>>,
    // A fragmented whole unit commits its cursor only at actual
    // terminal completion through the original window reducer.
    completion_bound: bool,
    history_generation: Option<u64>,
    native_pitch: Option<i32>,
    backing: Option<NativeBackingState>,
    marks: Arc<[SpeechMark]>,
    charge: usize,
    text: Option<Box<str>>,
}

// Additional adapter-owned operation backing is part of the same
// entry charge. Once reserved, never reuse the slot for this tag.
struct NativeBackingState {
    manager_revision: std::num::NonZeroU64,
    bytes: u32,
    drained: bool,
}

/// Single-use backing reservation for the exact original selected
/// operation. The adapter must reserve before allocating its measured
/// supported capacities, and retain this token until actual release.
/// This is a logical accounting ceiling, not a bound on opaque OS
/// allocations. Drop is NOT release evidence.
#[must_use = "retain until actual backing drain, including on Busy"]
pub struct NativeBackingReservation {
    owner: Arc<Inner>,
    identity: crate::synthesizer::NativeOperationIdentity,
    bytes: usize,
    drained: bool,
}

impl NativeBackingReservation {
    pub fn identity(&self) -> crate::synthesizer::NativeOperationIdentity {
        self.identity
    }

    pub fn reserved_bytes(&self) -> usize {
        self.bytes
    }

    /// Only the actual backing owner may assert drain, after releasing
    /// its buffers and handles, including partial construction. The
    /// exact native identity is required even after route replacement.
    /// Busy leaves both the token and its original charge intact.
    pub fn release_after_drain(
        &mut self,
        identity: crate::synthesizer::NativeOperationIdentity,
    ) -> Result<(), ErrorCode> {
        if self.drained || identity != self.identity {
            return Err(ErrorCode::Stale);
        }
        let port = OutputPort(self.owner.clone());
        let mut ledger = port.ledger()?;
        let entry = ledger
            .entries
            .iter_mut()
            .find(|entry| entry.tag == identity.tag())
            .ok_or(ErrorCode::Stale)?;
        let backing = entry.backing.as_mut().ok_or(ErrorCode::Stale)?;
        if backing.drained
            || backing.manager_revision.get() != identity.manager_revision()
            || backing.bytes as usize != self.bytes
        {
            return Err(ErrorCode::Stale);
        }
        backing.drained = true;
        entry.charge -= self.bytes;
        ledger.charged -= self.bytes;
        self.drained = true;
        drop(ledger);
        self.owner.work.wake();
        Ok(())
    }
}

impl Drop for NativeBackingReservation {
    fn drop(&mut self) {
        if !self.drained {
            // Lost ownership is uncertain effect, not evidence of
            // drain. Fail closed; leave the charge and terminal gate.
            let _ = OutputControl(self.owner.clone()).native_operation_lost(self.identity.tag());
        }
    }
}

/// A prepared token exposes no text; the final dispatch fence transfers
/// text only after current authority wins. Keep this token on Busy.
pub struct PreparedDispatch {
    owner: Weak<Inner>,
    tag: OutputTag,
}

impl PreparedDispatch {
    pub fn tag(&self) -> OutputTag {
        self.tag
    }
}

impl Drop for PreparedDispatch {
    fn drop(&mut self) {
        // No native submission can have used this token while it is being
        // destroyed. After dispatch the slot has already been detached.
        // Never lock the ledger or reclaim native-owned inventory here.
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        if owner
            .prepared_owner
            .compare_exchange(self.tag.id, 0, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            owner.work.wake();
        }
    }
}

/// Text is intentionally not Debug or Clone. A native adapter owns it
/// only after the dispatch fence and must account additional native copies.
pub struct NativeDispatch {
    owner: Weak<Inner>,
    tag: OutputTag,
    identity: OriginIdentity,
    marks: Option<Arc<[SpeechMark]>>,
    text: Option<Box<str>>,
    invoked: bool,
    cancel_invoked: bool,
}

impl NativeDispatch {
    pub fn tag(&self) -> OutputTag {
        self.tag
    }
    /// True only after the shared manager invocation boundary commits.
    /// This does not certify entry into the OS synthesizer, acceptance,
    /// or playback. Partial native construction after this boundary
    /// may legitimately require Unknown terminal evidence after drain.
    pub fn manager_invocation_committed(&self) -> bool {
        self.invoked
    }

    pub fn origin(&self) -> OriginIdentity {
        self.identity
    }
    pub fn marks(&self) -> &[SpeechMark] {
        self.marks.as_deref().unwrap_or_default()
    }
    pub fn text(&self) -> &str {
        self.text.as_deref().unwrap_or_default()
    }

    /// Convert only the registered marks of this exact, unmodified
    /// payload. Linear in the traversed text; no extra offset table.
    /// A backend that rewrites pronunciation/SSML needs its own
    /// independently validated mapping; this is not a native observation.
    pub fn native_marks(&self, unit: OffsetUnit) -> impl Iterator<Item = (u64, u64)> + '_ {
        let text = self.text();
        let mut prior = 0usize;
        let mut offset = 0u64;
        self.marks().iter().map(move |mark| {
            let part = text.get(prior..mark.byte_offset).unwrap_or_default();
            offset += match unit {
                OffsetUnit::Utf8Byte => part.len() as u64,
                OffsetUnit::Utf16 => part.encode_utf16().count() as u64,
                OffsetUnit::UnicodeScalar => part.chars().count() as u64,
            };
            prior = mark.byte_offset;
            (mark.id, offset)
        })
    }

    /// Map an independently observed coordinate on the exact native
    /// utterance back to a registered mark. Never round or synthesize
    /// progress from an arbitrary position or end-of-text notification.
    pub fn mark_at_native_offset(
        &self,
        unit: OffsetUnit,
        offset: u64,
    ) -> Result<Option<u64>, ErrorCode> {
        let byte = offset_to_byte(self.text(), unit, offset)?;
        Ok(self
            .marks()
            .binary_search_by_key(&byte, |mark| mark.byte_offset)
            .ok()
            .and_then(|i| self.marks().get(i))
            .map(|mark| mark.id))
    }

    pub(crate) fn reserve_backing(
        &self,
        port: &OutputPort,
        route: Route,
        manager_revision: u64,
        bytes: usize,
    ) -> Result<NativeBackingReservation, ErrorCode> {
        if bytes == 0 || bytes > MAX_OUTPUT_BYTES {
            return Err(ErrorCode::InvalidBudget);
        }
        if self.invoked
            || manager_revision == 0
            || route != self.tag.route
            || !self.owner.ptr_eq(&Arc::downgrade(&port.0))
        {
            return Err(ErrorCode::Stale);
        }
        let mut ledger = port.ledger()?;
        port.reap_pending(&mut ledger)?;
        let index = ledger
            .entries
            .iter()
            .position(|entry| entry.tag == self.tag)
            .ok_or(ErrorCode::Stale)?;
        let entry = ledger.entries.get(index).ok_or(ErrorCode::Fault)?;
        if entry.native_pitch.is_none()
            || ledger.native_manager_revision != Some(manager_revision)
            || entry.stage != Stage::NativeReady
            || entry.backing.is_some()
        {
            return Err(ErrorCode::Stale);
        }
        let total = entry
            .charge
            .checked_add(bytes)
            .ok_or(ErrorCode::InvalidBudget)?;
        if total > Ledger::class_ceiling(entry.priority) {
            return Err(ErrorCode::InvalidBudget);
        }
        let (_, available) = ledger.capacity_for(entry.priority);
        if ledger
            .charged
            .checked_add(bytes)
            .ok_or(ErrorCode::InvalidBudget)?
            > available
        {
            return Err(ErrorCode::Busy);
        }
        if entry.preempted
            || port.0.native_owner.load(Ordering::Acquire) != self.tag.id
            || port.0.payload_owner.load(Ordering::Acquire) != self.tag.id
            || !port.presentation_current(&ledger, &entry.origin, entry.priority)?
        {
            return Err(ErrorCode::CancelledBeforeDispatch);
        }
        let entry = ledger.entries.get_mut(index).ok_or(ErrorCode::Fault)?;
        entry.backing = Some(NativeBackingState {
            manager_revision: std::num::NonZeroU64::new(manager_revision)
                .ok_or(ErrorCode::Stale)?,
            bytes: u32::try_from(bytes).map_err(|_| ErrorCode::InvalidBudget)?,
            drained: false,
        });
        entry.charge = total;
        ledger.charged += bytes;
        Ok(NativeBackingReservation {
            owner: port.0.clone(),
            identity: crate::synthesizer::NativeOperationIdentity::new(self.tag, manager_revision),
            bytes,
            drained: false,
        })
    }

    /// Single-use final call boundary for the native-ready fixture.
    /// The selected route owner supplies its current route and actual
    /// native operation. The call runs outside the ledger; a later stop
    /// still requires the independent native cancellation owner.
    /// Return success means the call returned, not Accepted/Started.
    pub(crate) fn invoke_prepared(
        &mut self,
        port: &OutputPort,
        route: Route,
        manager_revision: u64,
        call: impl FnOnce(&str, Option<u64>, i32) -> Result<(), crate::synthesizer::TtsError>,
    ) -> Result<(), ErrorCode> {
        if self.invoked
            || manager_revision == 0
            || route != self.tag.route
            || !self.owner.ptr_eq(&Arc::downgrade(&port.0))
        {
            return Err(ErrorCode::Stale);
        }
        let mark = match self.marks() {
            [] => None,
            [mark] if mark.byte_offset == 0 => Some(self.tag.id),
            _ => return Err(ErrorCode::Unsupported),
        };
        let pitch = {
            let mut ledger = port.ledger()?;
            let index = ledger
                .entries
                .iter()
                .position(|entry| entry.tag == self.tag)
                .ok_or(ErrorCode::Stale)?;
            let entry = ledger.entries.get(index).ok_or(ErrorCode::Fault)?;
            let pitch = entry.native_pitch.ok_or(ErrorCode::Unsupported)?;
            if ledger.native_manager_revision != Some(manager_revision) {
                return Err(ErrorCode::Stale);
            }
            if entry.stage != Stage::NativeReady
                || entry.backing.as_ref().is_some_and(|backing| {
                    backing.drained || backing.manager_revision.get() != manager_revision
                })
                || entry.preempted
                || port.0.native_owner.load(Ordering::Acquire) != self.tag.id
                || port.0.payload_owner.load(Ordering::Acquire) != self.tag.id
                || !port.presentation_current(&ledger, &entry.origin, entry.priority)?
            {
                return Err(ErrorCode::CancelledBeforeDispatch);
            }
            port.0
                .native_manager_owner
                .store(manager_revision, Ordering::Release);
            self.invoked = true;
            let history_generation = entry.history_generation;
            let priority = entry.priority;
            ledger.entries.get_mut(index).ok_or(ErrorCode::Fault)?.stage = Stage::Attempted;
            ledger.counts.attempted = ledger.counts.attempted.saturating_add(1);
            ledger
                .history
                .record(history_generation, self.tag, priority, self.text());
            pitch
        };
        // No native method, recovery retry, direct logging, or implicit
        // completion callback inside the shared output lock.
        match call(self.text(), mark, pitch) {
            Ok(()) => Ok(()),
            Err(_) => {
                // The real operation may have taken effect before the
                // error. Revoke only that exact operation/epoch and
                // retain resources until actual terminal release.
                let _ = port.control().native_operation_lost(self.tag);
                Err(ErrorCode::OutcomeUnknown)
            }
        }
    }

    /// Request exactly one scoped stop from the original existing
    /// native owner. No ledger acquisition, engine replacement, retry
    /// or terminal inference. The platform must establish that its
    /// stop implementation affects only this owned operation/client.
    pub(crate) fn invoke_cancel(
        &mut self,
        port: &OutputPort,
        route: Route,
        manager_revision: u64,
        stop: impl FnOnce() -> Result<(), crate::synthesizer::TtsError>,
    ) -> Result<(), ErrorCode> {
        if !self.invoked
            || self.cancel_invoked
            || manager_revision == 0
            || route != self.tag.route
            || !self.owner.ptr_eq(&Arc::downgrade(&port.0))
            || port.0.native_manager_owner.load(Ordering::Acquire) != manager_revision
            || port.0.payload_owner.load(Ordering::Acquire) != self.tag.id
            || !port.control().cancellation_requested(self.tag)
        {
            return Err(ErrorCode::Stale);
        }
        // NativeDispatch is exclusive and retains its payload claim, so
        // terminal retirement cannot install a replacement operation.
        // The manager serializes this call with its actual handle.
        self.cancel_invoked = true;
        stop().map_err(|_| ErrorCode::OutcomeUnknown)
    }

    /// Invoke a single pending pause or resume on the exact selected
    /// native operation. The existing authorized command/settings owner
    /// supplies the request; this does not add a command route. The
    /// actual stage remains unchanged until a genuine native callback.
    pub(crate) fn invoke_playback_control(
        &mut self,
        port: &OutputPort,
        route: Route,
        manager_revision: u64,
        pause: bool,
        call: impl FnOnce() -> Result<(), crate::synthesizer::TtsError>,
    ) -> Result<(), ErrorCode> {
        if !self.invoked
            || self.cancel_invoked
            || manager_revision == 0
            || route != self.tag.route
            || !self.owner.ptr_eq(&Arc::downgrade(&port.0))
            || port.0.native_manager_owner.load(Ordering::Acquire) != manager_revision
            || port.0.payload_owner.load(Ordering::Acquire) != self.tag.id
        {
            return Err(ErrorCode::Stale);
        }
        {
            let mut ledger = port.ledger()?;
            let index = ledger
                .entries
                .iter()
                .position(|entry| entry.tag == self.tag)
                .ok_or(ErrorCode::Stale)?;
            let entry = ledger.entries.get(index).ok_or(ErrorCode::Fault)?;
            if port.0.progress_owner.load(Ordering::Acquire) == self.tag.id
                || entry.pending_control.is_some()
            {
                return Err(ErrorCode::Busy);
            }
            if entry.stage != if pause { Stage::Started } else { Stage::Paused } {
                return Err(ErrorCode::Unsupported);
            }
            if entry.preempted
                || port.0.native_owner.load(Ordering::Acquire) != self.tag.id
                || !port.presentation_current(&ledger, &entry.origin, entry.priority)?
            {
                return Err(ErrorCode::Stale);
            }
            ledger
                .entries
                .get_mut(index)
                .ok_or(ErrorCode::Fault)?
                .pending_control = Some(pause);
        }
        // Do not infer paused/resumed from method return, or repeat an
        // uncertain effect. Independent exact stop remains available.
        match call() {
            Ok(()) => Ok(()),
            Err(_) => {
                let _ = port.control().native_operation_lost(self.tag);
                Err(ErrorCode::OutcomeUnknown)
            }
        }
    }

    /// Translate the backend's exact operation marker to the logical
    /// start mark. The platform owner must separately establish the
    /// originating utterance/port and actual playback observation.
    /// Never use successful submission or latest untagged progress.
    pub fn logical_start_mark(&self, native_id: u64) -> Option<u64> {
        if !self.invoked || native_id != self.tag.id {
            return None;
        }
        match self.marks() {
            [mark] if mark.byte_offset == 0 => Some(mark.id),
            _ => None,
        }
    }

    /// Retain one actual native observation from the invoked operation.
    /// The native owner independently establishes its handle identity
    /// and event ordering. This is not an inference from method return.
    /// A second pending observation must remain in the original bounded
    /// native owner, never be silently replaced or dropped.
    pub fn retain_progress(
        &self,
        event: NativeProgress,
    ) -> Result<NativeProgressReceipt, ErrorCode> {
        let owner = self.owner.upgrade().ok_or(ErrorCode::Stale)?;
        if !self.invoked
            || owner.native_owner.load(Ordering::Acquire) & NATIVE_ID_MASK != self.tag.id
            || owner.payload_owner.load(Ordering::Acquire) != self.tag.id
        {
            return Err(ErrorCode::Stale);
        }
        if let NativeProgress::Mark(mark) = event {
            if self.marks().binary_search_by_key(&mark, |m| m.id).is_err() {
                return Err(ErrorCode::InvalidBoundary);
            }
        }
        owner
            .progress_owner
            .compare_exchange(0, self.tag.id, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| ErrorCode::Busy)?;
        Ok(NativeProgressReceipt {
            owner: self.owner.clone(),
            tag: self.tag,
            event,
            consumed: false,
        })
    }

    /// Native owner calls this only after independently establishing
    /// backend-owned resource release. Free the shared payload and
    /// retain the exact terminal event for bounded, lossless retry.
    /// Neither this conversion nor the terminal event proves silence.
    pub fn release(self, terminal: NativeTerminal) -> ReleasedNativeDispatch {
        let receipt = ReleasedNativeDispatch {
            owner: self.owner.clone(),
            tag: self.tag,
            terminal,
            acknowledged: false,
        };
        drop(self);
        receipt
    }
}

impl Drop for NativeDispatch {
    fn drop(&mut self) {
        // Release shared payload storage before clearing the exact claim.
        // This is NOT native terminal evidence: the adapter still owes
        // proof that all backend-owned buffers/handles have been released.
        drop(self.text.take());
        drop(self.marks.take());
        if let Some(owner) = self.owner.upgrade() {
            if owner
                .payload_owner
                .compare_exchange(self.tag.id, 0, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                owner.work.wake();
            }
        }
    }
}

/// Terminal evidence supplied by the actual native resource owner.
/// Nonterminal events cannot accidentally release a payload.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeTerminal {
    Completed,
    Cancelled,
    Failed,
    Unknown,
}

impl NativeTerminal {
    fn event(self) -> NativeEvent {
        match self {
            Self::Completed => NativeEvent::Completed,
            Self::Cancelled => NativeEvent::Cancelled,
            Self::Failed => NativeEvent::Failed,
            Self::Unknown => NativeEvent::Unknown,
        }
    }
}

/// One native operation's bounded, content-free release receipt. This
/// holds no speech buffer and does not create a separate callback queue.
/// The owner must retain it until the exact ledger acknowledgement.
#[must_use = "retain the exact release receipt until acknowledgement"]
pub struct ReleasedNativeDispatch {
    owner: Weak<Inner>,
    tag: OutputTag,
    terminal: NativeTerminal,
    acknowledged: bool,
}

impl ReleasedNativeDispatch {
    pub fn tag(&self) -> OutputTag {
        self.tag
    }

    pub fn acknowledge(&mut self, port: &OutputPort) -> Result<CallbackDisposition, ErrorCode> {
        if self.acknowledged || !self.owner.ptr_eq(&Arc::downgrade(&port.0)) {
            return Err(ErrorCode::Stale);
        }
        // Busy leaves the exact original tag/event intact. Never repeat
        // a native effect or release a replacement operation.
        let disposition = port.callback(self.tag, self.terminal.event())?;
        // InvalidOrder is not an acknowledgement of resource retirement.
        self.acknowledged = disposition != CallbackDisposition::InvalidOrder;
        Ok(disposition)
    }
}

/// Independently observed nonterminal native lifecycle. Terminal evidence
/// uses ReleasedNativeDispatch instead.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeProgress {
    Accepted,
    Started,
    Mark(u64),
    Paused,
    Resumed,
}

impl NativeProgress {
    fn event(self) -> NativeEvent {
        match self {
            Self::Accepted => NativeEvent::Accepted,
            Self::Started => NativeEvent::Started,
            Self::Mark(mark) => NativeEvent::Mark(mark),
            Self::Paused => NativeEvent::Paused,
            Self::Resumed => NativeEvent::Resumed,
        }
    }
}

/// One content-free retained observation per exact active native
/// operation. A Busy reduction leaves this receipt intact; the original
/// terminal receipt cannot overtake it. No payload or additional queue.
/// Loss of an unconsumed receipt is an uncertain native lifecycle fault.
#[must_use = "retain exact progress until reduction or fail closed"]
pub struct NativeProgressReceipt {
    owner: Weak<Inner>,
    tag: OutputTag,
    event: NativeProgress,
    consumed: bool,
}

impl NativeProgressReceipt {
    pub fn tag(&self) -> OutputTag {
        self.tag
    }

    fn check(&self, port: &OutputPort) -> Result<(), ErrorCode> {
        if self.consumed
            || !self.owner.ptr_eq(&Arc::downgrade(&port.0))
            || port.0.progress_owner.load(Ordering::Acquire) != self.tag.id
        {
            Err(ErrorCode::Stale)
        } else {
            Ok(())
        }
    }

    fn consume(&mut self) {
        self.consumed = true;
        if let Some(owner) = self.owner.upgrade() {
            if owner
                .progress_owner
                .compare_exchange(self.tag.id, 0, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                owner.work.wake();
            }
        }
    }

    pub fn acknowledge(&mut self, port: &OutputPort) -> Result<CallbackDisposition, ErrorCode> {
        self.check(port)?;
        let disposition = port.callback_retained(self.tag, self.event.event(), true)?;
        self.consume();
        Ok(disposition)
    }

    /// Bound reading marks must be reduced at the exact existing cursor
    /// commitment, not consumed as a preliminary callback.
    pub fn acknowledge_page(
        &mut self,
        port: &OutputPort,
        reading: &mut FencedPageReading<'_>,
    ) -> Result<CallbackDisposition, ErrorCode> {
        self.check(port)?;
        let NativeProgress::Mark(mark) = self.event else {
            return Err(ErrorCode::Unsupported);
        };
        let disposition = port.commit_page_line_retained(reading, self.tag, mark, true, || {})?;
        self.consume();
        Ok(disposition)
    }
}

impl Drop for NativeProgressReceipt {
    fn drop(&mut self) {
        if self.consumed {
            return;
        }
        if let Some(owner) = self.owner.upgrade() {
            let control = OutputControl(owner);
            // Never allow an abandoned receipt to silently disappear
            // and permit a later terminal to fabricate continuity.
            // Already revoked operations only need exact resource drain.
            if !control.cancellation_requested(self.tag) {
                let _ = control.native_operation_lost(self.tag);
            }
        }
        self.consume();
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeEvent {
    Accepted,
    Started,
    Mark(u64),
    Paused,
    Resumed,
    Completed,
    Cancelled,
    Failed,
    Unknown,
}

impl NativeEvent {
    fn terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Cancelled | Self::Failed | Self::Unknown
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CallbackDisposition {
    Current,
    Stale,
    StaleRetired,
    InvalidOrder,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Accounting {
    pub committed: u64,
    pub retired: u64,
    pub attempted: u64,
    pub accepted: u64,
    pub started: u64,
    pub completed: u64,
    pub cancelled_before_dispatch: u64,
    pub interrupted: u64,
    pub failed: u64,
    pub unknown: u64,
    /// Exact bound-line sessions retired because continuity was lost.
    /// Does not alter the independently reported native terminal outcome.
    pub reading_discontinuities: u64,
    pub entries: usize,
    /// Invisible preparation counts toward entries and charged_bytes.
    pub rendering: usize,
    pub charged_bytes: usize,
    /// Adapter-owned operation backing, already included in charged_bytes.
    pub native_backing_bytes: usize,
}

/// Content-free history metadata. Every stage describes the native
/// callback protocol, never a claim of acoustic delivery.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HistoryStage {
    Attempted,
    Accepted,
    Started,
    Paused,
    Completed,
    Cancelled,
    Failed,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HistorySummary {
    pub tag: OutputTag,
    pub priority: Priority,
    pub stage: HistoryStage,
    pub truncated: bool,
    pub stale_terminal: bool,
    pub accepted: bool,
    pub started: bool,
}

/// Explicit user-selected in-memory text. Deliberately not Debug,
/// Display, Clone or serializable; no implicit diagnostic formatting.
pub struct HistoryText(Box<str>);

impl HistoryText {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

struct HistoryItem {
    summary: HistorySummary,
    // No Debug, serialization, hashing, log output or persistence.
    text: Box<str>,
}

const HISTORY_ITEM_CHARGE: usize = std::mem::size_of::<HistoryItem>() + 64;

struct History {
    enabled: bool,
    generation: u64,
    charged: usize,
    items: VecDeque<HistoryItem>,
}

impl History {
    fn new() -> Self {
        Self {
            enabled: false,
            generation: 1,
            charged: 0,
            items: VecDeque::new(),
        }
    }

    fn clear(&mut self) {
        self.items.clear();
        self.charged = 0;
        // Fail closed if the generation ever exhausts.
        if let Some(next) = self.generation.checked_add(1) {
            self.generation = next;
        } else {
            self.enabled = false;
        }
    }

    fn record(&mut self, generation: Option<u64>, tag: OutputTag, priority: Priority, text: &str) {
        if !self.enabled || generation != Some(self.generation) {
            return;
        }
        let mut end = text.len().min(MAX_HISTORY_TEXT);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let charge = HISTORY_ITEM_CHARGE + end;
        while self.items.len() >= MAX_HISTORY_ENTRIES || self.charged + charge > MAX_HISTORY_BYTES {
            let Some(old) = self.items.pop_front() else {
                return;
            };
            self.charged -= HISTORY_ITEM_CHARGE + old.text.len();
        }
        let Some(prefix) = text.get(..end) else {
            return;
        };
        self.items.push_back(HistoryItem {
            summary: HistorySummary {
                tag,
                priority,
                stage: HistoryStage::Attempted,
                truncated: end != text.len(),
                stale_terminal: false,
                accepted: false,
                started: false,
            },
            text: prefix.into(),
        });
        self.charged += charge;
    }

    fn update(&mut self, tag: OutputTag, event: NativeEvent, current: bool) {
        if let Some(item) = self.items.iter_mut().find(|item| item.summary.tag == tag) {
            let summary = &mut item.summary;
            summary.stage = match event {
                NativeEvent::Accepted => {
                    summary.accepted = true;
                    HistoryStage::Accepted
                }
                NativeEvent::Started => {
                    summary.started = true;
                    HistoryStage::Started
                }
                NativeEvent::Paused => HistoryStage::Paused,
                NativeEvent::Resumed => HistoryStage::Started,
                NativeEvent::Completed => HistoryStage::Completed,
                NativeEvent::Cancelled => HistoryStage::Cancelled,
                NativeEvent::Failed => HistoryStage::Failed,
                NativeEvent::Unknown => HistoryStage::Unknown,
                NativeEvent::Mark(_) => return,
            };
            if event.terminal() {
                summary.stale_terminal = !current;
            }
        }
    }
}

// Three fixed invisible render slots in the existing ledger, one
// ordinary (reading/background), one interactive, one critical.
// A slot is never an extra capacity allowance.
// No payload or scratch is owned by this record. The worker token
// keeps its charge alive even after cancellation, until actual drop.
const RENDER_CLASSES: usize = 3;

fn render_class(priority: Priority) -> usize {
    match priority {
        Priority::Background | Priority::Reading => 0,
        Priority::Interactive => 1,
        Priority::Critical => 2,
    }
}

/// Independent CPU preparation, not a native owner or a queued task.
/// Borrowed input remains owned by the semantic producer; the bounded
/// settings Arc is charged by the exact reservation. No engine borrow.
#[must_use = "run or drop this charged preparation"]
pub struct FencedSpeechPreparation<'a> {
    origin: &'a OutputOrigin,
    priority: Priority,
    text: &'a str,
    marks: &'a [SpeechMark],
    render: DetachedRender,
}

#[must_use = "run or drop this charged reading preparation"]
pub struct FencedPagePreparation<'a, 'cursor> {
    reading: &'a mut FencedPageReading<'cursor>,
    binding: PageLineBinding,
    render: DetachedRender,
}

struct DetachedRender {
    policy: AdmissionPolicy,
    profile: NativePronunciation,
    stage_limit: usize,
    generation: Weak<AtomicU64>,
    dictionary: Arc<[okur_core::dictionary::DictionaryEntry]>,
    permit: RenderPermit, // last: dictionary released before charge
}

impl FencedSpeechPreparation<'_> {
    pub fn run(self) -> Result<OutputTag, ErrorCode> {
        self.render
            .run(self.origin, self.priority, &[self.text], self.marks)
    }
}

impl FencedPagePreparation<'_, '_> {
    pub fn run(self) -> Result<OutputTag, ErrorCode> {
        let ReadingPiece {
            binding,
            chunks,
            next_line,
            next_sentence,
            next_mark,
            ..
        } = reading_piece(self.reading)?;
        if binding != self.binding {
            return Err(ErrorCode::Stale);
        }
        let marks = [SpeechMark {
            id: binding.mark,
            byte_offset: 0,
        }];
        let tag = self.render.run(
            &self.reading.session.origin,
            Priority::Reading,
            &chunks,
            &marks,
        )?;
        self.reading.next_line = next_line;
        self.reading.next_sentence = next_sentence;
        self.reading.next_sentence_mark = next_mark;
        Ok(tag)
    }
}

struct FragmentRender<'a> {
    plan: okur_core::pronounce::WholeUnitPlan,
    parts: [&'a str; 3],
    from: usize,
    preflight_all: bool,
}

#[derive(Clone, Copy)]
struct AudibleRange {
    start: usize,
    end: usize,
    next: usize,
}

impl DetachedRender {
    fn run(
        self,
        origin: &OutputOrigin,
        priority: Priority,
        chunks: &[&str],
        marks: &[SpeechMark],
    ) -> Result<OutputTag, ErrorCode> {
        self.run_with_fragment(origin, priority, chunks, marks, None)
            .map(|(tag, _)| tag)
    }

    // A fragmented resident unit must fit every bounded stage before
    // publishing even its first piece. Use the existing charged worker,
    // drop each temporary immediately, and never hold the output ledger
    // over the scan. No source or rendered whole-unit copy is retained.
    fn run_with_fragment(
        self,
        origin: &OutputOrigin,
        priority: Priority,
        chunks: &[&str],
        marks: &[SpeechMark],
        fragment: Option<FragmentRender<'_>>,
    ) -> Result<(OutputTag, Option<AudibleRange>), ErrorCode> {
        let Self {
            policy,
            profile,
            stage_limit,
            generation,
            dictionary,
            permit,
        } = self;
        let port = OutputPort(permit.owner.clone());
        if !generation
            .upgrade()
            .is_some_and(|current| current.load(Ordering::Acquire) == profile.manager_revision)
        {
            drop(dictionary);
            return Err(ErrorCode::Stale);
        }
        // Avoid starting known-obsolete expensive work. This check
        // never replaces the final commitment under the original origin.
        match port.reading_or_output_current(origin, priority) {
            Ok(true) => {}
            result => {
                drop(dictionary);
                return Err(result.err().unwrap_or(ErrorCode::Stale));
            }
        }
        let preparation = NativePreparation {
            profile,
            dictionary: &dictionary,
            stage_limit,
        };
        let result = (|| -> Result<(Box<str>, Option<AudibleRange>), ErrorCode> {
            let Some(fragment) = fragment else {
                return Ok((OutputPort::render_pronounced(chunks, preparation)?, None));
            };
            let mut offset = fragment.from;
            let mut selected: Option<AudibleRange> = None;
            let mut following = false;
            while let Some((range, next)) = fragment.plan.next_parts(fragment.parts, offset)? {
                if !generation.upgrade().is_some_and(|current| {
                    current.load(Ordering::Acquire) == profile.manager_revision
                }) || !port.reading_or_output_current(origin, priority)?
                {
                    return Err(ErrorCode::Stale);
                }
                let source = okur_core::pronounce::WholeUnitPlan::slice_parts(
                    fragment.parts,
                    range.clone(),
                )?;
                // A successful empty render is silent source, NOT a
                // native utterance or semantic completion. Any other
                // renderer failure refuses the original preparation.
                let audible = match OutputPort::render_pronounced(&source, preparation) {
                    Ok(text) => {
                        drop(text);
                        true
                    }
                    Err(ErrorCode::Partial) => false,
                    Err(error) => return Err(error),
                };
                if !following {
                    if let Some(first) = selected.as_mut() {
                        if audible {
                            following = true;
                            if !fragment.preflight_all {
                                break;
                            }
                        } else {
                            // Attach trailing silent source to the
                            // preceding genuine terminal checkpoint.
                            first.next = next;
                        }
                    } else if audible {
                        selected = Some(AudibleRange {
                            start: range.start,
                            end: range.end,
                            next,
                        });
                    }
                }
                offset = next;
            }
            // A wholly silent unit still has no native completion
            // witness. Do not fabricate one or advance its cursor.
            let selected = selected.ok_or(ErrorCode::Partial)?;
            let source = okur_core::pronounce::WholeUnitPlan::slice_parts(
                fragment.parts,
                selected.start..selected.end,
            )?;
            if !generation
                .upgrade()
                .is_some_and(|current| current.load(Ordering::Acquire) == profile.manager_revision)
                || !port.reading_or_output_current(origin, priority)?
            {
                return Err(ErrorCode::Stale);
            }
            Ok((
                OutputPort::render_pronounced(&source, preparation)?,
                Some(selected),
            ))
        })();
        drop(dictionary);
        let (rendered, selected) = result?;
        let ledger = port.ledger()?;
        let tag = port.finish_payload(
            ledger,
            origin,
            priority,
            stage_limit,
            marks,
            policy,
            Some(permit),
            rendered,
            Some((&generation, profile.manager_revision)),
            || {},
        )?;
        Ok((tag, selected))
    }
}

struct RenderReservation {
    id: u64,
    priority: Priority,
    reading_session: Option<u64>,
    charge: usize,
}

struct RenderPermit {
    owner: Arc<Inner>,
    id: u64,
    class: usize,
}

impl Drop for RenderPermit {
    fn drop(&mut self) {
        if self
            .owner
            .render_owner
            .get(self.class)
            .is_some_and(|owner| {
                owner
                    .compare_exchange(self.id, 0, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            })
        {
            self.owner.work.wake();
        }
    }
}

struct Ledger {
    route: Route,
    route_draining: bool,
    speech_policy: SpeechPolicy,
    native_manager_revision: Option<u64>,
    next_id: u64,
    next_render: u64,
    rendering: [Option<RenderReservation>; RENDER_CLASSES],
    next_probe: u64,
    last_reported_probe: u64,
    last_started_reading_command: u64,
    reading_document: Option<BoundReadingDocument>,
    reading_has_committed: bool,
    critical_burst: usize,
    entries: Vec<Entry>,
    charged: usize,
    health: Option<Health>,
    counts: Accounting,
    history: History,
    cue: AuxiliarySelection,
    tactile: AuxiliarySelection,
}

impl Ledger {
    fn auxiliary(&mut self, modality: AuxiliaryModality) -> &mut AuxiliarySelection {
        match modality {
            AuxiliaryModality::Cue => &mut self.cue,
            AuxiliaryModality::Tactile => &mut self.tactile,
        }
    }

    fn rendering_count(&self) -> usize {
        self.rendering.iter().flatten().count()
    }

    fn occupied(&self) -> usize {
        self.entries.len() + self.rendering_count()
    }

    fn reap_render(&mut self, owners: &[AtomicU64; RENDER_CLASSES]) {
        for (slot, owner) in self.rendering.iter_mut().zip(owners) {
            if slot
                .as_ref()
                .is_some_and(|r| r.id != owner.load(Ordering::Acquire))
            {
                if let Some(r) = slot.take() {
                    self.charged -= r.charge;
                }
            }
        }
    }

    fn class_ceiling(class: Priority) -> usize {
        let mut maximum = MAX_OUTPUT_BYTES;
        if class != Priority::Critical {
            maximum -= CRITICAL_RESERVED_BYTES;
        }
        if class != Priority::Interactive {
            maximum -= INTERACTIVE_RESERVED_BYTES;
        }
        maximum
    }

    // Same reserve calculation for a new preparation and additional
    // backing of an existing entry. Backing consumes no extra slot.
    fn capacity_for(&self, capacity_class: Priority) -> (usize, usize) {
        let (mut slots, mut bytes) = (MAX_OUTPUTS, MAX_OUTPUT_BYTES);
        for (class, reserved_slots, reserved_bytes) in [
            (
                Priority::Critical,
                CRITICAL_RESERVED_SLOTS,
                CRITICAL_RESERVED_BYTES,
            ),
            (
                Priority::Interactive,
                INTERACTIVE_RESERVED_SLOTS,
                INTERACTIVE_RESERVED_BYTES,
            ),
        ] {
            if class != capacity_class {
                let (used_slots, used_bytes) = self
                    .entries
                    .iter()
                    .filter(|entry| entry.priority == class)
                    .fold((0usize, 0usize), |(count, bytes), entry| {
                        (count + 1, bytes + entry.charge)
                    });
                let (used_slots, used_bytes) = self
                    .rendering
                    .iter()
                    .flatten()
                    .filter(|r| r.priority == class)
                    .fold((used_slots, used_bytes), |(slots, bytes), r| {
                        (slots + 1, bytes + r.charge)
                    });
                slots -= reserved_slots.saturating_sub(used_slots);
                bytes -= reserved_bytes.saturating_sub(used_bytes);
            }
        }
        (slots, bytes)
    }

    fn retire(&mut self, index: usize, event: NativeEvent) {
        let entry = self.entries.remove(index);
        self.charged -= entry.charge;
        self.counts.retired = self.counts.retired.saturating_add(1);
        let counter = match event {
            NativeEvent::Completed => &mut self.counts.completed,
            NativeEvent::Cancelled
                if matches!(
                    entry.stage,
                    Stage::Pending | Stage::Prepared | Stage::NativeReady
                ) =>
            {
                &mut self.counts.cancelled_before_dispatch
            }
            NativeEvent::Cancelled => &mut self.counts.interrupted,
            NativeEvent::Failed => &mut self.counts.failed,
            _ => &mut self.counts.unknown,
        };
        *counter = counter.saturating_add(1);
    }
}

struct Inner {
    incarnation: u64,
    admission: CommandAdmission,
    session: SessionId,
    ledger: Mutex<Ledger>,
    // 0 ordinary, 1 exact profile awaiting verified native binding,
    // 2 failed profile: sticky disarm for this owner/session.
    profile_gate: AtomicU64,
    profile_owner_claimed: std::sync::atomic::AtomicBool,
    // One exclusive prepared owner; zero means no live token. IDs are
    // never reused even when priority changes dispatch ordering.
    prepared_owner: AtomicU64,
    render_owner: [AtomicU64; RENDER_CLASSES],
    // Exact attempted inventory, plus independently claimed failure and
    // terminal-seen bits. Zero alone permits another native attempt.
    native_owner: AtomicU64,
    // Actual invoked manager identity survives logical route retirement.
    native_manager_owner: AtomicU64,
    // Shared Rust payload ownership, distinct from actual backend release.
    payload_owner: AtomicU64,
    // At most one retained nonterminal receipt; blocks terminal overtaking.
    progress_owner: AtomicU64,
    cue_lifetime: AuxiliaryLifetime,
    tactile_lifetime: AuxiliaryLifetime,
    // Selective reading interruption, never a replacement output epoch.
    preempted_native: AtomicU64,
    active_reading: AtomicU64,
    native_reading: AtomicU64,
    selective_cancel: AtomicWaker,
    work: AtomicWaker,
}

impl Inner {
    fn auxiliary_lifetime(&self, modality: AuxiliaryModality) -> &AuxiliaryLifetime {
        match modality {
            AuxiliaryModality::Cue => &self.cue_lifetime,
            AuxiliaryModality::Tactile => &self.tactile_lifetime,
        }
    }

    fn native_terminal(&self, id: u64) {
        // Called under the ledger, so no replacement dispatch can start
        // during this transition. A concurrent failure claimant keeps its
        // exact slot until its epoch decision resolves.
        let _ = self
            .native_owner
            .try_update(Ordering::AcqRel, Ordering::Acquire, |word| {
                if word & NATIVE_ID_MASK != id {
                    None
                } else if word & NATIVE_FAILURE_CLAIM != 0 {
                    Some(word | NATIVE_TERMINAL_SEEN)
                } else {
                    Some(0)
                }
            });
        self.native_reading.store(0, Ordering::Release);
    }

    fn release_failure_claim(&self, id: u64) {
        let _ = self
            .native_owner
            .try_update(Ordering::AcqRel, Ordering::Acquire, |word| {
                if word & NATIVE_ID_MASK != id || word & NATIVE_FAILURE_CLAIM == 0 {
                    None
                } else if word & NATIVE_TERMINAL_SEEN != 0 {
                    Some(0)
                } else {
                    Some(id)
                }
            });
        self.work.wake();
    }
}

/// One W2-owned output port for the shared session. The checkpoint
/// supports one selected speech route and one native in-flight utterance.
/// Braille must later have an independent native lane and health lease.
#[derive(Clone)]
pub struct OutputPort(Arc<Inner>);

/// Independent control: no ledger lock, engine, ordinary slot or backend
/// invocation. The native cancellation owner must observe the new epoch.
#[derive(Clone)]
pub struct OutputControl(Arc<Inner>);

impl OutputControl {
    pub fn epoch(&self) -> u64 {
        self.0.admission.output_state().epoch
    }
    pub fn register_cancel_waker(&self, waker: &Waker) {
        self.0.admission.register_output_cancel_waker(waker);
        self.0.selective_cancel.register(waker);
    }

    /// Query the exact attempted native handle for global epoch retirement
    /// or a committed selective reading interruption. Register then check
    /// again on the native cancellation owner; never stop a different handle.
    /// A true result is a cancellation request, not terminal evidence.
    pub fn cancellation_requested(&self, tag: OutputTag) -> bool {
        let owner = self.0.native_owner.load(Ordering::Acquire);
        tag.port == self.0.incarnation
            && tag.session == self.0.session
            && owner & NATIVE_ID_MASK == tag.id
            && owner & NATIVE_TERMINAL_SEEN == 0
            && (owner & NATIVE_FAILURE_CLAIM != 0
                || !self.0.admission.output_health_current(tag.epoch)
                || !self.0.admission.output_document_current(tag.document_epoch)
                || self.0.preempted_native.load(Ordering::Acquire) == tag.id
                || {
                    let reading = self.0.native_reading.load(Ordering::Acquire);
                    reading != 0 && self.0.active_reading.load(Ordering::Acquire) != reading
                })
    }

    pub fn interrupt(&self) -> Result<u64, ErrorCode> {
        self.revoke(OutputAvailability::Unknown)
    }
    pub fn mute(&self) -> Result<u64, ErrorCode> {
        self.revoke(OutputAvailability::MutedWithoutAlternative)
    }
    pub fn backend_lost(&self) -> Result<u64, ErrorCode> {
        self.revoke(OutputAvailability::Unavailable)
    }

    /// Independent watchdog for a specific attempted native dispatch.
    /// Unlike backend_lost (a current route-level observation), delayed
    /// operation failure must not invalidate an unrelated utterance.
    /// Success requests cancellation; it does not acknowledge release.
    pub fn native_operation_lost(&self, tag: OutputTag) -> Result<u64, ErrorCode> {
        self.native_operation_lost_at_boundary(tag, || {})
    }

    fn native_operation_lost_at_boundary(
        &self,
        tag: OutputTag,
        after_claim: impl FnOnce(),
    ) -> Result<u64, ErrorCode> {
        let expected = self.0.admission.output_state();
        if tag.port != self.0.incarnation
            || tag.session != self.0.session
            || tag.epoch != expected.epoch
            || expected.availability != OutputAvailability::Usable
            || self
                .0
                .native_owner
                .compare_exchange(
                    tag.id,
                    tag.id | NATIVE_FAILURE_CLAIM,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_err()
        {
            return Err(ErrorCode::Stale);
        }
        // The claim and actual terminal release compete on the same
        // atomic. If terminal won first, the CAS above cannot succeed.
        // If the claim won first, terminal can drain its resource but
        // replacement dispatch cannot start before this decision resolves.
        after_claim();
        let result = match self
            .0
            .admission
            .advance_output_state(expected, OutputAvailability::Unavailable)
        {
            Ok(next) => Ok(next.epoch),
            Err(crate::command_admission::ActivationError::Stale) => Err(ErrorCode::Stale),
            Err(_) => {
                self.0.admission.emergency_stop();
                Err(ErrorCode::Fault)
            }
        };
        self.0.release_failure_claim(tag.id);
        result
    }
    pub fn emergency_stop(&self) -> Result<u64, ErrorCode> {
        self.0.admission.emergency_stop();
        self.0.cue_lifetime.wake.wake();
        self.0.tactile_lifetime.wake.wake();
        Ok(self.epoch())
    }
    fn revoke(&self, availability: OutputAvailability) -> Result<u64, ErrorCode> {
        loop {
            let expected = self.0.admission.output_state();
            match self
                .0
                .admission
                .advance_output_state(expected, availability)
            {
                Ok(next) => {
                    self.0.work.wake();
                    return Ok(next.epoch);
                }
                Err(crate::command_admission::ActivationError::Stale) => continue,
                Err(_) => {
                    self.0.admission.emergency_stop();
                    return Err(ErrorCode::Fault);
                }
            }
        }
    }
}

#[derive(Clone, Copy, Default)]
struct AdmissionPolicy {
    history_eligible: bool,
    // Captured before detached rendering, never refreshed on publication.
    history_generation: Option<u64>,
    interrupt_reading: bool,
    page_line: Option<PageLineBinding>,
    plain_fragment: Option<PlainFragmentBinding>,
    document_window: bool,
    completion_bound: bool,
    native_plan: Option<NativeSpeechPlan>,
    // Transient checked renderer allowance, drawn from the same ledger.
    // Zero is the exact-size ordinary logical payload path.
    render_scratch: usize,
}

impl OutputPort {
    pub fn new(
        admission: CommandAdmission,
        session: SessionId,
        route: Route,
    ) -> Result<Self, ErrorCode> {
        if route.backend_revision == 0 || route.settings_revision == 0 {
            return Err(ErrorCode::InvalidVersion);
        }
        let incarnation = NEXT_PORT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .map_err(|_| ErrorCode::Fault)?;
        if !admission.claim_output_owner() {
            return Err(ErrorCode::Busy);
        }
        let port = Self(Arc::new(Inner {
            incarnation,
            admission,
            session,
            ledger: Mutex::new(Ledger {
                route,
                route_draining: false,
                speech_policy: SpeechPolicy::Full,
                native_manager_revision: None,
                next_id: 1,
                next_render: 1,
                rendering: std::array::from_fn(|_| None),
                next_probe: 1,
                last_reported_probe: 0,
                last_started_reading_command: 0,
                reading_document: None,
                reading_has_committed: false,
                critical_burst: 0,
                entries: Vec::with_capacity(MAX_OUTPUTS),
                charged: 0,
                health: None,
                counts: Accounting::default(),
                history: History::new(),
                cue: AuxiliarySelection::default(),
                tactile: AuxiliarySelection::default(),
            }),
            profile_gate: AtomicU64::new(0),
            profile_owner_claimed: std::sync::atomic::AtomicBool::new(false),
            prepared_owner: AtomicU64::new(0),
            render_owner: std::array::from_fn(|_| AtomicU64::new(0)),
            native_owner: AtomicU64::new(0),
            native_manager_owner: AtomicU64::new(0),
            payload_owner: AtomicU64::new(0),
            progress_owner: AtomicU64::new(0),
            cue_lifetime: AuxiliaryLifetime::default(),
            tactile_lifetime: AuxiliaryLifetime::default(),
            preempted_native: AtomicU64::new(0),
            active_reading: AtomicU64::new(0),
            native_reading: AtomicU64::new(0),
            selective_cancel: AtomicWaker::new(),
            work: AtomicWaker::new(),
        }));
        port.control().interrupt()?;
        Ok(port)
    }

    pub fn control(&self) -> OutputControl {
        OutputControl(self.0.clone())
    }

    fn ledger(&self) -> Result<MutexGuard<'_, Ledger>, ErrorCode> {
        self.0.ledger.try_lock().map_err(|_| ErrorCode::Busy)
    }

    pub fn register_work_waker(&self, waker: &Waker) {
        self.0.work.register(waker);
    }

    pub fn health_ticket(&self) -> Result<HealthTicket, ErrorCode> {
        let mut ledger = self.ledger()?;
        match self.0.profile_gate.load(Ordering::Acquire) {
            0 => {}
            1 => return Err(ErrorCode::Busy),
            _ => return Err(ErrorCode::Stale),
        }
        if ledger.route_draining {
            self.reap_pending(&mut ledger)?;
            if self.0.native_owner.load(Ordering::Acquire) != 0
                || self.0.payload_owner.load(Ordering::Acquire) != 0
                || ledger.occupied() != 0
            {
                return Err(ErrorCode::Busy);
            }
            ledger.route_draining = false;
        }
        let probe = ledger.next_probe;
        ledger.next_probe = probe.checked_add(1).ok_or(ErrorCode::Fault)?;
        Ok(HealthTicket {
            port: self.0.incarnation,
            probe,
            issued_at: Instant::now(),
            state: self.0.admission.output_state(),
            route: ledger.route,
        })
    }

    /// Settings owner selects or disables an optional modality. This
    /// invalidates only that modality's discovery evidence, not speech
    /// or the other optional modality. No native effect occurs here.
    pub fn select_auxiliary(
        &self,
        modality: AuxiliaryModality,
        route: Option<Route>,
    ) -> Result<(), ErrorCode> {
        if route.is_some_and(|route| route.backend_revision == 0 || route.settings_revision == 0) {
            return Err(ErrorCode::InvalidVersion);
        }
        if !self.0.admission.output_session_alive() {
            return Err(ErrorCode::Stale);
        }
        let mut ledger = self.ledger()?;
        let selected = ledger.auxiliary(modality);
        if selected.route != route {
            let revision = selected.revision.checked_add(1).ok_or(ErrorCode::Fault)?;
            *selected = AuxiliarySelection {
                route,
                revision,
                ..AuxiliarySelection::default()
            };
            let lifetime = self.0.auxiliary_lifetime(modality);
            lifetime.selected.store(revision, Ordering::Release);
            drop(ledger);
            lifetime.wake.wake();
        }
        Ok(())
    }

    /// Claim only the exact selected optional owner lifecycle. Even a
    /// PresentUnqualified discovery does not authorize native delivery,
    /// nor does this claim add any payload or allocation allowance.
    /// Old owner drain is required before replacement.
    pub fn claim_auxiliary_owner(
        &self,
        modality: AuxiliaryModality,
        route: Route,
    ) -> Result<AuxiliaryOwner, ErrorCode> {
        let mut ledger = self.ledger()?;
        if !self.0.admission.output_session_alive() {
            return Err(ErrorCode::Stale);
        }
        let selected = ledger.auxiliary(modality);
        if selected.route != Some(route) || selected.revision == 0 {
            return Err(ErrorCode::Stale);
        }
        let selection = selected.revision;
        let lifetime = self.0.auxiliary_lifetime(modality);
        lifetime
            .owner
            .compare_exchange(0, selection, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| ErrorCode::Busy)?;
        Ok(AuxiliaryOwner {
            port: Arc::downgrade(&self.0),
            modality,
            selection,
            route,
            released: false,
        })
    }

    pub fn auxiliary_probe(
        &self,
        modality: AuxiliaryModality,
    ) -> Result<AuxiliaryProbe, ErrorCode> {
        if !self.0.admission.output_session_alive() {
            return Err(ErrorCode::Stale);
        }
        let mut ledger = self.ledger()?;
        let selected = ledger.auxiliary(modality);
        if selected.route.is_none() {
            return Err(ErrorCode::Unsupported);
        }
        let probe = selected.next_probe.checked_add(1).ok_or(ErrorCode::Fault)?;
        selected.next_probe = probe;
        Ok(AuxiliaryProbe {
            port: self.0.incarnation,
            modality,
            selection: selected.revision,
            probe,
            issued_at: Instant::now(),
        })
    }

    /// Record discovery evidence only, never a playback or tactile
    /// receipt. Old, duplicate and out-of-order probes cannot revive a
    /// disabled/reselected modality. None of these states arm W1.
    pub fn report_auxiliary(
        &self,
        ticket: AuxiliaryProbe,
        evidence: AuxiliaryEvidence,
        observed_at: Instant,
    ) -> Result<AuxiliaryStatus, ErrorCode> {
        let mut ledger = self.ledger()?;
        let now = Instant::now();
        if !self.0.admission.output_session_alive()
            || ticket.port != self.0.incarnation
            || observed_at < ticket.issued_at
            || !now
                .checked_duration_since(observed_at)
                .is_some_and(|age| age < OUTPUT_HEALTH_LEASE)
        {
            return Err(ErrorCode::Stale);
        }
        let selected = ledger.auxiliary(ticket.modality);
        if selected.route.is_none()
            || ticket.selection != selected.revision
            || ticket.probe <= selected.last_reported
            || selected.observed_at.is_some_and(|at| observed_at < at)
        {
            return Err(ErrorCode::Stale);
        }
        selected.last_reported = ticket.probe;
        selected.observed_at = Some(observed_at);
        selected.evidence = Some(evidence);
        Ok(selected.status(now))
    }

    /// Expiry is checked on every read; discovery never becomes durable
    /// readiness. This bounded status is not an authorization for output.
    pub fn auxiliary_status(
        &self,
        modality: AuxiliaryModality,
    ) -> Result<AuxiliaryStatus, ErrorCode> {
        let mut ledger = self.ledger()?;
        if !self.0.admission.output_session_alive() {
            return Err(ErrorCode::Stale);
        }
        Ok(ledger.auxiliary(modality).status(Instant::now()))
    }

    /// Trusted settings owner applies the existing speech mode. Mode
    /// changes retire the old epoch and require fresh native evidence
    /// before any new output. Deliberate mute is not a backend fault.
    /// No settings persistence, input route, or alternate modality is
    /// enabled here. Callers must serialize actual settings ownership.
    pub fn set_speech_mode(
        &self,
        mode: okur_core::settings::SpeechMode,
        less: okur_core::settings::LessSpeech,
    ) -> Result<OutputState, ErrorCode> {
        let mut ledger = self.ledger()?;
        let policy = SpeechPolicy::from_settings(mode, less);
        if policy == ledger.speech_policy {
            return Ok(self.0.admission.output_state());
        }
        if policy == SpeechPolicy::Muted {
            self.control().mute()?;
        } else {
            self.control().interrupt()?;
        }
        ledger.speech_policy = policy;
        ledger.health = None;
        ledger.route_draining = true;
        self.0.active_reading.store(0, Ordering::Release);
        Ok(self.0.admission.output_state())
    }

    /// A stale probe cannot restore an interrupted/replaced route. Usability
    /// must come from a native health probe, not configuration or acceptance.
    /// Renewal changes only the lease, never the original origin deadline.
    pub fn report_health(
        &self,
        ticket: HealthTicket,
        evidence: HealthEvidence,
    ) -> Result<OutputState, ErrorCode> {
        let mut ledger = self.ledger()?;
        if self.0.profile_gate.load(Ordering::Acquire) != 0
            || ledger.route_draining
            || ticket.port != self.0.incarnation
            || ticket.probe <= ledger.last_reported_probe
            || ticket.route != ledger.route
            || ticket.state != self.0.admission.output_state()
        {
            return Err(ErrorCode::Stale);
        }
        // A successful device probe cannot override intentional mute.
        let evidence = if ledger.speech_policy == SpeechPolicy::Muted {
            HealthEvidence::Muted
        } else {
            evidence
        };
        let (availability, proof) = match evidence {
            HealthEvidence::SelectedUsable { observed_at } => {
                let now = Instant::now();
                let expires_at = observed_at
                    .checked_add(OUTPUT_HEALTH_LEASE)
                    .ok_or(ErrorCode::Deadline)?;
                if observed_at < ticket.issued_at
                    || observed_at > now
                    || expires_at <= now
                    || ledger.health.is_some_and(|h| observed_at <= h.observed_at)
                {
                    return Err(ErrorCode::Stale);
                }
                (OutputAvailability::Usable, Some((observed_at, expires_at)))
            }
            HealthEvidence::Muted => (OutputAvailability::MutedWithoutAlternative, None),
            HealthEvidence::Unavailable => (OutputAvailability::Unavailable, None),
            HealthEvidence::Unknown => (OutputAvailability::Unknown, None),
        };
        // A gap in verified usability is a revocation even when the new
        // probe succeeds. Never resurrect the old native epoch.
        let uninterrupted =
            availability != OutputAvailability::Usable || self.health(&ledger).is_ok();
        let next = if availability == ticket.state.availability && uninterrupted {
            ticket.state
        } else {
            self.0
                .admission
                .advance_output_state(ticket.state, availability)
                .map_err(|_| ErrorCode::Stale)?
        };
        if let Some((_, expires_at)) = proof {
            self.0
                .admission
                .record_output_health_deadline(next, expires_at)
                .map_err(|_| ErrorCode::Stale)?;
        }
        ledger.health = proof.map(|(observed_at, expires_at)| Health {
            epoch: next.epoch,
            observed_at,
            expires_at,
        });
        if self.0.admission.output_state() != next {
            ledger.health = None;
            return Err(ErrorCode::Stale);
        }
        ledger.last_reported_probe = ticket.probe;
        drop(ledger);
        if next.epoch != ticket.state.epoch {
            self.0.work.wake();
        }
        Ok(next)
    }

    /// The native monitor must call on its independent timer, even when no
    /// semantic work arrives. W1 preparation must cap eligibility by this
    /// lease; W1 rejects an eligibility deadline beyond the recorded proof.
    pub fn health_deadline(&self) -> Result<Instant, ErrorCode> {
        let ledger = self.ledger()?;
        self.health(&ledger).map(|h| h.expires_at)
    }

    pub fn expire_health(&self) -> Result<(), ErrorCode> {
        // The native timer does not wait for ledger, engine, or backend.
        // The ledger's cached health is unusable after epoch retirement.
        if self
            .0
            .admission
            .expire_output_health()
            .map_err(|_| ErrorCode::Fault)?
        {
            self.0.work.wake();
        }
        Ok(())
    }

    pub fn replace_route(&self, route: Route) -> Result<(), ErrorCode> {
        let mut ledger = self.ledger()?;
        if self.0.profile_gate.load(Ordering::Acquire) != 0 {
            return Err(ErrorCode::Busy);
        }
        if route.backend_revision < ledger.route.backend_revision
            || route.settings_revision < ledger.route.settings_revision
            || route == ledger.route
        {
            return Err(ErrorCode::InvalidVersion);
        }
        self.replace_route_locked(&mut ledger, route)
    }

    fn replace_route_locked(&self, ledger: &mut Ledger, route: Route) -> Result<(), ErrorCode> {
        self.control().interrupt()?;
        ledger.route = route;
        ledger.native_manager_revision = None;
        ledger.health = None;
        ledger.route_draining = true;
        Ok(())
    }

    pub(super) fn claim_profile_owner(&self) -> Result<(), ErrorCode> {
        if !self.0.admission.output_session_alive() {
            return Err(ErrorCode::Stale);
        }
        self.0
            .profile_owner_claimed
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| ())
            .map_err(|_| ErrorCode::Busy)
    }

    /// Start one selected-profile replacement on the original port. This
    /// is the same route retirement as replace_route, with an additional
    /// native-binding fence. No provider call or fresh health is granted.
    pub(super) fn begin_profile_route(&self, expected: Route) -> Result<Route, ErrorCode> {
        let mut ledger = self.ledger()?;
        if ledger.route != expected || !self.0.admission.output_session_alive() {
            return Err(ErrorCode::Stale);
        }
        let replacement = Route {
            backend_revision: expected
                .backend_revision
                .checked_add(1)
                .ok_or(ErrorCode::InvalidVersion)?,
            settings_revision: expected
                .settings_revision
                .checked_add(1)
                .ok_or(ErrorCode::InvalidVersion)?,
        };
        self.0
            .profile_gate
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| ErrorCode::Busy)?;
        if let Err(error) = self.replace_route_locked(&mut ledger, replacement) {
            self.0.profile_gate.store(2, Ordering::Release);
            return Err(error);
        }
        Ok(replacement)
    }

    /// The sole native owner calls this only after actual original owner
    /// release, exact selected native readback and new manager construction.
    /// No health proof is fabricated: a fresh probe must still succeed.
    pub(super) fn bind_profile_route(
        &self,
        expected: Route,
        manager: u64,
    ) -> Result<(), ErrorCode> {
        let mut ledger = self.ledger()?;
        if ledger.route != expected
            || manager == 0
            || self.0.profile_gate.load(Ordering::Acquire) != 1
            || !self.0.admission.output_session_alive()
        {
            return Err(ErrorCode::Stale);
        }
        self.reap_pending(&mut ledger)?;
        if self.0.native_owner.load(Ordering::Acquire) != 0
            || self.0.payload_owner.load(Ordering::Acquire) != 0
            || ledger.occupied() != 0
        {
            return Err(ErrorCode::Busy);
        }
        ledger.native_manager_revision = Some(manager);
        self.0
            .profile_gate
            .compare_exchange(1, 0, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| ErrorCode::Stale)?;
        Ok(())
    }

    pub(super) fn profile_route_current(
        &self,
        expected: Route,
        manager: u64,
    ) -> Result<u64, ErrorCode> {
        let ledger = self.ledger()?;
        if ledger.route != expected || ledger.native_manager_revision != Some(manager) {
            return Err(ErrorCode::Stale);
        }
        self.health(&ledger).map(|health| health.epoch)
    }

    /// Independent fail-closed cut. Do not wait for a held ledger, do not
    /// acknowledge terminal or release. Recovery needs a new owner/session.
    pub(super) fn fail_profile_route(&self) {
        self.0.profile_gate.store(2, Ordering::Release);
        let _ = self.control().backend_lost();
    }

    /// Advisory native reconfiguration gate for the exact replacement
    /// route. The one native owner serializes its actual settings/device
    /// call against handle retirement. No native effect inside this lock.
    /// Do not configure a backend while its old native inventory is live.
    pub fn route_ready(&self, expected: Route) -> Result<bool, ErrorCode> {
        let mut ledger = self.ledger()?;
        if ledger.route != expected {
            return Err(ErrorCode::Stale);
        }
        self.reap_pending(&mut ledger)?;
        Ok(self.0.native_owner.load(Ordering::Acquire) == 0
            && self.0.payload_owner.load(Ordering::Acquire) == 0
            && ledger.occupied() == 0)
    }

    fn health(&self, ledger: &Ledger) -> Result<Health, ErrorCode> {
        let state = self.0.admission.output_state();
        if self.0.profile_gate.load(Ordering::Acquire) != 0
            || !self.0.admission.output_session_alive()
        {
            return Err(ErrorCode::Stale);
        }
        ledger
            .health
            .filter(|h| {
                h.epoch == state.epoch
                    && state.availability == OutputAvailability::Usable
                    && Instant::now() < h.expires_at
                    && self.0.admission.output_health_current(h.epoch)
            })
            .ok_or(ErrorCode::Stale)
    }

    pub fn command_origin(&self, command: &CommandOutputOrigin) -> Result<OutputOrigin, ErrorCode> {
        let ledger = self.ledger()?;
        let health = self.health(&ledger)?;
        if command.sensitivity() != Sensitivity::Ordinary {
            return Err(ErrorCode::Protected);
        }
        if command.scope().session != self.0.session || command.output_epoch() != health.epoch {
            return Err(ErrorCode::Stale);
        }
        Ok(OutputOrigin {
            owner: Arc::downgrade(&self.0),
            identity: OriginIdentity {
                scope: command.scope_state(),
                generation: command.generation(),
                command: Some(command.command_id()),
                observation: None,
                correlated_observation: None,
                focus: None,
                sensitivity: command.sensitivity(),
            },
            authority: Authority::Command(command.clone()),
            epoch: health.epoch,
            reading_generation: command.reading_generation(),
            route: ledger.route,
            expires_at: health.expires_at.min(command.expires_at()),
        })
    }

    pub fn begin_observation(
        &self,
        source: SourceRef,
        sequence: SourceSequence,
    ) -> Result<ObservationCapture, ErrorCode> {
        let ledger = self.ledger()?;
        let health = self.health(&ledger)?;
        if source.session != self.0.session {
            return Err(ErrorCode::Stale);
        }
        let (lease, document_epoch) = self
            .0
            .admission
            .output_capture_lease(source)
            .ok_or(ErrorCode::Stale)?;
        Ok(ObservationCapture {
            owner: Arc::downgrade(&self.0),
            lease,
            document_epoch,
            source,
            sequence,
            epoch: health.epoch,
            reading_generation: self.0.admission.reading_generation(),
            route: ledger.route,
            expires_at: health.expires_at,
        })
    }

    /// Start once from a current, actually committed Say All command.
    /// The fixture seam conservatively accepts a root revision explicitly
    /// resolved by C1 and that exact object as the start anchor. W3 must
    /// validate richer committed anchor coverage before integration.
    /// No command route or input activation is added here.
    pub fn start_reading(
        &self,
        command: &CommandOutputOrigin,
        root: RevisionRef,
        anchor: ObjectRef,
    ) -> Result<ReadingSession, ErrorCode> {
        if !command.is_say_all() {
            return Err(ErrorCode::Unsupported);
        }
        let mut origin = self.command_origin(command)?;
        let mut ledger = self.ledger()?;
        let scope = command.scope_state();
        if scope.scope.root.is_none()
            || scope.scope.document.is_none()
            || scope.revision != Some(root)
            || scope.object != Some(root.object)
            || anchor != root.object
            || !anchor.belongs_to(scope.scope)
        {
            return Err(ErrorCode::Stale);
        }
        let id = command.command_id().get();
        if id <= ledger.last_started_reading_command {
            return Err(ErrorCode::Stale);
        }
        if self.0.active_reading.load(Ordering::Acquire) != 0 {
            return Err(ErrorCode::Busy);
        }
        if origin.reading_generation != self.0.admission.reading_generation()
            || !self.authority(&ledger, &origin)?
        {
            return Err(ErrorCode::Stale);
        }
        ledger.last_started_reading_command = id;
        // Retired guard must not follow a later original reading session.
        ledger.reading_document = None;
        ledger.reading_has_committed = false;
        origin.authority = Authority::Reading {
            original: command.clone(),
            session: id,
        };
        self.0.active_reading.store(id, Ordering::Release);
        Ok(ReadingSession {
            origin,
            root,
            anchor,
            id,
        })
    }

    /// D0/W3 common integration attaches its exact original transfer
    /// fence before admitting the first reading unit. Fixture-only
    /// sessions remain available for legacy regression isolation.
    /// The supplied fence must already be bound to this session's
    /// immutable root/scope/generation/document epoch and runtime lane.
    pub(crate) fn attach_reading_document(
        &self,
        session: &ReadingSession,
        fence: Arc<dyn ReadingDocumentFence>,
        requires_window: bool,
    ) -> Result<(), ErrorCode> {
        let mut ledger = self.ledger()?;
        if ledger.reading_document.is_some()
            || ledger.reading_has_committed
            || ledger.entries.iter().any(|entry|
                matches!(&entry.origin.authority, Authority::Reading { session: id, .. } if *id == session.id))
            || ledger.rendering.iter().flatten().any(|r| r.reading_session == Some(session.id))
        {
            return Err(ErrorCode::Busy);
        }
        if !fence.current(&self.0.admission)?
            || !self.presentation_current(&ledger, &session.origin, Priority::Reading)?
        {
            return Err(ErrorCode::Stale);
        }
        ledger.reading_document = Some(BoundReadingDocument {
            session: session.id,
            requires_window,
            fence,
        });
        Ok(())
    }

    /// The existing semantic producer supplies validated logical units,
    /// never raw transport fragments. Retain the same session for every
    /// unit; a short command lease is not renewed.
    pub fn submit_reading(
        &self,
        session: &ReadingSession,
        text: &str,
        marks: &[SpeechMark],
    ) -> Result<OutputTag, ErrorCode> {
        self.submit_marked(&session.origin, Priority::Reading, text, marks)
    }

    pub fn reading_session_current(&self, session: &ReadingSession) -> Result<bool, ErrorCode> {
        self.reading_is_current(&session.origin)
    }

    /// Isolated semantic fixture: the existing reducer owns the current
    /// prelinearized buffer and supplies its independently resolved root.
    /// Do not use this binding as W3 coverage or native offset proof.
    /// Only stored, complete line speech is eligible in this checkpoint.
    pub fn bind_page_reading<'a>(
        &self,
        session: ReadingSession,
        cursor: &'a mut okur_core::VirtualCursor,
    ) -> Result<FencedPageReading<'a>, ErrorCode> {
        self.bind_page_reading_unit(session, cursor, okur_core::settings::SayAllUnit::Line)
    }

    /// Paragraph mode borrows the existing prelinearized paragraph
    /// speech, never materializing a second list of the page's units.
    /// Sentence mode borrows the existing per-line semantic iterator,
    /// with bounded source inspection and no full-page unit list.
    pub fn bind_page_reading_unit<'a>(
        &self,
        session: ReadingSession,
        cursor: &'a mut okur_core::VirtualCursor,
        unit: okur_core::settings::SayAllUnit,
    ) -> Result<FencedPageReading<'a>, ErrorCode> {
        use okur_core::settings::SayAllUnit;
        if !self.reading_session_current(&session)? {
            return Err(ErrorCode::Stale);
        }
        if cursor.forms_mode_active || cursor.virtual_off || cursor.buffer.lines.is_empty() {
            return Err(ErrorCode::Unsupported);
        }
        let (next_line, next_sentence) = match unit {
            SayAllUnit::Sentence => sentence_start(cursor)?,
            SayAllUnit::Paragraph => (
                cursor
                    .buffer
                    .lines
                    .partition_point(|line| line.start_offset <= cursor.offset)
                    .saturating_sub(1),
                0,
            ),
            _ => (cursor.current_line_index(), 0),
        };
        Ok(FencedPageReading {
            session,
            cursor,
            next_line,
            next_sentence,
            next_sentence_mark: 1,
            unit,
        })
    }

    /// Advance the source line index only after the logical unit commits.
    /// Partial is not proof of document end. The name is retained for
    /// the existing adapter; paragraph mode uses its selected logical unit.
    pub fn submit_next_page_line(
        &self,
        reading: &mut FencedPageReading<'_>,
    ) -> Result<OutputTag, ErrorCode> {
        self.submit_next_page_line_with(reading, None)
    }

    pub(crate) fn submit_next_pronounced_page_line(
        &self,
        reading: &mut FencedPageReading<'_>,
        preparation: NativePreparation<'_>,
    ) -> Result<OutputTag, ErrorCode> {
        self.submit_next_page_line_with(reading, Some(preparation))
    }

    fn submit_next_page_line_with(
        &self,
        reading: &mut FencedPageReading<'_>,
        preparation: Option<NativePreparation<'_>>,
    ) -> Result<OutputTag, ErrorCode> {
        if !self.reading_session_current(&reading.session)? {
            return Err(ErrorCode::Stale);
        }
        let ReadingPiece {
            binding,
            chunks,
            next_line,
            next_sentence,
            next_mark,
            bytes,
        } = reading_piece(reading)?;
        let marks = [SpeechMark {
            id: binding.mark,
            byte_offset: 0,
        }];
        let policy = AdmissionPolicy {
            page_line: Some(binding),
            ..AdmissionPolicy::default()
        };
        let tag = if let Some(preparation) = preparation {
            self.submit_pronounced_parts(
                &reading.session.origin,
                Priority::Reading,
                &chunks,
                &marks,
                preparation,
                policy,
            )?
        } else {
            self.submit_payload_at_boundary(
                &reading.session.origin,
                Priority::Reading,
                bytes,
                &marks,
                policy,
                || {
                    let mut text = String::with_capacity(bytes);
                    for chunk in chunks {
                        text.push_str(chunk);
                    }
                    Ok(text.into_boxed_str())
                },
                || {},
            )?
        };
        reading.next_line = next_line;
        reading.next_sentence = next_sentence;
        reading.next_sentence_mark = next_mark;
        Ok(tag)
    }

    /// The reducer consumes the exact native Mark event, not an earlier
    /// Current sample or a caller-selected cursor coordinate. A Busy
    /// result retains the original event for retry. No provider/GUI call
    /// or further synthesis runs inside this bounded final fence.
    pub fn commit_page_line_progress(
        &self,
        reading: &mut FencedPageReading<'_>,
        tag: OutputTag,
        mark: u64,
    ) -> Result<CallbackDisposition, ErrorCode> {
        self.commit_page_line_at_boundary(reading, tag, mark, || {})
    }

    pub(crate) fn commit_page_line_at_boundary(
        &self,
        reading: &mut FencedPageReading<'_>,
        tag: OutputTag,
        mark: u64,
        before_commit: impl FnOnce(),
    ) -> Result<CallbackDisposition, ErrorCode> {
        self.commit_page_line_retained(reading, tag, mark, false, before_commit)
    }

    fn commit_page_line_retained(
        &self,
        reading: &mut FencedPageReading<'_>,
        tag: OutputTag,
        mark: u64,
        retained: bool,
        before_commit: impl FnOnce(),
    ) -> Result<CallbackDisposition, ErrorCode> {
        let mut ledger = self.ledger()?;
        let Some(index) = ledger.entries.iter().position(|entry| entry.tag == tag) else {
            return Ok(CallbackDisposition::Stale);
        };
        let entry = ledger.entries.get(index).ok_or(ErrorCode::Fault)?;
        if !retained && self.0.progress_owner.load(Ordering::Acquire) == tag.id {
            return Err(ErrorCode::Busy);
        }
        if entry.completion_bound {
            return Err(ErrorCode::Unsupported);
        }
        if entry.native_pitch.is_some() && self.0.native_manager_owner.load(Ordering::Acquire) == 0
        {
            return Ok(CallbackDisposition::InvalidOrder);
        }
        if !reading
            .session
            .origin
            .owner
            .ptr_eq(&Arc::downgrade(&self.0))
            || !matches!(&entry.origin.authority, Authority::Reading { session, .. } if *session == reading.session.id)
            || entry.preempted
        {
            return Ok(CallbackDisposition::Stale);
        }
        if ledger
            .reading_document
            .as_ref()
            .is_some_and(|doc| doc.session == reading.session.id && doc.requires_window)
        {
            return Err(ErrorCode::Unsupported);
        }
        let target = entry.page_line.ok_or(ErrorCode::Unsupported)?;
        if entry.stage != Stage::Started || target.mark != mark || entry.last_mark.is_some() {
            return Ok(CallbackDisposition::InvalidOrder);
        }
        if reading.unit == okur_core::settings::SayAllUnit::Sentence {
            // The reducer owns an exclusive borrow of the exact source.
            // The sentence coordinate was derived from the existing
            // iterator at admission. Recheck the immutable line identity
            // and range, without rescanning sentence text in the fence.
            let line = reading
                .cursor
                .buffer
                .lines
                .get(target.index)
                .ok_or(ErrorCode::Stale)?;
            if target.sentence.is_none()
                || target.paragraph.is_some()
                || line.line_index != target.index
                || line.node_id != target.node
                || target.offset < line.start_offset
                || target.offset > line.end_offset
                || !reading.cursor.buffer.text.is_char_boundary(target.offset)
            {
                return Ok(CallbackDisposition::Stale);
            }
        } else {
            let (original, _, _) =
                page_reading_piece(&reading.cursor.buffer, reading.unit, target.index)?;
            if original != target {
                return Ok(CallbackDisposition::Stale);
            }
        }
        before_commit();
        // Same exclusive ledger as the selective cut; independent
        // cancellation/epoch retirement remains atomic. Read all original
        // authority at this final boundary, never after moving the cursor.
        if !self.presentation_current(&ledger, &entry.origin, entry.priority)?
            || self.0.native_owner.load(Ordering::Acquire) != tag.id
        {
            return Ok(CallbackDisposition::Stale);
        }
        // Infallible bounded mutation of the original existing cursor.
        // A subsequent retirement cannot retarget this exclusive borrow.
        let entry = ledger.entries.get_mut(index).ok_or(ErrorCode::Fault)?;
        entry.last_mark = Some(mark);
        match reading.unit {
            okur_core::settings::SayAllUnit::Paragraph
            | okur_core::settings::SayAllUnit::Sentence => reading.cursor.move_to(target.offset),
            _ => reading.cursor.move_to_line(target.index),
        }
        Ok(CallbackDisposition::Current)
    }

    /// Last authority read at the bounded logical commitment/dispatch
    /// boundary. Caller owns the exclusive ledger and all reservations.
    fn authority(&self, ledger: &Ledger, origin: &OutputOrigin) -> Result<bool, ErrorCode> {
        if !origin.owner.ptr_eq(&Arc::downgrade(&self.0))
            || origin.identity.scope.scope.session != self.0.session
            || origin.identity.sensitivity != Sensitivity::Ordinary
            || origin.route != ledger.route
            || !ledger.speech_policy.allows(origin)
            || self.health(ledger).is_err()
        {
            return Ok(false);
        }
        if let Authority::Reading { original, session } = &origin.authority {
            if self.0.active_reading.load(Ordering::Acquire) != *session
                || origin.reading_generation != self.0.admission.reading_generation()
            {
                return Ok(false);
            }
            let current = self.0.admission.reading_session_authority(original)?;
            if !current {
                return Ok(false);
            }
            if let Some(document) = &ledger.reading_document {
                if document.session != *session {
                    return Ok(false);
                }
                if !document.fence.current(&self.0.admission)? {
                    // Revoke exact original reading even before the
                    // independent transfer terminal watcher is polled.
                    ReadingRevocation {
                        owner: origin.owner.clone(),
                        id: *session,
                    }
                    .cancel();
                    return Ok(false);
                }
            }
            return Ok(self.0.active_reading.load(Ordering::Acquire) == *session);
        }
        if Instant::now() >= origin.expires_at {
            return Ok(false);
        }
        let current = match &origin.authority {
            Authority::Reading { .. } => false,
            Authority::Command(command) => self
                .0
                .admission
                .output_commit_command(command, origin.epoch),
            Authority::Observation {
                lease,
                document_epoch,
                paired,
            } => {
                self.0
                    .admission
                    .output_commit_observation(*lease, *document_epoch, origin.epoch)
                    && paired.is_none_or(|other| {
                        self.0.admission.output_commit_observation(
                            other,
                            *document_epoch,
                            origin.epoch,
                        )
                    })
            }
        };
        Ok(current && Instant::now() < origin.expires_at)
    }

    /// The same original authority is needed for all output. Reading
    /// additionally requires the immutable selective-reading generation.
    /// A continuation cannot refresh that generation from the current port.
    fn presentation_current(
        &self,
        ledger: &Ledger,
        origin: &OutputOrigin,
        priority: Priority,
    ) -> Result<bool, ErrorCode> {
        if priority == Priority::Reading
            && (origin.reading_generation != self.0.admission.reading_generation()
                || matches!(&origin.authority, Authority::Command(command) if command.is_say_all()))
        {
            return Ok(false);
        }
        self.authority(ledger, origin)
    }

    /// An abandoned or incompletely delivered bound logical line cannot
    /// be skipped just because its queue inventory is released. Retire
    /// only the corresponding producer, never the entire output epoch.
    fn retire_page_session(&self, entry: &Entry) -> bool {
        if entry.page_line.is_none() && entry.plain_fragment.is_none() {
            return false;
        }
        let Authority::Reading { session, .. } = &entry.origin.authority else {
            return false;
        };
        self.0
            .active_reading
            .compare_exchange(*session, 0, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    fn reap_pending(&self, ledger: &mut Ledger) -> Result<(), ErrorCode> {
        ledger.reap_render(&self.0.render_owner);
        if ledger
            .reading_document
            .as_ref()
            .is_some_and(|doc| doc.session != self.0.active_reading.load(Ordering::Acquire))
        {
            ledger.reading_document = None;
        }
        let mut index = 0;
        while let Some(entry) = ledger.entries.get(index) {
            let abandoned = entry.stage == Stage::Prepared
                && self.0.prepared_owner.load(Ordering::Acquire) != entry.tag.id;
            let retired = if entry.stage == Stage::Pending {
                match self.presentation_current(ledger, &entry.origin, entry.priority) {
                    Ok(current) => !current,
                    // Preserve inventory and let unrelated output proceed.
                    Err(ErrorCode::Busy) => false,
                    Err(error) => return Err(error),
                }
            } else {
                false
            };
            if abandoned || retired {
                let discontinuity = self.retire_page_session(entry);
                ledger.retire(index, NativeEvent::Cancelled);
                if discontinuity {
                    ledger.counts.reading_discontinuities =
                        ledger.counts.reading_discontinuities.saturating_add(1);
                    // A prior pending line might precede the abandoned
                    // preparation in the priority-ordered ledger. Reap
                    // the entire retired session in this bounded pass.
                    index = 0;
                }
            } else {
                index += 1;
            }
        }
        Ok(())
    }

    fn reading_or_output_current(
        &self,
        origin: &OutputOrigin,
        priority: Priority,
    ) -> Result<bool, ErrorCode> {
        let ledger = self.ledger()?;
        self.presentation_current(&ledger, origin, priority)
    }

    /// Advisory check for the existing Say All producer to stop acquiring
    /// further units. This never authorizes output or a cursor mutation;
    /// the final admission/dispatch fence rechecks the immutable origin.
    pub fn reading_is_current(&self, original: &OutputOrigin) -> Result<bool, ErrorCode> {
        let ledger = self.ledger()?;
        self.presentation_current(&ledger, original, Priority::Reading)
    }

    /// Reserve capacity invisibly, allocate bounded text, validate original
    /// authority at the last fallible step, then infallibly commit the entry.
    /// No string equality deduplication; C1 owns positive causal pairing.
    pub fn submit(
        &self,
        origin: &OutputOrigin,
        priority: Priority,
        text: &str,
    ) -> Result<OutputTag, ErrorCode> {
        self.submit_at_boundary(origin, priority, text, || {})
    }

    /// Submit the existing semantic announcement after the presentation
    /// owner has applied its verbosity/short-form policy. Measure without
    /// allocation, then materialize only inside the existing reservation.
    /// This does not authorize raw document fragments or new command routes.
    pub fn submit_announcement(
        &self,
        origin: &OutputOrigin,
        priority: Priority,
        announcement: &Announcement,
    ) -> Result<OutputTag, ErrorCode> {
        self.submit_announcement_at_boundary(origin, priority, announcement, || {})
    }

    fn submit_announcement_at_boundary(
        &self,
        origin: &OutputOrigin,
        priority: Priority,
        announcement: &Announcement,
        before_commit: impl FnOnce(),
    ) -> Result<OutputTag, ErrorCode> {
        if origin.identity.sensitivity != Sensitivity::Ordinary {
            return Err(ErrorCode::Protected);
        }
        let measured = announcement.prepare_bounded(MAX_UTTERANCE_BYTES, MAX_ANNOUNCEMENT_ITEMS)?;
        self.submit_payload_at_boundary(
            origin,
            priority,
            measured.byte_len(),
            &[],
            AdmissionPolicy::default(),
            || measured.render(),
            before_commit,
        )
    }

    /// Isolated native-ready preparation using the inherited renderer.
    /// The settings owner binds the snapshot to the original route.
    /// Do not use a transformed multi-mark payload without a verified
    /// mapping. Only zero or one exact start mark is accepted here.
    pub(crate) fn submit_pronounced(
        &self,
        origin: &OutputOrigin,
        priority: Priority,
        text: &str,
        marks: &[SpeechMark],
        preparation: NativePreparation<'_>,
    ) -> Result<OutputTag, ErrorCode> {
        self.submit_pronounced_parts(
            origin,
            priority,
            &[text],
            marks,
            preparation,
            AdmissionPolicy::default(),
        )
    }

    fn submit_pronounced_parts(
        &self,
        origin: &OutputOrigin,
        priority: Priority,
        chunks: &[&str],
        marks: &[SpeechMark],
        preparation: NativePreparation<'_>,
        mut policy: AdmissionPolicy,
    ) -> Result<OutputTag, ErrorCode> {
        policy = Self::pronounced_policy(origin, chunks, marks, preparation, policy)?;
        let stage_limit = preparation.stage_limit;
        self.submit_payload_at_boundary(
            origin,
            priority,
            stage_limit,
            marks,
            policy,
            || Self::render_pronounced(chunks, preparation),
            || {},
        )
    }

    fn pronounced_policy(
        origin: &OutputOrigin,
        chunks: &[&str],
        marks: &[SpeechMark],
        preparation: NativePreparation<'_>,
        policy: AdmissionPolicy,
    ) -> Result<AdmissionPolicy, ErrorCode> {
        let source_bytes = chunks
            .iter()
            .try_fold(0usize, |sum, chunk| sum.checked_add(chunk.len()))
            .ok_or(ErrorCode::InvalidBudget)?;
        Self::pronounced_policy_for_bytes(origin, source_bytes, marks, preparation, policy)
    }

    fn pronounced_policy_for_bytes(
        origin: &OutputOrigin,
        source_bytes: usize,
        marks: &[SpeechMark],
        preparation: NativePreparation<'_>,
        mut policy: AdmissionPolicy,
    ) -> Result<AdmissionPolicy, ErrorCode> {
        let NativePreparation {
            profile,
            dictionary: _,
            stage_limit,
        } = preparation;
        if origin.identity.sensitivity != Sensitivity::Ordinary {
            return Err(ErrorCode::Protected);
        }
        if profile.route != origin.route || profile.manager_revision == 0 {
            return Err(ErrorCode::Stale);
        }
        if source_bytes == 0 || source_bytes > stage_limit || stage_limit > MAX_UTTERANCE_BYTES {
            return Err(ErrorCode::InvalidBudget);
        }
        if !matches!(marks, [] | [SpeechMark { byte_offset: 0, .. }])
            || (!marks.is_empty() && profile.form != SpeechForm::Running)
        {
            return Err(ErrorCode::Unsupported);
        }
        if marks.iter().any(|mark| mark.id == 0) {
            return Err(ErrorCode::InvalidBudget);
        }
        // Conservative logical scratch charge for the existing bounded
        // text stages, character vectors, dictionary matching and numeric
        // token temporaries. This is not an allocator/RSS guarantee.
        // No extra pool; a large reservation fails against the original
        // shared ceiling instead of growing it. Scratch is freed before
        // the visible commit; retain only actual rendered payload bytes.
        policy.render_scratch = stage_limit
            .checked_mul(64)
            .and_then(|n| n.checked_add(8192))
            .ok_or(ErrorCode::InvalidBudget)?;
        policy.native_plan = Some(NativeSpeechPlan {
            pitch: profile.pitch,
            manager_revision: profile.manager_revision,
        });
        Ok(policy)
    }

    fn render_pronounced(
        chunks: &[&str],
        preparation: NativePreparation<'_>,
    ) -> Result<Box<str>, ErrorCode> {
        let NativePreparation {
            profile,
            dictionary,
            stage_limit,
        } = preparation;
        let joined;
        let text = match chunks {
            [single] => *single,
            _ => {
                joined = chunks.concat();
                joined.as_str()
            }
        };
        if text.is_empty() || text.len() > stage_limit {
            return Err(ErrorCode::InvalidBudget);
        }
        let result = match profile.form {
            SpeechForm::Running => okur_core::pronounce::spoken_bounded(
                text,
                profile.level,
                profile.processing,
                dictionary,
                stage_limit,
            )?,
            SpeechForm::Symbols => okur_core::pronounce::spoken_symbols_bounded(
                text,
                profile.processing,
                dictionary,
                stage_limit,
            )?,
            SpeechForm::Character => okur_core::pronounce::character(text),
            SpeechForm::Phonetic => okur_core::pronounce::phonetic(text),
        };
        if result.len() > stage_limit {
            return Err(ErrorCode::InvalidBudget);
        }
        if result.is_empty() {
            return Err(ErrorCode::Partial);
        }
        Ok(result.into_boxed_str())
    }

    // Reserve before cloning a settings Arc. Only a bounded current
    // dictionary can be retained by an independent render worker.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_detached<'a>(
        &self,
        origin: &'a OutputOrigin,
        priority: Priority,
        text: &'a str,
        marks: &'a [SpeechMark],
        preparation: NativePreparation<'_>,
        dictionary: &Arc<[okur_core::dictionary::DictionaryEntry]>,
        generation: &Arc<AtomicU64>,
    ) -> Result<FencedSpeechPreparation<'a>, ErrorCode> {
        self.prepare_detached_with_history(
            origin,
            priority,
            text,
            marks,
            preparation,
            dictionary,
            generation,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_detached_with_history<'a>(
        &self,
        origin: &'a OutputOrigin,
        priority: Priority,
        text: &'a str,
        marks: &'a [SpeechMark],
        preparation: NativePreparation<'_>,
        dictionary: &Arc<[okur_core::dictionary::DictionaryEntry]>,
        generation: &Arc<AtomicU64>,
        history_eligible: bool,
    ) -> Result<FencedSpeechPreparation<'a>, ErrorCode> {
        let render = self.reserve_detached(
            origin,
            priority,
            &[text],
            marks,
            preparation,
            dictionary,
            generation,
            AdmissionPolicy {
                history_eligible,
                ..AdmissionPolicy::default()
            },
        )?;
        Ok(FencedSpeechPreparation {
            origin,
            priority,
            text,
            marks,
            render,
        })
    }

    pub(crate) fn prepare_detached_page<'a, 'cursor>(
        &self,
        reading: &'a mut FencedPageReading<'cursor>,
        preparation: NativePreparation<'_>,
        dictionary: &Arc<[okur_core::dictionary::DictionaryEntry]>,
        generation: &Arc<AtomicU64>,
    ) -> Result<FencedPagePreparation<'a, 'cursor>, ErrorCode> {
        let piece = reading_piece(reading)?;
        let binding = piece.binding;
        let marks = [SpeechMark {
            id: binding.mark,
            byte_offset: 0,
        }];
        let render = self.reserve_detached(
            &reading.session.origin,
            Priority::Reading,
            &piece.chunks,
            &marks,
            preparation,
            dictionary,
            generation,
            AdmissionPolicy {
                page_line: Some(binding),
                ..AdmissionPolicy::default()
            },
        )?;
        Ok(FencedPagePreparation {
            reading,
            binding,
            render,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn reserve_detached(
        &self,
        origin: &OutputOrigin,
        priority: Priority,
        chunks: &[&str],
        marks: &[SpeechMark],
        preparation: NativePreparation<'_>,
        dictionary: &Arc<[okur_core::dictionary::DictionaryEntry]>,
        generation: &Arc<AtomicU64>,
        policy: AdmissionPolicy,
    ) -> Result<DetachedRender, ErrorCode> {
        let source_bytes = chunks
            .iter()
            .try_fold(0usize, |sum, chunk| sum.checked_add(chunk.len()))
            .ok_or(ErrorCode::InvalidBudget)?;
        self.reserve_detached_bytes(
            origin,
            priority,
            source_bytes,
            marks,
            preparation,
            dictionary,
            generation,
            policy,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn reserve_detached_bytes(
        &self,
        origin: &OutputOrigin,
        priority: Priority,
        source_bytes: usize,
        marks: &[SpeechMark],
        preparation: NativePreparation<'_>,
        dictionary: &Arc<[okur_core::dictionary::DictionaryEntry]>,
        generation: &Arc<AtomicU64>,
        policy: AdmissionPolicy,
    ) -> Result<DetachedRender, ErrorCode> {
        let mut policy =
            Self::pronounced_policy_for_bytes(origin, source_bytes, marks, preparation, policy)?;
        let expected = preparation.profile.manager_revision;
        if generation.load(Ordering::Acquire) != expected {
            return Err(ErrorCode::Stale);
        }
        let uses_dictionary = preparation.profile.processing.use_dictionary
            && matches!(
                preparation.profile.form,
                SpeechForm::Running | SpeechForm::Symbols
            );
        if uses_dictionary {
            let mut bytes = dictionary
                .len()
                .checked_mul(std::mem::size_of::<okur_core::dictionary::DictionaryEntry>())
                .ok_or(ErrorCode::InvalidBudget)?;
            if bytes > preparation.stage_limit {
                return Err(ErrorCode::InvalidBudget);
            }
            for rule in dictionary.iter() {
                bytes = bytes
                    .checked_add(rule.actual.capacity())
                    .and_then(|n| n.checked_add(rule.replacement.capacity()))
                    .filter(|n| *n <= preparation.stage_limit)
                    .ok_or(ErrorCode::InvalidBudget)?;
            }
        }
        let (mut ledger, peak) =
            self.reserve_capacity(origin, priority, preparation.stage_limit, marks, policy)?;
        policy.history_generation = (policy.history_eligible && ledger.history.enabled)
            .then_some(ledger.history.generation);
        let permit = self.reserve_render(&mut ledger, origin, priority, peak)?;
        drop(ledger);
        Ok(DetachedRender {
            policy,
            profile: preparation.profile,
            stage_limit: preparation.stage_limit,
            generation: Arc::downgrade(generation),
            dictionary: if uses_dictionary {
                dictionary.clone()
            } else {
                Arc::new([])
            },
            permit,
        })
    }

    /// A bounded manifest of semantic progress markers for this exact
    /// payload. Native offsets must be mapped by the native adapter;
    /// submission alone is not evidence of having reached a marker.
    pub fn submit_marked(
        &self,
        origin: &OutputOrigin,
        priority: Priority,
        text: &str,
        marks: &[SpeechMark],
    ) -> Result<OutputTag, ErrorCode> {
        self.submit_marked_at_boundary(
            origin,
            priority,
            text,
            marks,
            AdmissionPolicy::default(),
            || {},
        )
    }

    /// Explicit user-history eligibility, from the trusted presentation
    /// owner, in addition to the same original semantic authority.
    /// Never use this for the history/diagnostic viewer, typing echo,
    /// or private fields. Ordinary submit/submit_marked never retain text.
    pub fn submit_history_eligible(
        &self,
        origin: &OutputOrigin,
        priority: Priority,
        text: &str,
        marks: &[SpeechMark],
    ) -> Result<OutputTag, ErrorCode> {
        self.submit_marked_at_boundary(
            origin,
            priority,
            text,
            marks,
            AdmissionPolicy {
                history_eligible: true,
                ..AdmissionPolicy::default()
            },
            || {},
        )
    }

    /// Explicit presentation policy: a current interactive or critical
    /// output may interrupt continuous reading. Never infer this policy
    /// from matching strings, alert timing, or provider-local IDs.
    /// The new output must win admission before any reading is retired.
    /// Global Stop remains the independent shared epoch operation.
    pub fn submit_interrupting_reading(
        &self,
        origin: &OutputOrigin,
        priority: Priority,
        text: &str,
    ) -> Result<OutputTag, ErrorCode> {
        self.submit_marked_at_boundary(
            origin,
            priority,
            text,
            &[],
            AdmissionPolicy {
                interrupt_reading: true,
                ..AdmissionPolicy::default()
            },
            || {},
        )
    }

    /// Called only after the new output has passed final commitment.
    /// Pending reading has no external owner and releases immediately.
    /// Prepared/attempted reading retains its existing ownership until
    /// abandonment/terminal; its progress can never continue reading.
    fn preempt_reading(&self, ledger: &mut Ledger) -> bool {
        let mut wake_cancel = false;
        let mut index = 0;
        while let Some(entry) = ledger.entries.get_mut(index) {
            if entry.priority != Priority::Reading {
                index += 1;
                continue;
            }
            if entry.stage == Stage::Pending {
                ledger.retire(index, NativeEvent::Cancelled);
                continue;
            }
            entry.preempted = true;
            if entry.stage != Stage::Prepared {
                self.0
                    .preempted_native
                    .store(entry.tag.id, Ordering::Release);
                wake_cancel = true;
            }
            index += 1;
        }
        wake_cancel
    }

    fn submit_at_boundary(
        &self,
        origin: &OutputOrigin,
        priority: Priority,
        text: &str,
        before_commit: impl FnOnce(),
    ) -> Result<OutputTag, ErrorCode> {
        self.submit_marked_at_boundary(
            origin,
            priority,
            text,
            &[],
            AdmissionPolicy::default(),
            before_commit,
        )
    }

    fn submit_marked_at_boundary(
        &self,
        origin: &OutputOrigin,
        priority: Priority,
        text: &str,
        marks: &[SpeechMark],
        policy: AdmissionPolicy,
        before_commit: impl FnOnce(),
    ) -> Result<OutputTag, ErrorCode> {
        if origin.identity.sensitivity != Sensitivity::Ordinary {
            return Err(ErrorCode::Protected);
        }
        if policy.interrupt_reading
            && !matches!(priority, Priority::Interactive | Priority::Critical)
        {
            return Err(ErrorCode::Unsupported);
        }
        if text.is_empty() || text.len() > MAX_UTTERANCE_BYTES || !valid_marks(text, marks) {
            return Err(ErrorCode::InvalidBudget);
        }
        self.submit_payload_at_boundary(
            origin,
            priority,
            text.len(),
            marks,
            policy,
            || Ok(text.into()),
            before_commit,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn submit_payload_at_boundary(
        &self,
        origin: &OutputOrigin,
        priority: Priority,
        text_bytes: usize,
        marks: &[SpeechMark],
        mut policy: AdmissionPolicy,
        render: impl FnOnce() -> Result<Box<str>, ErrorCode>,
        before_commit: impl FnOnce(),
    ) -> Result<OutputTag, ErrorCode> {
        let (mut ledger, peak) =
            self.reserve_capacity(origin, priority, text_bytes, marks, policy)?;
        if policy.native_plan.is_some() {
            policy.history_generation = (policy.history_eligible && ledger.history.enabled)
                .then_some(ledger.history.generation);
            let permit = self.reserve_render(&mut ledger, origin, priority, peak)?;
            drop(ledger);
            let rendered = render()?;
            let ledger = self.ledger()?;
            self.finish_payload(
                ledger,
                origin,
                priority,
                text_bytes,
                marks,
                policy,
                Some(permit),
                rendered,
                None,
                before_commit,
            )
        } else {
            let rendered = render()?;
            self.finish_payload(
                ledger,
                origin,
                priority,
                text_bytes,
                marks,
                policy,
                None,
                rendered,
                None,
                before_commit,
            )
        }
    }

    fn reserve_capacity(
        &self,
        origin: &OutputOrigin,
        priority: Priority,
        text_bytes: usize,
        marks: &[SpeechMark],
        policy: AdmissionPolicy,
    ) -> Result<(MutexGuard<'_, Ledger>, usize), ErrorCode> {
        if text_bytes == 0 || text_bytes > MAX_UTTERANCE_BYTES {
            return Err(ErrorCode::InvalidBudget);
        }
        let reserved_charge = text_bytes
            .checked_add(ENTRY_CHARGE)
            .and_then(|bytes| bytes.checked_add(std::mem::size_of_val(marks)))
            .and_then(|bytes| {
                bytes.checked_add(if policy.completion_bound && policy.page_line.is_none() {
                    PLAIN_FRAGMENT_CHARGE
                } else {
                    0
                })
            })
            .ok_or(ErrorCode::InvalidBudget)?;
        let peak_charge = reserved_charge
            .checked_add(policy.render_scratch)
            .ok_or(ErrorCode::InvalidBudget)?;
        // Charge the entire peak against the original class. A conversion
        // consumes the unused part of its reserve while it owns scratch;
        // release or transfer reduces both charge and used reserve together.
        let capacity_class = priority;
        let maximum = Ledger::class_ceiling(capacity_class);
        if peak_charge > maximum {
            return Err(ErrorCode::InvalidBudget);
        }
        let mut ledger = self.ledger()?;
        if !ledger.speech_policy.allows(origin) {
            return Err(ErrorCode::Unsupported);
        }
        if let Some(plan) = policy.native_plan {
            if ledger
                .native_manager_revision
                .is_some_and(|id| id != plan.manager_revision)
            {
                return Err(ErrorCode::Stale);
            }
        }
        if let Authority::Reading { session, .. } = &origin.authority {
            let requires_window = ledger
                .reading_document
                .as_ref()
                .is_some_and(|doc| doc.session == *session && doc.requires_window);
            if requires_window != policy.document_window {
                return Err(ErrorCode::Unsupported);
            }
        } else if policy.document_window {
            return Err(ErrorCode::Unsupported);
        }
        self.reap_pending(&mut ledger)?;
        if let Authority::Reading { session, .. } = &origin.authority {
            if ledger
                .entries
                .iter()
                .filter(|entry| {
                    matches!(&entry.origin.authority,
                Authority::Reading { session: old, .. } if old == session)
                })
                .count()
                + ledger
                    .rendering
                    .iter()
                    .flatten()
                    .filter(|r| r.reading_session == Some(*session))
                    .count()
                >= 4
            {
                return Err(ErrorCode::Busy);
            }
        }
        // Keep the unused part of each other essential class's reserve.
        // Count retained native resources as well as pending output.
        let (slots, bytes) = ledger.capacity_for(capacity_class);
        if ledger.occupied() >= slots || ledger.charged + peak_charge > bytes {
            return Err(ErrorCode::Busy);
        }
        Ok((ledger, peak_charge))
    }

    fn reserve_render(
        &self,
        ledger: &mut Ledger,
        origin: &OutputOrigin,
        priority: Priority,
        peak_charge: usize,
    ) -> Result<RenderPermit, ErrorCode> {
        let class = render_class(priority);
        let owner = self.0.render_owner.get(class).ok_or(ErrorCode::Fault)?;
        if ledger.rendering.get(class).is_some_and(Option::is_some) {
            return Err(ErrorCode::Busy);
        }
        if !self.presentation_current(ledger, origin, priority)? {
            return Err(ErrorCode::Stale);
        }
        let id = ledger.next_render;
        ledger.next_render = id.checked_add(1).ok_or(ErrorCode::Fault)?;
        *ledger.rendering.get_mut(class).ok_or(ErrorCode::Fault)? = Some(RenderReservation {
            id,
            priority,
            charge: peak_charge,
            reading_session: match &origin.authority {
                Authority::Reading { session, .. } => Some(*session),
                _ => None,
            },
        });
        ledger.charged += peak_charge;
        owner.store(id, Ordering::Release);
        Ok(RenderPermit {
            owner: self.0.clone(),
            id,
            class,
        })
    }

    // The worker's rendered payload is dropped before its permit on any
    // failed final fence. No native call or expensive renderer here.
    #[allow(clippy::too_many_arguments)]
    fn finish_payload(
        &self,
        ledger: MutexGuard<'_, Ledger>,
        origin: &OutputOrigin,
        priority: Priority,
        text_bytes: usize,
        marks: &[SpeechMark],
        policy: AdmissionPolicy,
        permit: Option<RenderPermit>,
        rendered: Box<str>,
        manager_generation: Option<(&Weak<AtomicU64>, u64)>,
        before_commit: impl FnOnce(),
    ) -> Result<OutputTag, ErrorCode> {
        let mut rendered = Some(rendered);
        let result = self.finish_payload_retained(
            ledger,
            origin,
            priority,
            text_bytes,
            marks,
            policy,
            permit.as_ref(),
            &mut rendered,
            manager_generation,
            before_commit,
        );
        // Free any rejected text before releasing its original charge.
        drop(rendered);
        drop(permit);
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_payload_retained(
        &self,
        mut ledger: MutexGuard<'_, Ledger>,
        origin: &OutputOrigin,
        priority: Priority,
        text_bytes: usize,
        marks: &[SpeechMark],
        policy: AdmissionPolicy,
        permit: Option<&RenderPermit>,
        rendered: &mut Option<Box<str>>,
        manager_generation: Option<(&Weak<AtomicU64>, u64)>,
        before_commit: impl FnOnce(),
    ) -> Result<OutputTag, ErrorCode> {
        if let Some(permit) = permit {
            if !ledger
                .rendering
                .get(permit.class)
                .and_then(Option::as_ref)
                .is_some_and(|r| r.id == permit.id)
                || !self
                    .0
                    .render_owner
                    .get(permit.class)
                    .is_some_and(|owner| owner.load(Ordering::Acquire) == permit.id)
                || !ledger.speech_policy.allows(origin)
                || policy.native_plan.is_some_and(|plan| {
                    ledger
                        .native_manager_revision
                        .is_some_and(|rev| rev != plan.manager_revision)
                })
            {
                return Err(ErrorCode::Stale);
            }
        }
        let rendered_len = rendered.as_ref().ok_or(ErrorCode::Fault)?.len();
        if rendered_len == 0
            || rendered_len > text_bytes
            || (policy.native_plan.is_none() && rendered_len != text_bytes)
        {
            return Err(ErrorCode::Fault);
        }
        let id = ledger.next_id;
        let next = id
            .checked_add(1)
            .filter(|_| id <= NATIVE_ID_MASK)
            .ok_or(ErrorCode::Fault)?;
        // Reserve the monotonic reading generation before final commitment.
        // Exhaustion is a typed failure, never wrapping or partial interruption.
        let next_reading = if policy.interrupt_reading {
            Some(
                self.0
                    .admission
                    .reading_generation()
                    .checked_add(1)
                    .ok_or(ErrorCode::Fault)?,
            )
        } else {
            None
        };
        let tag = OutputTag {
            port: self.0.incarnation,
            session: self.0.session,
            id,
            epoch: origin.epoch,
            document_epoch: match &origin.authority {
                Authority::Command(command)
                | Authority::Reading {
                    original: command, ..
                } => command.document_epoch(),
                Authority::Observation { document_epoch, .. } => *document_epoch,
            },
            route: origin.route,
        };
        if (policy.completion_bound && policy.page_line.is_none())
            != policy.plain_fragment.is_some()
        {
            return Err(ErrorCode::Fault);
        }
        let charge = text_bytes
            .checked_add(ENTRY_CHARGE)
            .and_then(|n| n.checked_add(std::mem::size_of_val(marks)))
            .and_then(|n| {
                n.checked_add(if policy.plain_fragment.is_some() {
                    PLAIN_FRAGMENT_CHARGE
                } else {
                    0
                })
            })
            .ok_or(ErrorCode::InvalidBudget)?
            - (text_bytes - rendered_len);
        before_commit();
        if !self.presentation_current(&ledger, origin, priority)? {
            return Err(ErrorCode::Stale);
        }
        if let Some((generation, expected)) = manager_generation {
            if !generation
                .upgrade()
                .is_some_and(|current| current.load(Ordering::Acquire) == expected)
            {
                return Err(ErrorCode::Stale);
            }
        }
        let entry = Entry {
            tag,
            origin: origin.clone(),
            priority,
            stage: Stage::Pending,
            preempted: false,
            pending_control: None,
            last_mark: None,
            page_line: policy.page_line,
            plain_fragment: policy.plain_fragment.map(Box::new),
            completion_bound: policy.completion_bound,
            history_generation: if permit.is_some() {
                policy.history_generation.filter(|generation| {
                    ledger.history.enabled && *generation == ledger.history.generation
                })
            } else {
                (policy.history_eligible && ledger.history.enabled)
                    .then_some(ledger.history.generation)
            },
            native_pitch: policy.native_plan.map(|plan| plan.pitch),
            backing: None,
            marks: Arc::from(marks),
            charge,
            text: rendered.take(),
        };
        if let Some(plan) = policy.native_plan {
            ledger.native_manager_revision = Some(plan.manager_revision);
        }
        if let Some(permit) = permit {
            // The current token and record were checked under this same
            // lock. Transfer its charged slot to the committed payload.
            // Clear owner before reaping; dropping the old token cannot
            // affect a future reservation.
            if let Some(owner) = self.0.render_owner.get(permit.class) {
                owner.store(0, Ordering::Release);
            }
            ledger.reap_render(&self.0.render_owner);
        }
        ledger.next_id = next;
        ledger.charged += charge;
        ledger.counts.committed = ledger.counts.committed.saturating_add(1);
        if matches!(&origin.authority, Authority::Reading { .. }) {
            ledger.reading_has_committed = true;
        }
        ledger.entries.push(entry);
        let wake_cancel = if let Some(generation) = next_reading {
            self.0.admission.commit_reading_cut(generation);
            self.0.active_reading.store(0, Ordering::Release);
            self.preempt_reading(&mut ledger)
        } else {
            false
        };
        drop(ledger);
        if wake_cancel || next_reading.is_some() {
            self.0.selective_cancel.wake();
        }
        self.0.work.wake();
        Ok(tag)
    }

    /// Only one in-flight native utterance in this checkpoint. A stopped
    /// or lost backend retains its charge until independently retired.
    pub fn take_dispatch(&self) -> Result<Option<PreparedDispatch>, ErrorCode> {
        let mut ledger = self.ledger()?;
        self.reap_pending(&mut ledger)?;
        if self.0.native_owner.load(Ordering::Acquire) != 0
            || ledger.entries.iter().any(|e| e.stage != Stage::Pending)
        {
            return Ok(None);
        }
        // Once a bounded urgent burst has been dispatched, service an
        // admitted intentional command before the next urgent item.
        // No premature release of native resources or text-based coalescing.
        let interactive_due = ledger.critical_burst >= MAX_CRITICAL_BURST;
        let rank = |p| match p {
            Priority::Background => 0,
            Priority::Reading => 1,
            Priority::Interactive if interactive_due => 4,
            Priority::Interactive => 2,
            Priority::Critical => 3,
        };
        let Some(index) = ledger
            .entries
            .iter()
            .enumerate()
            .max_by_key(|(i, e)| (rank(e.priority), std::cmp::Reverse(*i)))
            .map(|(i, _)| i)
        else {
            return Ok(None);
        };
        let entry = ledger.entries.get_mut(index).ok_or(ErrorCode::Fault)?;
        entry.stage = Stage::Prepared;
        self.0.prepared_owner.store(entry.tag.id, Ordering::Release);
        Ok(Some(PreparedDispatch {
            owner: Arc::downgrade(&self.0),
            tag: entry.tag,
        }))
    }

    /// Invoke immediately before native submission. The final logical
    /// dispatch fence transfers payload after current authority wins.
    /// Native acceptance and acoustic delivery are separate outcomes.
    pub fn begin_native_call(
        &self,
        prepared: &PreparedDispatch,
    ) -> Result<NativeDispatch, ErrorCode> {
        if !prepared.owner.ptr_eq(&Arc::downgrade(&self.0)) {
            return Err(ErrorCode::Stale);
        }
        let mut ledger = self.ledger()?;
        let index = ledger
            .entries
            .iter()
            .position(|e| e.tag == prepared.tag)
            .ok_or(ErrorCode::Stale)?;
        let entry = ledger.entries.get(index).ok_or(ErrorCode::Fault)?;
        if entry.stage != Stage::Prepared {
            return Err(ErrorCode::Stale);
        }
        if entry.preempted || !self.presentation_current(&ledger, &entry.origin, entry.priority)? {
            return Err(ErrorCode::CancelledBeforeDispatch);
        }
        let entry = ledger.entries.get_mut(index).ok_or(ErrorCode::Fault)?;
        let text = entry.text.take().ok_or(ErrorCode::Fault)?;
        let native_ready = entry.native_pitch.is_some();
        entry.stage = if native_ready {
            Stage::NativeReady
        } else {
            Stage::Attempted
        };
        self.0.prepared_owner.store(0, Ordering::Release);
        self.0.preempted_native.store(0, Ordering::Release);
        let reading = match &entry.origin.authority {
            Authority::Reading { session, .. } => *session,
            _ => 0,
        };
        self.0.native_reading.store(reading, Ordering::Release);
        self.0.native_manager_owner.store(0, Ordering::Release);
        self.0.native_owner.store(entry.tag.id, Ordering::Release);
        self.0.payload_owner.store(entry.tag.id, Ordering::Release);
        let dispatch = NativeDispatch {
            owner: Arc::downgrade(&self.0),
            tag: entry.tag,
            identity: entry.origin.identity,
            marks: Some(entry.marks.clone()),
            text: Some(text),
            invoked: false,
            cancel_invoked: false,
        };
        let priority = entry.priority;
        let history_generation = entry.history_generation;
        if entry.native_pitch.is_none() {
            ledger
                .history
                .record(history_generation, dispatch.tag, priority, dispatch.text());
        }
        ledger.critical_burst = if priority == Priority::Critical {
            (ledger.critical_burst + 1).min(MAX_CRITICAL_BURST)
        } else {
            0
        };
        if !native_ready {
            ledger.counts.attempted = ledger.counts.attempted.saturating_add(1);
        }
        Ok(dispatch)
    }

    /// Terminal acknowledgement releases only this exact native inventory
    /// entry. Stale terminal events cannot continue reading or affect health.
    /// A terminal must mean the native owner released its retained resource.
    pub fn callback(
        &self,
        tag: OutputTag,
        event: NativeEvent,
    ) -> Result<CallbackDisposition, ErrorCode> {
        self.callback_retained(tag, event, false)
    }

    fn callback_retained(
        &self,
        tag: OutputTag,
        event: NativeEvent,
        retained: bool,
    ) -> Result<CallbackDisposition, ErrorCode> {
        self.callback_with_completion(
            tag,
            event,
            retained,
            false,
            || {},
            |_| Err(ErrorCode::Unsupported),
        )
    }

    // Fragment completion and the original semantic cursor mutate
    // under the same final authority boundary. No application/native
    // callback is permitted here; only the existing internal reducer.
    fn callback_with_completion(
        &self,
        tag: OutputTag,
        event: NativeEvent,
        retained: bool,
        observe_window_completion: bool,
        before_completion: impl FnOnce(),
        complete: impl FnOnce(&Entry) -> Result<(), ErrorCode>,
    ) -> Result<CallbackDisposition, ErrorCode> {
        let mut ledger = self.ledger()?;
        let Some(index) = ledger.entries.iter().position(|e| e.tag == tag) else {
            return Ok(CallbackDisposition::Stale);
        };
        let entry = ledger.entries.get(index).ok_or(ErrorCode::Fault)?;
        if !retained && self.0.progress_owner.load(Ordering::Acquire) == tag.id {
            return Err(ErrorCode::Busy);
        }
        // The native-ready handover is not itself an invocation.
        // Before the exact manager has committed its native call, only
        // cancellation of the unused dispatch may retire this inventory.
        // No positive completion or backend failure can be inferred.
        if entry.native_pitch.is_some()
            && self.0.native_manager_owner.load(Ordering::Acquire) == 0
            && event != NativeEvent::Cancelled
        {
            return Ok(CallbackDisposition::InvalidOrder);
        }
        if event.terminal()
            && (self.0.payload_owner.load(Ordering::Acquire) == tag.id
                || entry
                    .backing
                    .as_ref()
                    .is_some_and(|backing| !backing.drained))
        {
            // Even genuine native terminal evidence cannot return the
            // shared charge while its owned Rust payload is still alive.
            // Retain the exact terminal event and retry after Drop.
            return Err(ErrorCode::Busy);
        }
        let native_owner = self.0.native_owner.load(Ordering::Acquire);
        let claimed =
            native_owner & NATIVE_ID_MASK == tag.id && native_owner & NATIVE_FAILURE_CLAIM != 0;
        let mut current = !claimed
            && !entry.preempted
            && self.presentation_current(&ledger, &entry.origin, entry.priority)?;
        // Non-terminal stale callbacks have no semantic effect, regardless
        // of their marker or state. Terminal inventory still drains below.
        if !current && !event.terminal() {
            return Ok(CallbackDisposition::Stale);
        }
        if entry.page_line.is_some() && matches!(event, NativeEvent::Mark(_)) {
            // Native owner must forward this exact event to the existing
            // semantic reducer. Do not consume it and later move a cursor
            // based on a stale CallbackDisposition::Current sample.
            return Err(ErrorCode::Unsupported);
        }
        let next = match (entry.stage, event) {
            (Stage::Attempted, NativeEvent::Accepted) => Some(Stage::Accepted),
            (Stage::Attempted | Stage::Accepted, NativeEvent::Started) => Some(Stage::Started),
            (Stage::Started, NativeEvent::Mark(mark))
                if entry.last_mark.is_none_or(|old| mark > old)
                    && entry
                        .marks
                        .binary_search_by_key(&mark, |item| item.id)
                        .is_ok() =>
            {
                Some(Stage::Started)
            }
            (Stage::Started, NativeEvent::Paused)
                if entry.native_pitch.is_none() || entry.pending_control == Some(true) =>
            {
                Some(Stage::Paused)
            }
            (Stage::Paused, NativeEvent::Resumed)
                if entry.native_pitch.is_none() || entry.pending_control == Some(false) =>
            {
                Some(Stage::Started)
            }
            (Stage::Prepared | Stage::NativeReady, NativeEvent::Cancelled)
            | (
                Stage::Attempted | Stage::Accepted | Stage::Started | Stage::Paused,
                NativeEvent::Completed
                | NativeEvent::Cancelled
                | NativeEvent::Failed
                | NativeEvent::Unknown,
            ) => None,
            _ => return Ok(CallbackDisposition::InvalidOrder),
        };
        if event.terminal() {
            let bound_mark = entry
                .page_line
                .map(|line| line.mark)
                .or(entry.plain_fragment.as_ref().map(|plain| plain.mark));
            if (entry.completion_bound || (observe_window_completion && entry.page_line.is_some()))
                && current
                && event == NativeEvent::Completed
                && bound_mark.is_some_and(|mark| entry.last_mark == Some(mark))
            {
                before_completion();
                current = self.presentation_current(&ledger, &entry.origin, entry.priority)?
                    && self.0.native_owner.load(Ordering::Acquire) == tag.id;
                if current {
                    complete(entry)?;
                }
            }
            let discontinuity = bound_mark.is_some_and(|mark| {
                event != NativeEvent::Completed || entry.last_mark != Some(mark)
            }) && self.retire_page_session(entry);
            if entry.stage == Stage::Prepared {
                // An explicitly cancelled token may still be held by the
                // adapter. Its later Drop must not cancel a newer token.
                let _ = self.0.prepared_owner.compare_exchange(
                    tag.id,
                    0,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
            }
            if entry.stage != Stage::Prepared {
                self.0.native_terminal(tag.id);
            }
            ledger.history.update(tag, event, current);
            ledger.retire(index, event);
            if discontinuity {
                ledger.counts.reading_discontinuities =
                    ledger.counts.reading_discontinuities.saturating_add(1);
            }
            if current && matches!(event, NativeEvent::Failed | NativeEvent::Unknown) {
                let state = self.0.admission.output_state();
                if state.epoch == tag.epoch {
                    let _ = self
                        .0
                        .admission
                        .advance_output_state(state, OutputAvailability::Unavailable);
                    ledger.health = None;
                }
            }
            drop(ledger);
            if discontinuity {
                self.0.selective_cancel.wake();
            }
            self.0.work.wake();
            return Ok(if current {
                CallbackDisposition::Current
            } else {
                CallbackDisposition::StaleRetired
            });
        }
        if let Some(stage) = next {
            let entry = ledger.entries.get_mut(index).ok_or(ErrorCode::Fault)?;
            entry.stage = stage;
            if matches!(event, NativeEvent::Paused | NativeEvent::Resumed) {
                entry.pending_control = None;
            }
            if let NativeEvent::Mark(mark) = event {
                entry.last_mark = Some(mark);
            }
            match event {
                NativeEvent::Accepted => {
                    ledger.counts.accepted = ledger.counts.accepted.saturating_add(1)
                }
                NativeEvent::Started => {
                    ledger.counts.started = ledger.counts.started.saturating_add(1)
                }
                _ => {}
            }
        }
        ledger.history.update(tag, event, true);
        Ok(CallbackDisposition::Current)
    }

    /// Explicit user opt-in. Disabling or clearing prevents pending old
    /// requests and late callbacks from recreating history.
    pub fn set_history_enabled(&self, enabled: bool) -> Result<(), ErrorCode> {
        let mut ledger = self.ledger()?;
        if ledger.history.enabled != enabled {
            ledger.history.clear();
            ledger.history.enabled = enabled && ledger.history.generation != u64::MAX;
        }
        Ok(())
    }

    pub fn clear_history(&self) -> Result<(), ErrorCode> {
        self.ledger()?.history.clear();
        Ok(())
    }

    /// Bounded content-free metadata for a user-initiated history view.
    /// No text, provider payload or document anchor in this snapshot.
    pub fn history_summaries(&self) -> Result<Vec<HistorySummary>, ErrorCode> {
        let ledger = self.ledger()?;
        Ok(ledger
            .history
            .items
            .iter()
            .map(|item| item.summary)
            .collect())
    }

    /// Only call for an explicit user request to inspect/copy one item.
    /// Does not invoke the clipboard or speak, and cannot re-authorize
    /// playback. The caller must not export or log the returned text.
    pub fn history_item_text(&self, tag: OutputTag) -> Result<HistoryText, ErrorCode> {
        let ledger = self.ledger()?;
        if !ledger.history.enabled {
            return Err(ErrorCode::Stale);
        }
        ledger
            .history
            .items
            .iter()
            .find(|item| item.summary.tag == tag)
            .map(|item| HistoryText(item.text.clone()))
            .ok_or(ErrorCode::Stale)
    }

    /// Observe only the exact original tag's retained inventory. Busy
    /// never means absent. Existing pending/prepared withdrawal policy
    /// alone may reap entries; no native terminal or backing release
    /// is inferred and this grants no dispatch authority.
    pub fn original_tag_pending(&self, tag: OutputTag) -> Result<bool, ErrorCode> {
        if tag.port != self.0.incarnation || tag.session != self.0.session {
            return Err(ErrorCode::Stale);
        }
        let mut ledger = self.ledger()?;
        self.reap_pending(&mut ledger)?;
        Ok(ledger.entries.iter().any(|entry| entry.tag == tag))
    }

    pub fn accounting(&self) -> Result<Accounting, ErrorCode> {
        let mut ledger = self.ledger()?;
        self.reap_pending(&mut ledger)?;
        Ok(Accounting {
            entries: ledger.occupied(),
            rendering: ledger.rendering_count(),
            charged_bytes: ledger.charged,
            native_backing_bytes: ledger
                .entries
                .iter()
                .filter_map(|entry| entry.backing.as_ref())
                .filter(|backing| !backing.drained)
                .map(|backing| backing.bytes as usize)
                .sum(),
            ..ledger.counts
        })
    }
}

/// A native owner obtains the exact host-attached W2 port, never creates
/// another scheduler or claims usability before the route is probed.
#[derive(Clone, Default)]
pub struct OutputConnection(Arc<OnceLock<OutputPort>>);

impl OutputConnection {
    pub fn port(&self) -> Option<OutputPort> {
        self.0.get().cloned()
    }
}

/// Implements the existing W1 scalar focus port. This is not full focus
/// reporting: the two independently obtained role/name facts have no
/// value, state, selection, hint or context payload.
pub struct FocusOutput {
    session: SessionId,
    route: Route,
    connection: OutputConnection,
}

impl FocusOutput {
    pub fn new(session: SessionId, route: Route) -> (Self, OutputConnection) {
        let connection = OutputConnection::default();
        (
            Self {
                session,
                route,
                connection: connection.clone(),
            },
            connection,
        )
    }
}

impl crate::host::SharedFocusOutput for FocusOutput {
    fn attach(&mut self, admission: &CommandAdmission) -> Result<(), crate::RuntimeError> {
        let port = OutputPort::new(admission.clone(), self.session, self.route)
            .map_err(|error| crate::RuntimeError::Speech(error.to_string()))?;
        self.connection
            .0
            .set(port)
            .map_err(|_| crate::RuntimeError::Speech("shared output already attached".into()))
    }

    fn submit(
        &mut self,
        command: &CommandOutputOrigin,
        role: &ProviderFact<okur_core::Role>,
        name: &ProviderFact<String>,
    ) -> Result<(), ErrorCode> {
        let port = self.connection.port().ok_or(ErrorCode::ProviderLost)?;
        let mut origin = port.command_origin(command)?;
        let scope = command.scope();
        for (source, capability, expected) in [
            (role.source, role.capability, Capability::Role),
            (name.source, name.capability, Capability::Name),
        ] {
            if source.session != scope.session
                || source.provider != scope.provider
                || capability != expected
            {
                return Err(ErrorCode::Stale);
            }
        }
        let provenance = FocusProvenance {
            role: ScalarFactIdentity::from_fact(role),
            name: ScalarFactIdentity::from_fact(name),
        };
        if matches!(provenance.role.status, FactStatus::Protected)
            || matches!(provenance.name.status, FactStatus::Protected)
        {
            return Err(ErrorCode::Protected);
        }
        if matches!(provenance.role.status, FactStatus::Denied)
            || matches!(provenance.name.status, FactStatus::Denied)
        {
            return Err(ErrorCode::PermissionDenied);
        }
        origin.identity.focus = Some(provenance);
        let name = match &name.fact {
            Fact::Known(name) => name.as_str(),
            _ => "",
        };
        let role = match &role.fact {
            Fact::Known(role) => okur_core::native_focus::role_word(role).unwrap_or(""),
            _ => "",
        };
        let separator = usize::from(!name.is_empty() && !role.is_empty());
        let bytes = name
            .len()
            .checked_add(role.len())
            .and_then(|n| n.checked_add(separator))
            .ok_or(ErrorCode::InvalidBudget)?;
        if bytes == 0 {
            return Err(ErrorCode::Partial);
        }
        // Use inherited role vocabulary, but no synthesized missing states.
        // Materialize the exact reserved payload, not a temporary copy.
        port.submit_payload_at_boundary(
            &origin,
            Priority::Interactive,
            bytes,
            &[],
            AdmissionPolicy::default(),
            || {
                let mut rendered = String::with_capacity(bytes);
                rendered.push_str(name);
                if separator != 0 {
                    rendered.push(' ');
                }
                rendered.push_str(role);
                Ok(rendered.into_boxed_str())
            },
            || {},
        )
        .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_profile::CommandProfile;
    use crate::events::{EventReceiver, LiveContext, ProviderHealth};
    use crate::EventSink;
    use okur_core::semantic_contract::*;
    use okur_core::settings::KeyboardSettings;

    #[test]
    fn optional_modality_discovery_is_independent_and_never_arms_speech() -> Result<(), String> {
        use okur_core::settings::{LessSpeech, SpeechMode};
        use AuxiliaryModality::{Cue, Tactile};
        let f = Fixture::new()?;
        let port = &f.port;
        let map = |e: ErrorCode| e.to_string();
        let route = Route {
            backend_revision: 1,
            settings_revision: 1,
        };
        let initial = f.admission.output_state();
        assert_eq!(
            port.auxiliary_status(Cue).map_err(map)?,
            AuxiliaryStatus::Disabled
        );
        port.select_auxiliary(Cue, Some(route)).map_err(map)?;
        port.select_auxiliary(Tactile, Some(route)).map_err(map)?;
        let cue = port.auxiliary_probe(Cue).map_err(map)?;
        let tactile = port.auxiliary_probe(Tactile).map_err(map)?;
        let older = port.auxiliary_probe(Cue).map_err(map)?;
        let newer = port.auxiliary_probe(Cue).map_err(map)?;
        assert_eq!(
            port.report_auxiliary(newer, AuxiliaryEvidence::Unavailable, Instant::now())
                .map_err(map)?,
            AuxiliaryStatus::Unavailable
        );
        assert_eq!(
            port.report_auxiliary(older, AuxiliaryEvidence::PresentUnqualified, Instant::now()),
            Err(ErrorCode::Stale)
        );
        assert_eq!(f.admission.output_state(), initial);
        assert_eq!(
            port.report_auxiliary(
                tactile,
                AuxiliaryEvidence::PresentUnqualified,
                Instant::now()
            )
            .map_err(map)?,
            AuxiliaryStatus::PresentUnqualified
        );
        let muted = port
            .set_speech_mode(SpeechMode::Less, LessSpeech::Muted)
            .map_err(map)?;
        assert_eq!(
            muted.availability,
            OutputAvailability::MutedWithoutAlternative
        );
        assert_eq!(
            port.auxiliary_status(Tactile).map_err(map)?,
            AuxiliaryStatus::PresentUnqualified
        );
        port.select_auxiliary(Cue, None).map_err(map)?;
        assert_eq!(
            port.report_auxiliary(cue, AuxiliaryEvidence::PresentUnqualified, Instant::now()),
            Err(ErrorCode::Stale)
        );
        port.select_auxiliary(Cue, Some(route)).map_err(map)?;
        assert_eq!(
            port.report_auxiliary(newer, AuxiliaryEvidence::PresentUnqualified, Instant::now()),
            Err(ErrorCode::Stale)
        );
        assert_eq!(
            port.auxiliary_status(Cue).map_err(map)?,
            AuxiliaryStatus::Unknown
        );
        assert_eq!(f.admission.output_state(), muted);
        assert_eq!(
            port.auxiliary_status(Tactile).map_err(map)?,
            AuxiliaryStatus::PresentUnqualified
        );
        // Deterministic lease expiry without sleeping.
        {
            let mut ledger = port.ledger().map_err(map)?;
            let at = Instant::now()
                .checked_sub(OUTPUT_HEALTH_LEASE)
                .ok_or("clock")?;
            ledger.tactile.observed_at = Some(at);
        }
        assert_eq!(
            port.auxiliary_status(Tactile).map_err(map)?,
            AuxiliaryStatus::Unknown
        );
        assert_eq!(f.admission.output_state(), muted);
        Ok(())
    }

    #[test]
    fn auxiliary_owner_retirement_requires_actual_drain_without_arming_output() -> Result<(), String>
    {
        use AuxiliaryModality::{Cue, Tactile};
        let f = Fixture::new()?;
        let port = &f.port;
        let map = |e: ErrorCode| e.to_string();
        let route = Route {
            backend_revision: 1,
            settings_revision: 1,
        };
        let next = Route {
            settings_revision: 2,
            ..route
        };
        let initial = f.admission.output_state();
        assert!(matches!(
            port.claim_auxiliary_owner(Cue, route),
            Err(ErrorCode::Stale)
        ));
        port.select_auxiliary(Cue, Some(route)).map_err(map)?;
        port.select_auxiliary(Tactile, Some(route)).map_err(map)?;
        let cue = port.claim_auxiliary_owner(Cue, route).map_err(map)?;
        let tactile = port.claim_auxiliary_owner(Tactile, route).map_err(map)?;
        assert_eq!(cue.route(), route);
        assert!(!cue.cancellation_requested());
        assert!(!tactile.cancellation_requested());
        assert!(matches!(
            port.claim_auxiliary_owner(Cue, route),
            Err(ErrorCode::Busy)
        ));
        port.select_auxiliary(Cue, Some(next)).map_err(map)?;
        assert!(cue.cancellation_requested());
        assert!(!tactile.cancellation_requested());
        assert!(matches!(
            port.claim_auxiliary_owner(Cue, next),
            Err(ErrorCode::Busy)
        ));
        {
            let held = port.ledger().map_err(map)?;
            // Actual owner release does not need the speech ledger.
            cue.release().map_err(map)?;
            assert_eq!(held.charged, 0);
        }
        let replacement = port.claim_auxiliary_owner(Cue, next).map_err(map)?;
        assert!(!replacement.cancellation_requested());
        assert_eq!(f.admission.output_state(), initial);
        assert_eq!(
            port.auxiliary_status(Cue).map_err(map)?,
            AuxiliaryStatus::Unknown
        );
        // No implicit release from a lost native owner.
        drop(replacement);
        port.select_auxiliary(Cue, Some(route)).map_err(map)?;
        assert!(matches!(
            port.claim_auxiliary_owner(Cue, route),
            Err(ErrorCode::Busy)
        ));
        assert!(!tactile.cancellation_requested());
        port.control().emergency_stop().map_err(map)?;
        assert!(tactile.cancellation_requested());
        tactile.release().map_err(map)?;
        assert!(matches!(
            port.claim_auxiliary_owner(Tactile, route),
            Err(ErrorCode::Stale)
        ));
        Ok(())
    }

    struct Fixture {
        sink: EventSink,
        receiver: EventReceiver,
        admission: CommandAdmission,
        port: OutputPort,
        source: SourceRef,
        context: LiveContext,
    }

    impl Fixture {
        fn new() -> Result<Self, String> {
            let (sink, receiver) = EventSink::bounded(8, || {});
            let (admission, port, source, context) = Self::configure(&sink)?;
            let f = Self {
                sink,
                receiver,
                admission,
                port,
                source,
                context,
            };
            assert_eq!(
                f.admission.output_state().availability,
                OutputAvailability::Unknown
            );
            f.ready()?;
            Ok(f)
        }

        fn configure(
            sink: &EventSink,
        ) -> Result<(CommandAdmission, OutputPort, SourceRef, LiveContext), String> {
            let scope = Scope {
                provider: Some(ProviderInstanceId::FIRST),
                process: Some(ProcessIncarnation::FIRST),
                window: Some(WindowIncarnation::FIRST),
                root: Some(RootIncarnation::FIRST),
                document: Some(DocumentGeneration::FIRST),
                focus: Some(FocusGeneration::FIRST),
                ..Scope::session(SessionId::FIRST)
            };
            let target = ObjectRef {
                scope: ObjectScope {
                    session: scope.session,
                    provider: ProviderInstanceId::FIRST,
                    process: ProcessIncarnation::FIRST,
                    window: WindowIncarnation::FIRST,
                    root: scope.root,
                    generation: ObjectGeneration::FIRST,
                },
                token: ObjectToken::FIRST,
            };
            let context = LiveContext {
                resolved: ScopeState {
                    scope,
                    object: Some(target),
                    revision: Some(RevisionRef {
                        object: target,
                        revision: Revision::FIRST,
                    }),
                    text_revision: None,
                },
                permission: Permission::Granted,
                sensitivity: Sensitivity::Ordinary,
                editable: Fact::Known(false),
                health: ProviderHealth::Healthy,
            };
            let source = SourceRef {
                session: scope.session,
                provider: scope.provider,
                source: SourceId::FIRST,
            };
            let generation = sink
                .publish_live_contexts(0, &[context])
                .map_err(|e| e.to_string())?;
            sink.register_live_source(generation, source)
                .map_err(|e| e.to_string())?;
            let profile = CommandProfile::inherited(1, KeyboardSettings::default())
                .map_err(|e| format!("{e:?}"))?;
            let admission =
                CommandAdmission::new(sink.clone(), profile).map_err(|e| format!("{e:?}"))?;
            let port = OutputPort::new(
                admission.clone(),
                scope.session,
                Route {
                    backend_revision: 1,
                    settings_revision: 1,
                },
            )
            .map_err(|e| e.to_string())?;
            Ok((admission, port, source, context))
        }
        fn ready(&self) -> Result<(), String> {
            let ticket = self.port.health_ticket().map_err(|e| e.to_string())?;
            self.port
                .report_health(
                    ticket,
                    HealthEvidence::SelectedUsable {
                        observed_at: Instant::now(),
                    },
                )
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        fn metadata(&self, sequence: SourceSequence) -> LiveMetadata {
            Self::metadata_for(self.source, self.context, sequence)
        }
        fn metadata_for(
            source: SourceRef,
            context: LiveContext,
            sequence: SourceSequence,
        ) -> LiveMetadata {
            LiveMetadata {
                schema: LIVE_VERSION,
                source,
                source_seq: sequence,
                scope: context.resolved.scope,
                matching: ScopeMatch::Window,
                observed_at: MonoInstant {
                    clock: ClockId::FIRST,
                    nanos: sequence.get(),
                },
                enqueued_at: MonoInstant {
                    clock: ClockId::FIRST,
                    nanos: sequence.get(),
                },
                causal: None,
                target: None,
                revision: None,
                text_revision: None,
                sensitivity: Sensitivity::Ordinary,
            }
        }
        async fn origin(&mut self, sequence: SourceSequence) -> Result<OutputOrigin, ErrorCode> {
            let capture = self.port.begin_observation(self.source, sequence)?;
            let metadata = self.metadata(sequence);
            let envelope = crate::events::LiveEnvelope::new(
                capture.lease.generation,
                metadata,
                okur_core::event::AccessibilityEvent::AppNotification {
                    text: "synthetic notification".into(),
                    politeness: okur_core::event::Politeness::Assertive,
                    app: None,
                },
            )?;
            if !matches!(
                self.sink.send_live(
                    envelope,
                    &self.context.resolved,
                    Some(capture.document_epoch)
                ),
                Admission::Accepted(_)
            ) {
                return Err(ErrorCode::Fault);
            }
            let mut item = self.receiver.recv_scoped().await.ok_or(ErrorCode::Fault)?;
            capture.admitted(item.take_output_receipt().ok_or(ErrorCode::Fault)?, None)
        }
        fn next(&self) -> Result<PreparedDispatch, ErrorCode> {
            self.port.take_dispatch()?.ok_or(ErrorCode::Stale)
        }
    }

    #[tokio::test]
    async fn observation_receipt_cannot_cross_identically_numbered_runtime_lanes(
    ) -> Result<(), String> {
        let first = Fixture::new()?;
        let mut second = Fixture::new()?;
        let map = |e: ErrorCode| e.to_string();
        let sequence = SourceSequence::FIRST;
        let capture = first
            .port
            .begin_observation(first.source, sequence)
            .map_err(map)?;
        let original = second
            .port
            .begin_observation(second.source, sequence)
            .map_err(map)?;
        let metadata = second.metadata(sequence);
        assert_eq!(first.metadata(sequence), metadata);
        let envelope = crate::events::LiveEnvelope::new(
            original.lease.generation,
            metadata,
            okur_core::event::AccessibilityEvent::AppNotification {
                text: "same numeric identity".into(),
                politeness: okur_core::event::Politeness::Assertive,
                app: None,
            },
        )
        .map_err(map)?;
        assert!(matches!(
            second.sink.send_live(
                envelope,
                &second.context.resolved,
                Some(original.document_epoch)
            ),
            Admission::Accepted(_)
        ));
        let mut item = second.receiver.recv_scoped().await.ok_or("receipt")?;
        assert!(matches!(
            capture.admitted(item.take_output_receipt().ok_or("receipt")?, None),
            Err(ErrorCode::Stale)
        ));
        assert!(item.take_output_receipt().is_none());
        assert_eq!(first.port.accounting().map_err(map)?.committed, 0);
        assert_eq!(second.port.accounting().map_err(map)?.committed, 0);
        Ok(())
    }

    #[tokio::test]
    async fn isolated_notification_reducer_retains_independent_and_attested_receipts(
    ) -> Result<(), String> {
        use crate::events::{notification_output::IsolatedNotificationReduction, LiveEnvelope};
        use crate::speech::{SilentSynthesizers, TtsManager};
        use crate::synthesizer::{
            NativeOperationIdentity, NativePlaybackControl, TtsEngine, TtsError, VoiceInfo,
        };
        use okur_core::event::{AccessibilityEvent, LiveRegionEvent, Politeness};
        type Calls = Arc<Mutex<Vec<(NativeOperationIdentity, String)>>>;
        type Controls = Arc<Mutex<Vec<(NativeOperationIdentity, NativePlaybackControl)>>>;
        struct Recording(Calls, Controls);
        impl TtsEngine for Recording {
            fn name(&self) -> &str {
                "Notification recording fixture"
            }
            fn speak(&mut self, _: &str, _: bool) -> Result<(), TtsError> {
                Err(TtsError::Unsupported("untagged fixture invocation".into()))
            }
            fn speak_tagged(
                &mut self,
                identity: NativeOperationIdentity,
                text: &str,
                mark: Option<u64>,
                _: i32,
            ) -> Result<(), TtsError> {
                assert_eq!(mark, None);
                self.0
                    .lock()
                    .map_err(|_| TtsError::InitFailed("fixture".into()))?
                    .push((identity, text.to_owned()));
                Ok(())
            }
            fn control_tagged(
                &mut self,
                identity: NativeOperationIdentity,
                control: NativePlaybackControl,
            ) -> Result<(), TtsError> {
                self.1
                    .lock()
                    .map_err(|_| TtsError::InitFailed("fixture".into()))?
                    .push((identity, control));
                Ok(())
            }
            fn stop(&mut self) -> Result<(), TtsError> {
                Ok(())
            }
            fn pause(&mut self) -> Result<(), TtsError> {
                Ok(())
            }
            fn resume(&mut self) -> Result<(), TtsError> {
                Ok(())
            }
            fn set_rate(&mut self, _: i32) -> Result<(), TtsError> {
                Ok(())
            }
            fn get_rate(&self) -> i32 {
                0
            }
            fn set_volume(&mut self, _: u16) -> Result<(), TtsError> {
                Ok(())
            }
            fn get_volume(&self) -> u16 {
                100
            }
            fn is_speaking(&self) -> bool {
                false
            }
            fn get_voices(&self) -> Vec<VoiceInfo> {
                Vec::new()
            }
            fn set_voice(&mut self, _: &str) -> Result<(), TtsError> {
                Ok(())
            }
            fn wait_until_done(&mut self, _: u32) -> Result<(), TtsError> {
                Ok(())
            }
        }
        let calls = Arc::new(Mutex::new(Vec::new()));
        let controls = Arc::new(Mutex::new(Vec::new()));
        let mut manager = TtsManager::with_engine(
            Arc::new(SilentSynthesizers),
            Box::new(Recording(calls.clone(), controls.clone())),
            okur_core::settings::Synthesizer::Auto,
        );
        let mut reducer = IsolatedNotificationReduction::new(|| {});
        let sink = reducer.sink().clone();
        let (_admission, port, source, context) = Fixture::configure(&sink)?;
        let map = |e: ErrorCode| e.to_string();
        let ticket = port.health_ticket().map_err(map)?;
        port.report_health(
            ticket,
            HealthEvidence::SelectedUsable {
                observed_at: Instant::now(),
            },
        )
        .map_err(map)?;
        let route = Route {
            backend_revision: 1,
            settings_revision: 1,
        };
        port.set_history_enabled(true).map_err(map)?;
        let mut sequence = SourceSequence::FIRST;
        let mut tags = Vec::new();
        for paired in [false, false, true] {
            let primary = port.begin_observation(source, sequence).map_err(map)?;
            let mut metadata = Fixture::metadata_for(source, context, sequence);
            metadata.matching = ScopeMatch::ObjectRevision;
            metadata.target = context.resolved.object;
            metadata.revision = context.resolved.revision;
            metadata.causal = Some(CausalId::FIRST);
            let mut extra = None;
            let (envelope, expected_primary, expected_paired, capture) = if paired {
                let next = sequence.checked_next().ok_or("next")?;
                let second = port.begin_observation(source, next).map_err(map)?;
                let other = LiveMetadata {
                    source_seq: next,
                    observed_at: MonoInstant {
                        clock: ClockId::FIRST,
                        nanos: next.get(),
                    },
                    enqueued_at: MonoInstant {
                        clock: ClockId::FIRST,
                        nanos: next.get(),
                    },
                    ..metadata
                };
                let mut region = LiveRegionEvent::new("same move", Politeness::Assertive);
                region.atomic = true;
                region.region_id = Some("fixture".into());
                let first = LiveEnvelope::new(
                    primary.lease.generation,
                    metadata,
                    AccessibilityEvent::LiveRegion(region),
                )
                .map_err(map)?;
                let last = LiveEnvelope::new(
                    second.lease.generation,
                    other,
                    AccessibilityEvent::AppNotification {
                        text: "same move".into(),
                        politeness: Politeness::Assertive,
                        app: None,
                    },
                )
                .map_err(map)?;
                extra = Some(primary);
                sequence = next;
                (
                    LiveEnvelope::owner_attested_pair(first, last).map_err(|_| "pair")?,
                    other,
                    Some(metadata),
                    second,
                )
            } else {
                (
                    LiveEnvelope::new(
                        primary.lease.generation,
                        metadata,
                        AccessibilityEvent::AppNotification {
                            text: "same move".into(),
                            politeness: Politeness::Assertive,
                            app: None,
                        },
                    )
                    .map_err(map)?,
                    metadata,
                    None,
                    primary,
                )
            };
            assert!(matches!(
                sink.send_live(envelope, &context.resolved, Some(capture.document_epoch)),
                Admission::Accepted(_)
            ));
            let receipt = reducer.next().await.map_err(map)?.ok_or("receipt")?;
            assert_eq!(
                receipt.metadata().map_err(map)?,
                (expected_primary, expected_paired)
            );
            use crate::events::notification_output::NotificationBindStep;
            let pending = receipt.pending_bind(capture, extra);
            let pending = sink
                .with_live_write_held(|| pending.try_bind())
                .map_err(map)?
                .map_err(map)?;
            let NotificationBindStep::Busy(pending) = pending else {
                return Err("binding did not retain on Busy".into());
            };
            assert_eq!(port.accounting().map_err(map)?.committed, tags.len() as u64);
            let NotificationBindStep::Ready(mut presentation) = pending.try_bind().map_err(map)?
            else {
                return Err("binding still Busy".into());
            };
            assert_eq!(presentation.identity().observation, Some(expected_primary));
            assert_eq!(
                presentation.identity().correlated_observation,
                expected_paired
            );
            let dropped = presentation
                .prepare(&port, &manager, route, 128)
                .map_err(map)?;
            drop(dropped);
            assert_eq!(port.accounting().map_err(map)?.charged_bytes, 0);
            let tag = presentation
                .prepare_history_eligible(&port, &manager, route, 128)
                .map_err(map)?
                .run()
                .map_err(map)?;
            assert!(matches!(
                presentation.prepare(&port, &manager, route, 128),
                Err(ErrorCode::Stale)
            ));
            tags.push(tag);
            drop(presentation);
            let ready = port.take_dispatch().map_err(map)?.ok_or("dispatch")?;
            assert_eq!(ready.tag(), tag);
            let mut native = port.begin_native_call(&ready).map_err(map)?;
            assert_eq!(port.history_summaries().map_err(map)?.len(), tags.len() - 1);
            manager
                .invoke_fenced_speech(&port, route, &mut native)
                .map_err(map)?;
            assert_eq!(native.text(), "same move");
            let summaries = port.history_summaries().map_err(map)?;
            assert_eq!(summaries.len(), tags.len());
            assert_eq!(
                summaries.last().map(|s| s.stage),
                Some(HistoryStage::Attempted)
            );
            let mut started = native
                .retain_progress(NativeProgress::Started)
                .map_err(map)?;
            assert_eq!(started.acknowledge(&port), Ok(CallbackDisposition::Current));
            let identity = calls.lock().map_err(|_| "calls")?.last().ok_or("call")?.0;
            assert_eq!(identity.tag(), tag);
            assert_ne!(identity.manager_revision(), 0);
            manager
                .pause_fenced_speech(&port, route, &mut native)
                .map_err(map)?;
            let mut paused = native
                .retain_progress(NativeProgress::Paused)
                .map_err(map)?;
            assert_eq!(paused.acknowledge(&port), Ok(CallbackDisposition::Current));
            manager
                .resume_fenced_speech(&port, route, &mut native)
                .map_err(map)?;
            let mut resumed = native
                .retain_progress(NativeProgress::Resumed)
                .map_err(map)?;
            assert_eq!(resumed.acknowledge(&port), Ok(CallbackDisposition::Current));
            assert_eq!(
                controls.lock().map_err(|_| "controls")?.last().copied(),
                Some((identity, NativePlaybackControl::Resume))
            );
            let mut terminal = native.release(NativeTerminal::Completed);
            assert_eq!(
                terminal.acknowledge(&port),
                Ok(CallbackDisposition::Current)
            );
            sequence = sequence.checked_next().ok_or("sequence")?;
        }
        assert!(tags.windows(2).all(|pair| matches!(pair, [a,b] if a != b)));
        let calls = calls.lock().map_err(|_| "calls")?;
        assert_eq!(
            calls
                .iter()
                .map(|(identity, _)| identity.tag())
                .collect::<Vec<_>>(),
            tags
        );
        assert!(calls.iter().all(|(_, text)| text == "same move"));
        let controls = controls.lock().map_err(|_| "controls")?;
        assert_eq!(controls.len(), 6);
        for ((identity, _), pair) in calls.iter().zip(controls.as_chunks::<2>().0) {
            assert_eq!(
                pair,
                &[
                    (*identity, NativePlaybackControl::Pause),
                    (*identity, NativePlaybackControl::Resume)
                ]
            );
        }
        let history = port.history_summaries().map_err(map)?;
        assert_eq!(history.iter().map(|s| s.tag).collect::<Vec<_>>(), tags);
        for item in history {
            assert_eq!(item.stage, HistoryStage::Completed);
            assert!(item.started);
            assert_eq!(
                port.history_item_text(item.tag).map_err(map)?.as_str(),
                "same move"
            );
        }
        let accounting = port.accounting().map_err(map)?;
        assert_eq!(
            (
                accounting.committed,
                accounting.completed,
                accounting.charged_bytes
            ),
            (3, 3, 0)
        );
        Ok(())
    }

    #[tokio::test]
    async fn typed_announcement_reserves_exact_rendered_bytes_and_preserves_role_state(
    ) -> Result<(), String> {
        use okur_core::announcement::{Line, Part, PartKind};
        let mut f = Fixture::new()?;
        let original = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let mut announcement = Announcement::new(vec![
            Line::new(vec![
                Part::new(PartKind::Name, "א😀"),
                Part::role("check box"),
                Part::state("checked"),
            ]),
            Line::text(""),
            Line::of(PartKind::Hint, "hint").on_arrival(),
        ]);
        announcement.retain(|kind| kind != PartKind::Hint);
        let expected = announcement.render();
        let tag = f
            .port
            .submit_announcement(&original, Priority::Interactive, &announcement)
            .map_err(|e| e.to_string())?;
        assert_eq!(
            f.port
                .accounting()
                .map_err(|e| e.to_string())?
                .charged_bytes,
            ENTRY_CHARGE + expected.len()
        );
        let prepared = f.next().map_err(|e| e.to_string())?;
        let native = f
            .port
            .begin_native_call(&prepared)
            .map_err(|e| e.to_string())?;
        assert_eq!(native.text(), expected);
        drop(native);
        assert_eq!(
            f.port.callback(tag, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        // Deliberate repeat is a new identity, not text-based deduplication.
        let repeat = f
            .origin(SourceSequence::FIRST.checked_next().ok_or("sequence")?)
            .await
            .map_err(|e| e.to_string())?;
        let second = f
            .port
            .submit_announcement(&repeat, Priority::Interactive, &announcement)
            .map_err(|e| e.to_string())?;
        assert_ne!(tag, second);
        let prepared = f.next().map_err(|e| e.to_string())?;
        let native = f
            .port
            .begin_native_call(&prepared)
            .map_err(|e| e.to_string())?;
        assert_eq!(native.text(), expected);
        drop(native);
        assert_eq!(
            f.port.callback(second, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        assert_eq!(
            f.port
                .accounting()
                .map_err(|e| e.to_string())?
                .charged_bytes,
            0
        );
        Ok(())
    }

    #[tokio::test]
    async fn typed_announcement_budget_protection_and_final_fence() -> Result<(), String> {
        use okur_core::announcement::Line;
        let mut f = Fixture::new()?;
        let original = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let oversized = Announcement::new(vec![Line::text("x".repeat(MAX_UTTERANCE_BYTES + 1))]);
        let too_many = Announcement::new(vec![Line::default(); MAX_ANNOUNCEMENT_ITEMS + 1]);
        assert_eq!(
            f.port
                .submit_announcement(&original, Priority::Interactive, &oversized),
            Err(ErrorCode::InvalidBudget)
        );
        assert_eq!(
            f.port
                .submit_announcement(&original, Priority::Interactive, &too_many),
            Err(ErrorCode::InvalidBudget)
        );
        let mut protected = original.clone();
        protected.identity.sensitivity = Sensitivity::Protected;
        assert_eq!(
            f.port
                .submit_announcement(&protected, Priority::Interactive, &oversized),
            Err(ErrorCode::Protected)
        );
        let ordinary = Announcement::from_text("synthetic ordinary");
        let control = f.port.control();
        assert_eq!(
            f.port.submit_announcement_at_boundary(
                &original,
                Priority::Interactive,
                &ordinary,
                || {
                    assert!(control.interrupt().is_ok());
                }
            ),
            Err(ErrorCode::Stale)
        );
        assert_eq!(
            f.port.accounting().map_err(|e| e.to_string())?,
            Accounting::default()
        );
        Ok(())
    }

    #[tokio::test]
    async fn reservation_is_invisible_when_stop_wins_before_commit() -> Result<(), String> {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let control = f.port.control();
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                barrier.wait();
                assert!(control.interrupt().is_ok());
                barrier.wait();
            });
            assert_eq!(
                f.port
                    .submit_at_boundary(&origin, Priority::Interactive, "synthetic", || {
                        barrier.wait();
                        barrier.wait();
                    }),
                Err(ErrorCode::Stale)
            );
        });
        assert_eq!(
            f.port.accounting().map_err(|e| e.to_string())?,
            Accounting::default()
        );
        Ok(())
    }

    #[tokio::test]
    async fn commit_wins_then_stop_prevents_dispatch_and_cancels_prepared() -> Result<(), String> {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let tag = f
            .port
            .submit(&origin, Priority::Interactive, "one")
            .map_err(|e| e.to_string())?;
        let dispatch = f.next().map_err(|e| e.to_string())?;
        assert_eq!(tag, dispatch.tag());
        f.port.control().interrupt().map_err(|e| e.to_string())?;
        assert!(matches!(
            f.port.begin_native_call(&dispatch),
            Err(ErrorCode::CancelledBeforeDispatch)
        ));
        assert!(
            f.port
                .accounting()
                .map_err(|e| e.to_string())?
                .charged_bytes
                > 0
        );
        drop(dispatch);
        assert_eq!(
            f.port.callback(tag, NativeEvent::Cancelled),
            Ok(CallbackDisposition::StaleRetired)
        );
        assert_eq!(
            f.port.callback(tag, NativeEvent::Cancelled),
            Ok(CallbackDisposition::Stale)
        );
        let a = f.port.accounting().map_err(|e| e.to_string())?;
        assert_eq!(
            (a.committed, a.retired, a.entries, a.charged_bytes),
            (1, 1, 0, 0)
        );
        Ok(())
    }

    #[tokio::test]
    async fn original_tag_inventory_withdrawal_is_exact_and_content_free() -> Result<(), String> {
        let mut f = Fixture::new()?;
        let map = |e: ErrorCode| e.to_string();
        let origin = f.origin(SourceSequence::FIRST).await.map_err(map)?;
        let tag = f
            .port
            .submit(&origin, Priority::Reading, "original")
            .map_err(map)?;
        let prepared = f.next().map_err(map)?;
        assert_eq!(prepared.tag(), tag);
        let critical = f
            .port
            .submit(&origin, Priority::Critical, "critical")
            .map_err(map)?;
        let queued = f
            .port
            .submit(&origin, Priority::Background, "queued")
            .map_err(map)?;
        assert_eq!(f.port.original_tag_pending(tag), Ok(true));
        {
            let _held = f.port.ledger().map_err(map)?;
            assert_eq!(f.port.original_tag_pending(tag), Err(ErrorCode::Busy));
        }
        let foreign = Fixture::new()?;
        assert_eq!(
            foreign.port.original_tag_pending(tag),
            Err(ErrorCode::Stale)
        );
        drop(prepared);
        assert_eq!(f.port.original_tag_pending(tag), Ok(false));
        assert_eq!(f.port.original_tag_pending(critical), Ok(true));
        assert_eq!(f.port.original_tag_pending(queued), Ok(true));
        let ready = f.next().map_err(map)?;
        assert_eq!(ready.tag(), critical);
        let native = f.port.begin_native_call(&ready).map_err(map)?;
        assert_eq!(f.port.original_tag_pending(critical), Ok(true));
        assert_eq!(
            f.port.callback(tag, NativeEvent::Completed),
            Ok(CallbackDisposition::Stale)
        );
        assert_eq!(f.port.original_tag_pending(critical), Ok(true));
        assert_eq!(f.port.original_tag_pending(queued), Ok(true));
        drop(native);
        assert_eq!(
            f.port.callback(critical, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        assert_eq!(f.port.original_tag_pending(critical), Ok(false));
        assert_eq!(f.port.original_tag_pending(queued), Ok(true));
        Ok(())
    }

    #[tokio::test]
    async fn stale_native_callbacks_cannot_resume_or_clear_new_output() -> Result<(), String> {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let tag = f
            .port
            .submit(&origin, Priority::Reading, "old")
            .map_err(|e| e.to_string())?;
        let dispatch = f.next().map_err(|e| e.to_string())?;
        let dispatch = f
            .port
            .begin_native_call(&dispatch)
            .map_err(|e| e.to_string())?;
        assert_eq!(
            f.port.callback(tag, NativeEvent::Started),
            Ok(CallbackDisposition::Current)
        );
        let stale_probe = f.port.health_ticket().map_err(|e| e.to_string())?;
        f.port.control().interrupt().map_err(|e| e.to_string())?;
        assert_eq!(
            f.port.report_health(
                stale_probe,
                HealthEvidence::SelectedUsable {
                    observed_at: Instant::now()
                }
            ),
            Err(ErrorCode::Stale)
        );
        assert_eq!(
            f.port.callback(tag, NativeEvent::Mark(1)),
            Ok(CallbackDisposition::Stale)
        );
        drop(dispatch);
        assert_eq!(
            f.port.callback(tag, NativeEvent::Cancelled),
            Ok(CallbackDisposition::StaleRetired)
        );
        f.ready()?;
        let fresh = f
            .origin(SourceSequence::FIRST.checked_next().ok_or("sequence")?)
            .await
            .map_err(|e| e.to_string())?;
        let newer = f
            .port
            .submit(&fresh, Priority::Interactive, "new")
            .map_err(|e| e.to_string())?;
        assert_ne!(tag, newer);
        assert_eq!(
            f.port.callback(tag, NativeEvent::Failed),
            Ok(CallbackDisposition::Stale)
        );
        assert_eq!(
            f.admission.output_state().availability,
            OutputAvailability::Usable
        );
        assert_eq!(f.port.accounting().map_err(|e| e.to_string())?.entries, 1);
        Ok(())
    }

    #[tokio::test]
    async fn independent_equal_text_is_not_deduplicated() -> Result<(), String> {
        let mut f = Fixture::new()?;
        let a = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let b = f
            .origin(SourceSequence::FIRST.checked_next().ok_or("sequence")?)
            .await
            .map_err(|e| e.to_string())?;
        let t1 = f
            .port
            .submit(&a, Priority::Interactive, "same move")
            .map_err(|e| e.to_string())?;
        let t2 = f
            .port
            .submit(&b, Priority::Interactive, "same move")
            .map_err(|e| e.to_string())?;
        assert_ne!(t1, t2);
        for expected in [t1, t2] {
            let dispatch = f.next().map_err(|e| e.to_string())?;
            assert_eq!(dispatch.tag(), expected);
            let dispatch = f
                .port
                .begin_native_call(&dispatch)
                .map_err(|e| e.to_string())?;
            assert_eq!(dispatch.text(), "same move");
            drop(dispatch);
            assert_eq!(
                f.port.callback(expected, NativeEvent::Completed),
                Ok(CallbackDisposition::Current)
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn attested_same_action_pair_retains_both_original_observations() -> Result<(), String> {
        use crate::events::LiveEnvelope;
        use okur_core::event::{AccessibilityEvent, LiveRegionEvent, Politeness};
        let mut f = Fixture::new()?;
        let first = SourceSequence::FIRST;
        let second = first.checked_next().ok_or("sequence")?;
        let a = f
            .port
            .begin_observation(f.source, first)
            .map_err(|e| e.to_string())?;
        let b = f
            .port
            .begin_observation(f.source, second)
            .map_err(|e| e.to_string())?;
        let mut ma = f.metadata(first);
        ma.matching = ScopeMatch::ObjectRevision;
        ma.target = f.context.resolved.object;
        ma.revision = f.context.resolved.revision;
        ma.causal = Some(CausalId::FIRST);
        let mb = LiveMetadata {
            source_seq: second,
            observed_at: MonoInstant {
                clock: ClockId::FIRST,
                nanos: second.get(),
            },
            enqueued_at: MonoInstant {
                clock: ClockId::FIRST,
                nanos: second.get(),
            },
            ..ma
        };
        let mut region = LiveRegionEvent::new("same move", Politeness::Assertive);
        region.atomic = true;
        region.region_id = Some("synthetic".into());
        let e1 = LiveEnvelope::new(
            a.lease.generation,
            ma,
            AccessibilityEvent::LiveRegion(region),
        )
        .map_err(|e| e.to_string())?;
        let e2 = LiveEnvelope::new(
            b.lease.generation,
            mb,
            AccessibilityEvent::AppNotification {
                text: "same move".into(),
                politeness: Politeness::Assertive,
                app: None,
            },
        )
        .map_err(|e| e.to_string())?;
        let pair = LiveEnvelope::owner_attested_pair(e1, e2).map_err(|_| "pair rejected")?;
        assert!(matches!(
            f.sink
                .send_live(pair, &f.context.resolved, Some(b.document_epoch)),
            Admission::Accepted(_)
        ));
        let mut item = f.receiver.recv_scoped().await.ok_or("missing item")?;
        let origin = b
            .admitted(
                item.take_output_receipt().ok_or("missing receipt")?,
                Some(a),
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(origin.identity().observation, Some(mb));
        assert_eq!(origin.identity().correlated_observation, Some(ma));
        let tag = f
            .port
            .submit(&origin, Priority::Interactive, "same move")
            .map_err(|e| e.to_string())?;
        assert_eq!(f.port.accounting().map_err(|e| e.to_string())?.entries, 1);
        let prepared = f.next().map_err(|e| e.to_string())?;
        let native = f
            .port
            .begin_native_call(&prepared)
            .map_err(|e| e.to_string())?;
        assert_eq!(native.tag(), tag);
        drop(native);
        assert_eq!(
            f.port.callback(tag, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        assert!(f.port.take_dispatch().map_err(|e| e.to_string())?.is_none());
        Ok(())
    }

    #[tokio::test]
    async fn attested_pair_across_reading_cut_cannot_refresh_older_capture() -> Result<(), String> {
        use crate::events::LiveEnvelope;
        use okur_core::event::{AccessibilityEvent, LiveRegionEvent, Politeness};
        let mut f = Fixture::new()?;
        let feedback = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let first = SourceSequence::FIRST.checked_next().ok_or("sequence")?;
        let second = first.checked_next().ok_or("sequence")?;
        let a = f
            .port
            .begin_observation(f.source, first)
            .map_err(|e| e.to_string())?;
        let interrupt = f
            .port
            .submit_interrupting_reading(&feedback, Priority::Critical, "urgent")
            .map_err(|e| e.to_string())?;
        let b = f
            .port
            .begin_observation(f.source, second)
            .map_err(|e| e.to_string())?;
        let mut ma = f.metadata(first);
        ma.matching = ScopeMatch::ObjectRevision;
        ma.target = f.context.resolved.object;
        ma.revision = f.context.resolved.revision;
        ma.causal = Some(CausalId::FIRST);
        let mb = LiveMetadata {
            source_seq: second,
            observed_at: MonoInstant {
                clock: ClockId::FIRST,
                nanos: second.get(),
            },
            enqueued_at: MonoInstant {
                clock: ClockId::FIRST,
                nanos: second.get(),
            },
            ..ma
        };
        let mut region = LiveRegionEvent::new("same move", Politeness::Assertive);
        region.atomic = true;
        region.region_id = Some("synthetic".into());
        let e1 = LiveEnvelope::new(
            a.lease.generation,
            ma,
            AccessibilityEvent::LiveRegion(region),
        )
        .map_err(|e| e.to_string())?;
        let e2 = LiveEnvelope::new(
            b.lease.generation,
            mb,
            AccessibilityEvent::AppNotification {
                text: "same move".into(),
                politeness: Politeness::Assertive,
                app: None,
            },
        )
        .map_err(|e| e.to_string())?;
        let pair = LiveEnvelope::owner_attested_pair(e1, e2).map_err(|_| "pair rejected")?;
        assert!(matches!(
            f.sink
                .send_live(pair, &f.context.resolved, Some(b.document_epoch)),
            Admission::Accepted(_)
        ));
        let mut item = f.receiver.recv_scoped().await.ok_or("missing item")?;
        let origin = b
            .admitted(
                item.take_output_receipt().ok_or("missing receipt")?,
                Some(a),
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(origin.identity().observation, Some(mb));
        assert_eq!(origin.identity().correlated_observation, Some(ma));
        assert_eq!(
            f.port.submit(&origin, Priority::Reading, "old pair"),
            Err(ErrorCode::Stale)
        );
        assert!(!f
            .port
            .reading_is_current(&origin)
            .map_err(|e| e.to_string())?);
        let prepared = f.next().map_err(|e| e.to_string())?;
        assert_eq!(prepared.tag(), interrupt);
        drop(
            f.port
                .begin_native_call(&prepared)
                .map_err(|e| e.to_string())?,
        );
        assert_eq!(
            f.port.callback(interrupt, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        let tag = f
            .port
            .submit(&origin, Priority::Interactive, "same move")
            .map_err(|e| e.to_string())?;
        assert_eq!(f.port.accounting().map_err(|e| e.to_string())?.entries, 1);
        let prepared = f.next().map_err(|e| e.to_string())?;
        let native = f
            .port
            .begin_native_call(&prepared)
            .map_err(|e| e.to_string())?;
        assert_eq!(native.tag(), tag);
        drop(native);
        assert_eq!(
            f.port.callback(tag, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        assert!(f.port.take_dispatch().map_err(|e| e.to_string())?.is_none());
        Ok(())
    }

    #[tokio::test]
    async fn critical_reserve_preserves_count_and_byte_headroom() -> Result<(), String> {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        for index in 0..(MAX_OUTPUTS - CRITICAL_RESERVED_SLOTS - INTERACTIVE_RESERVED_SLOTS) {
            f.port
                .submit(&origin, Priority::Background, "background")
                .map_err(|e| {
                    format!("background slot {index}: {e}; entry charge {ENTRY_CHARGE}")
                })?;
        }
        assert_eq!(
            f.port.submit(&origin, Priority::Background, "ordinary"),
            Err(ErrorCode::Busy)
        );
        for _ in 0..INTERACTIVE_RESERVED_SLOTS {
            f.port
                .submit(&origin, Priority::Interactive, "intentional")
                .map_err(|e| {
                    format!(
                        "interactive count: {e}; entry charge {ENTRY_CHARGE}; inventory {:?}",
                        f.port.accounting()
                    )
                })?;
        }
        assert_eq!(
            f.port.submit(&origin, Priority::Interactive, "overflow"),
            Err(ErrorCode::Busy)
        );
        let first = f
            .port
            .submit(&origin, Priority::Critical, "urgent one")
            .map_err(|e| e.to_string())?;
        let second = f
            .port
            .submit(&origin, Priority::Critical, "urgent two")
            .map_err(|e| e.to_string())?;
        assert_eq!(
            f.port.submit(&origin, Priority::Critical, "overflow"),
            Err(ErrorCode::Busy)
        );
        assert_eq!(f.next().map_err(|e| e.to_string())?.tag(), first);
        assert_ne!(first, second);

        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let full = "x".repeat(MAX_UTTERANCE_BYTES);
        let mut admitted = 0;
        loop {
            match f.port.submit(&origin, Priority::Reading, &full) {
                Ok(_) => admitted += 1,
                Err(ErrorCode::Busy) => break,
                Err(e) => return Err(e.to_string()),
            }
        }
        assert!(admitted < MAX_OUTPUTS - CRITICAL_RESERVED_SLOTS - INTERACTIVE_RESERVED_SLOTS);
        for _ in 0..INTERACTIVE_RESERVED_SLOTS {
            f.port
                .submit(&origin, Priority::Interactive, &full)
                .map_err(|e| {
                    format!(
                        "interactive bytes: {e}; entry charge {ENTRY_CHARGE}; inventory {:?}",
                        f.port.accounting()
                    )
                })?;
        }
        for _ in 0..CRITICAL_RESERVED_SLOTS {
            f.port
                .submit(&origin, Priority::Critical, &full)
                .map_err(|e| {
                    format!(
                        "critical bytes: {e}; entry charge {ENTRY_CHARGE}; inventory {:?}",
                        f.port.accounting()
                    )
                })?;
        }
        assert!(
            f.port
                .accounting()
                .map_err(|e| e.to_string())?
                .charged_bytes
                <= MAX_OUTPUT_BYTES
        );
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        loop {
            match f.port.submit(&origin, Priority::Critical, &full) {
                Ok(_) => {}
                Err(ErrorCode::Busy) => break,
                Err(e) => return Err(e.to_string()),
            }
        }
        for _ in 0..INTERACTIVE_RESERVED_SLOTS {
            f.port
                .submit(&origin, Priority::Interactive, &full)
                .map_err(|e| format!("interactive after urgent flood: {e}; entry charge {ENTRY_CHARGE}; inventory {:?}", f.port.accounting()))?;
        }
        assert!(
            f.port
                .accounting()
                .map_err(|e| e.to_string())?
                .charged_bytes
                <= MAX_OUTPUT_BYTES
        );
        Ok(())
    }

    #[tokio::test]
    async fn urgent_burst_does_not_starve_intentional_feedback() -> Result<(), String> {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let interactive = f
            .port
            .submit(&origin, Priority::Interactive, "intentional")
            .map_err(|e| e.to_string())?;
        let mut urgent = Vec::new();
        for _ in 0..(MAX_CRITICAL_BURST + 1) {
            urgent.push(
                f.port
                    .submit(&origin, Priority::Critical, "urgent")
                    .map_err(|e| e.to_string())?,
            );
        }
        let last = urgent.pop().ok_or("urgent")?;
        urgent.push(interactive);
        urgent.push(last);
        for tag in urgent {
            let prepared = f.next().map_err(|e| e.to_string())?;
            assert_eq!(prepared.tag(), tag);
            let native = f
                .port
                .begin_native_call(&prepared)
                .map_err(|e| e.to_string())?;
            drop(native);
            assert_eq!(
                f.port.callback(tag, NativeEvent::Completed),
                Ok(CallbackDisposition::Current)
            );
        }
        assert_eq!(f.port.accounting().map_err(|e| e.to_string())?.entries, 0);
        Ok(())
    }

    #[test]
    fn selected_modal_shutdown_rejects_preexisting_health_ticket() -> Result<(), String> {
        let f = Fixture::new()?;
        let ticket = f.port.health_ticket().map_err(|e| e.to_string())?;
        let evidence = HealthEvidence::SelectedUsable {
            observed_at: Instant::now(),
        };
        // Deterministic ordering of the actual ledger and ingress cut:
        // a renewal captured before shutdown may arrive after retirement.
        f.sink.retire_on_shutdown();
        assert!(f.sink.is_closed());
        f.admission.emergency_stop();
        let retired = f.admission.output_state();
        assert_eq!(retired.availability, OutputAvailability::Unavailable);
        assert_eq!(
            f.port.report_health(ticket, evidence),
            Err(ErrorCode::Stale)
        );
        assert_eq!(f.admission.output_state(), retired);
        assert!(f.port.health_deadline().is_err());
        assert_eq!(f.port.accounting().map_err(|e| e.to_string())?.entries, 0);
        assert_eq!(f.port.route_ready(ticket.route), Ok(true));
        Ok(())
    }

    #[tokio::test]
    async fn health_probe_order_and_port_incarnation_are_fenced() -> Result<(), String> {
        let mut a = Fixture::new()?;
        let mut b = Fixture::new()?;
        let older = a.port.health_ticket().map_err(|e| e.to_string())?;
        let newer = a.port.health_ticket().map_err(|e| e.to_string())?;
        assert_eq!(
            b.port.report_health(newer, HealthEvidence::Unavailable),
            Err(ErrorCode::Stale)
        );
        a.port
            .report_health(
                newer,
                HealthEvidence::SelectedUsable {
                    observed_at: Instant::now(),
                },
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(
            a.port.report_health(older, HealthEvidence::Unavailable),
            Err(ErrorCode::Stale)
        );
        assert_eq!(
            a.port.report_health(newer, HealthEvidence::Unavailable),
            Err(ErrorCode::Stale)
        );
        let oa = a
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let ob = b
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let ta = a
            .port
            .submit(&oa, Priority::Interactive, "one")
            .map_err(|e| e.to_string())?;
        let tb = b
            .port
            .submit(&ob, Priority::Interactive, "two")
            .map_err(|e| e.to_string())?;
        assert_ne!(ta, tb);
        let prepared = b.next().map_err(|e| e.to_string())?;
        let native = b
            .port
            .begin_native_call(&prepared)
            .map_err(|e| e.to_string())?;
        assert_eq!(
            b.port.callback(ta, NativeEvent::Failed),
            Ok(CallbackDisposition::Stale)
        );
        assert_eq!(b.port.accounting().map_err(|e| e.to_string())?.entries, 1);
        drop(native);
        assert_eq!(
            b.port.callback(tb, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        Ok(())
    }

    #[tokio::test]
    async fn expired_health_renewal_revokes_old_native_epoch_without_timer_poll(
    ) -> Result<(), String> {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let tag = f
            .port
            .submit(&origin, Priority::Interactive, "old")
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        let native = f
            .port
            .begin_native_call(&prepared)
            .map_err(|e| e.to_string())?;
        // Force the prior lease to expire without relying on wall-clock sleep.
        {
            let mut ledger = f.port.ledger().map_err(|e| e.to_string())?;
            ledger.health.as_mut().ok_or("health")?.expires_at = Instant::now();
        }
        let ticket = f.port.health_ticket().map_err(|e| e.to_string())?;
        let state = f
            .port
            .report_health(
                ticket,
                HealthEvidence::SelectedUsable {
                    observed_at: Instant::now(),
                },
            )
            .map_err(|e| e.to_string())?;
        assert!(state.epoch > tag.epoch());
        assert_eq!(
            f.port.submit(&origin, Priority::Interactive, "old"),
            Err(ErrorCode::Stale)
        );
        drop(native);
        assert_eq!(
            f.port.callback(tag, NativeEvent::Cancelled),
            Ok(CallbackDisposition::StaleRetired)
        );
        assert_eq!(f.port.accounting().map_err(|e| e.to_string())?.entries, 0);
        Ok(())
    }

    #[tokio::test]
    async fn health_expiry_wakes_native_without_scheduler_lock() -> Result<(), String> {
        use std::sync::atomic::AtomicUsize;
        use std::task::Wake;
        struct Counter(AtomicUsize);
        impl Wake for Counter {
            fn wake(self: Arc<Self>) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let tag = f
            .port
            .submit(&origin, Priority::Interactive, "synthetic active")
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        let native = f
            .port
            .begin_native_call(&prepared)
            .map_err(|e| e.to_string())?;
        let control = f.port.control();
        let old_deadline = f.port.health_deadline().map_err(|e| e.to_string())?;
        // Renew before expiry; a timer for the earlier proof must not
        // revoke the selected route while the new proof remains current.
        std::thread::sleep(Duration::from_millis(40));
        f.ready()?;
        let renewed = f.port.health_deadline().map_err(|e| e.to_string())?;
        assert!(renewed > old_deadline);
        std::thread::sleep(old_deadline.saturating_duration_since(Instant::now()));
        // On a heavily loaded host the second lease may already expire;
        // the following actual expiration test remains authoritative.
        if Instant::now() < renewed {
            f.port.expire_health().map_err(|e| e.to_string())?;
            assert_eq!(control.epoch(), tag.epoch());
            assert!(!control.cancellation_requested(tag));
        }
        std::thread::sleep(renewed.saturating_duration_since(Instant::now()));
        let counter = Arc::new(Counter(AtomicUsize::new(0)));
        let waker = Waker::from(counter.clone());
        control.register_cancel_waker(&waker);
        {
            let held = f.port.ledger().map_err(|e| e.to_string())?;
            assert!(control.cancellation_requested(tag));
            f.port.expire_health().map_err(|e| e.to_string())?;
            assert!(control.epoch() > tag.epoch());
            assert_eq!(
                f.admission.output_state().availability,
                OutputAvailability::Unknown
            );
            assert_eq!(counter.0.load(Ordering::Relaxed), 1);
            assert_eq!(held.entries.len(), 1);
            assert!(held.charged > 0);
            f.port.expire_health().map_err(|e| e.to_string())?;
            assert_eq!(counter.0.load(Ordering::Relaxed), 1);
        }
        f.ready()?;
        assert!(control.cancellation_requested(tag));
        drop(native);
        assert_eq!(
            f.port.callback(tag, NativeEvent::Cancelled),
            Ok(CallbackDisposition::StaleRetired)
        );
        assert_eq!(
            f.port
                .accounting()
                .map_err(|e| e.to_string())?
                .charged_bytes,
            0
        );
        Ok(())
    }

    /// Portable boundary timing, not native/acoustic performance. Keep
    /// measurement assertions semantic; report measured distributions
    /// rather than making CI scheduler jitter a correctness failure.
    #[tokio::test]
    async fn synthetic_output_boundary_timing_and_terminal_inventory() -> Result<(), String> {
        const SAMPLES: usize = 1000;
        let mut capture_dispatch = Vec::with_capacity(SAMPLES);
        let mut selective = Vec::with_capacity(SAMPLES);
        let mut global = Vec::with_capacity(SAMPLES);
        let mut peak_entries = 0;
        let mut peak_charged = 0;
        for _ in 0..SAMPLES {
            let mut f = Fixture::new()?;
            let control = f.port.control();
            let started = Instant::now();
            let original = f
                .origin(SourceSequence::FIRST)
                .await
                .map_err(|e| e.to_string())?;
            let reading = f
                .port
                .submit_marked(
                    &original,
                    Priority::Reading,
                    "synthetic reading",
                    &[SpeechMark {
                        id: 1,
                        byte_offset: 0,
                    }],
                )
                .map_err(|e| e.to_string())?;
            let prepared = f.next().map_err(|e| e.to_string())?;
            let native = f
                .port
                .begin_native_call(&prepared)
                .map_err(|e| e.to_string())?;
            capture_dispatch.push(started.elapsed().as_nanos());
            assert_eq!(
                f.port.callback(reading, NativeEvent::Started),
                Ok(CallbackDisposition::Current)
            );
            let feedback = f
                .origin(SourceSequence::FIRST.checked_next().ok_or("sequence")?)
                .await
                .map_err(|e| e.to_string())?;
            let started = Instant::now();
            let alert = f
                .port
                .submit_interrupting_reading(&feedback, Priority::Critical, "synthetic alert")
                .map_err(|e| e.to_string())?;
            assert!(control.cancellation_requested(reading));
            selective.push(started.elapsed().as_nanos());
            let inventory = f.port.accounting().map_err(|e| e.to_string())?;
            peak_entries = peak_entries.max(inventory.entries);
            peak_charged = peak_charged.max(inventory.charged_bytes);
            assert_eq!(
                f.port.callback(reading, NativeEvent::Mark(1)),
                Ok(CallbackDisposition::Stale)
            );
            drop(native);
            assert_eq!(
                f.port.callback(reading, NativeEvent::Cancelled),
                Ok(CallbackDisposition::StaleRetired)
            );
            let prepared = f.next().map_err(|e| e.to_string())?;
            assert_eq!(prepared.tag(), alert);
            let native = f
                .port
                .begin_native_call(&prepared)
                .map_err(|e| e.to_string())?;
            {
                let held = f.port.ledger().map_err(|e| e.to_string())?;
                let started = Instant::now();
                control.interrupt().map_err(|e| e.to_string())?;
                assert!(control.cancellation_requested(alert));
                global.push(started.elapsed().as_nanos());
                assert_eq!(held.entries.len(), 1);
            }
            drop(native);
            assert_eq!(
                f.port.callback(alert, NativeEvent::Cancelled),
                Ok(CallbackDisposition::StaleRetired)
            );
            let end = f.port.accounting().map_err(|e| e.to_string())?;
            assert_eq!(end.committed, 2);
            assert_eq!(end.retired, end.committed);
            assert_eq!(end.charged_bytes, 0);
        }
        for (name, values) in [
            (
                "synthetic_capture_to_logical_native_attempt",
                &mut capture_dispatch,
            ),
            ("committed_selective_cut_to_cancel_check", &mut selective),
            ("global_stop_to_cancel_check_ledger_held", &mut global),
        ] {
            values.sort_unstable();
            let percentile = |p: usize| -> Result<u128, String> {
                values
                    .get((values.len() * p).div_ceil(100).saturating_sub(1))
                    .copied()
                    .ok_or("sample".into())
            };
            eprintln!(
                "W2_BOUNDARY {name} n={} p50_ns={} p95_ns={} p99_ns={} max_ns={}",
                values.len(),
                percentile(50)?,
                percentile(95)?,
                percentile(99)?,
                percentile(100)?
            );
        }
        eprintln!("W2_BOUNDARY peak_entries={peak_entries} peak_charged_bytes={peak_charged} committed={} retired={} stale_progress={} leaks=0", SAMPLES * 2, SAMPLES * 2, SAMPLES);
        Ok(())
    }

    // DOC-P01 portable boundary fixtures: C1 original document identity,
    // not a new W3 transfer model. Actual document transport is owned by W3.
    #[tokio::test]
    async fn document_revision_replacement_during_reservation_rejects_publication(
    ) -> Result<(), String> {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let old_generation = origin.identity().generation;
        let mut replacement = f.context;
        let revision = replacement.resolved.revision.as_mut().ok_or("revision")?;
        revision.revision = revision
            .revision
            .checked_next()
            .ok_or("revision exhausted")?;
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                barrier.wait();
                let result = f.sink.publish_live_contexts(old_generation, &[replacement]);
                barrier.wait();
                assert!(result.is_ok_and(|generation| generation > old_generation));
            });
            assert_eq!(
                f.port.submit_at_boundary(
                    &origin,
                    Priority::Interactive,
                    "retired revision",
                    || {
                        barrier.wait();
                        barrier.wait();
                    }
                ),
                Err(ErrorCode::Stale)
            );
        });
        assert_eq!(
            f.port.accounting().map_err(|e| e.to_string())?,
            Accounting::default()
        );
        assert_eq!(
            f.admission.output_state().availability,
            OutputAvailability::Unknown
        );
        Ok(())
    }

    #[tokio::test]
    async fn document_generation_replacement_revokes_prepared_and_active_output(
    ) -> Result<(), String> {
        for dispatched in [false, true] {
            let mut f = Fixture::new()?;
            let origin = f
                .origin(SourceSequence::FIRST)
                .await
                .map_err(|e| e.to_string())?;
            let old = f
                .port
                .submit(&origin, Priority::Reading, "old document")
                .map_err(|e| e.to_string())?;
            let prepared = f.next().map_err(|e| e.to_string())?;
            let native = if dispatched {
                let dispatch = f
                    .port
                    .begin_native_call(&prepared)
                    .map_err(|e| e.to_string())?;
                assert_eq!(
                    f.port.callback(old, NativeEvent::Started),
                    Ok(CallbackDisposition::Current)
                );
                Some(dispatch)
            } else {
                None
            };
            let old_generation = origin.identity().generation;
            f.context.resolved.scope.document = Some(
                f.context
                    .resolved
                    .scope
                    .document
                    .ok_or("document")?
                    .checked_next()
                    .ok_or("generation exhausted")?,
            );
            let generation = f
                .sink
                .publish_live_contexts(old_generation, &[f.context])
                .map_err(|e| e.to_string())?;
            assert!(generation > old_generation);
            assert!(f.port.control().epoch() > old.epoch());
            assert_eq!(
                f.admission.output_state().availability,
                OutputAvailability::Unknown
            );
            // Document readiness does not establish native output health.
            assert!(matches!(
                f.port.begin_observation(f.source, SourceSequence::FIRST),
                Err(ErrorCode::Stale)
            ));
            if dispatched {
                assert_eq!(
                    f.port.callback(old, NativeEvent::Mark(1)),
                    Ok(CallbackDisposition::Stale)
                );
            } else {
                assert!(matches!(
                    f.port.begin_native_call(&prepared),
                    Err(ErrorCode::CancelledBeforeDispatch)
                ));
            }
            drop(native);
            assert_eq!(
                f.port.callback(old, NativeEvent::Cancelled),
                Ok(CallbackDisposition::StaleRetired)
            );
            assert_eq!(
                f.port
                    .accounting()
                    .map_err(|e| e.to_string())?
                    .charged_bytes,
                0
            );

            f.ready()?;
            assert_eq!(
                f.port
                    .submit(&origin, Priority::Reading, "old document after recovery"),
                Err(ErrorCode::Stale)
            );
            let fresh = f
                .origin(SourceSequence::FIRST.checked_next().ok_or("sequence")?)
                .await
                .map_err(|e| e.to_string())?;
            let new = f
                .port
                .submit(&fresh, Priority::Interactive, "new document")
                .map_err(|e| e.to_string())?;
            assert_ne!(old, new);
            assert_eq!(
                f.port.callback(old, NativeEvent::Completed),
                Ok(CallbackDisposition::Stale)
            );
            assert_eq!(f.port.accounting().map_err(|e| e.to_string())?.entries, 1);
        }
        Ok(())
    }

    #[tokio::test]
    async fn direct_document_epoch_retirement_fences_prepared_payload_and_marks(
    ) -> Result<(), String> {
        use std::sync::atomic::AtomicUsize;
        use std::task::Wake;
        struct Counter(AtomicUsize);
        impl Wake for Counter {
            fn wake(self: Arc<Self>) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }
        for dispatched in [false, true] {
            let mut f = Fixture::new()?;
            let origin = f
                .origin(SourceSequence::FIRST)
                .await
                .map_err(|e| e.to_string())?;
            let tag = f
                .port
                .submit(&origin, Priority::Reading, "retired document")
                .map_err(|e| e.to_string())?;
            let prepared = f.next().map_err(|e| e.to_string())?;
            let native = if dispatched {
                let dispatch = f
                    .port
                    .begin_native_call(&prepared)
                    .map_err(|e| e.to_string())?;
                assert_eq!(
                    f.port.callback(tag, NativeEvent::Started),
                    Ok(CallbackDisposition::Current)
                );
                Some(dispatch)
            } else {
                None
            };
            let control = f.port.control();
            let counter = Arc::new(Counter(AtomicUsize::new(0)));
            let waker = Waker::from(counter.clone());
            control.register_cancel_waker(&waker);
            let document = f.sink.document_epoch();
            let held = f.port.ledger().map_err(|e| e.to_string())?;
            let next = document
                .retire_if_current(tag.document_epoch())
                .map_err(|e| e.to_string())?;
            assert_eq!(counter.0.load(Ordering::Relaxed), 1);
            assert_eq!(control.cancellation_requested(tag), dispatched);
            assert_eq!(
                document.retire_if_current(tag.document_epoch()),
                Err(ErrorCode::Stale)
            );
            assert_eq!(document.current(), next);
            assert_eq!(counter.0.load(Ordering::Relaxed), 1);
            drop(held);
            assert_eq!(
                f.port.submit(&origin, Priority::Interactive, "old"),
                Err(ErrorCode::Stale)
            );
            if dispatched {
                assert_eq!(
                    f.port.callback(tag, NativeEvent::Mark(1)),
                    Ok(CallbackDisposition::Stale)
                );
            } else {
                assert!(matches!(
                    f.port.begin_native_call(&prepared),
                    Err(ErrorCode::CancelledBeforeDispatch)
                ));
            }
            drop(native);
            assert_eq!(
                f.port.callback(tag, NativeEvent::Cancelled),
                Ok(CallbackDisposition::StaleRetired)
            );
            assert_eq!(
                f.port
                    .accounting()
                    .map_err(|e| e.to_string())?
                    .charged_bytes,
                0
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn progress_requires_exact_manifest_and_original_authority() -> Result<(), String> {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let text = "א😀b";
        let marks = [
            SpeechMark {
                id: 7,
                byte_offset: 0,
            },
            SpeechMark {
                id: 9,
                byte_offset: 2,
            },
            SpeechMark {
                id: 12,
                byte_offset: 6,
            },
        ];
        for invalid in [
            SpeechMark {
                id: 0,
                byte_offset: 0,
            },
            SpeechMark {
                id: 1,
                byte_offset: 1,
            },
            SpeechMark {
                id: 1,
                byte_offset: 3,
            },
            SpeechMark {
                id: 1,
                byte_offset: text.len(),
            },
        ] {
            assert_eq!(
                f.port
                    .submit_marked(&origin, Priority::Reading, text, &[invalid]),
                Err(ErrorCode::InvalidBudget)
            );
        }
        assert_eq!(
            f.port.submit_marked(
                &origin,
                Priority::Reading,
                text,
                &[
                    SpeechMark {
                        id: 9,
                        byte_offset: 2
                    },
                    SpeechMark {
                        id: 7,
                        byte_offset: 0
                    }
                ]
            ),
            Err(ErrorCode::InvalidBudget)
        );
        assert_eq!(
            f.port.submit_marked(
                &origin,
                Priority::Reading,
                text,
                &[
                    SpeechMark {
                        id: 7,
                        byte_offset: 0
                    },
                    SpeechMark {
                        id: 7,
                        byte_offset: 0
                    }
                ]
            ),
            Err(ErrorCode::InvalidBudget)
        );
        let tag = f
            .port
            .submit_marked(&origin, Priority::Reading, text, &marks)
            .map_err(|e| e.to_string())?;
        assert_eq!(
            f.port
                .accounting()
                .map_err(|e| e.to_string())?
                .charged_bytes,
            ENTRY_CHARGE + text.len() + std::mem::size_of_val(&marks)
        );
        let prepared = f.next().map_err(|e| e.to_string())?;
        let native = f
            .port
            .begin_native_call(&prepared)
            .map_err(|e| e.to_string())?;
        assert_eq!(native.marks(), &marks);
        assert_eq!(
            f.port.callback(tag, NativeEvent::Mark(7)),
            Ok(CallbackDisposition::InvalidOrder)
        );
        assert_eq!(
            f.port.callback(tag, NativeEvent::Started),
            Ok(CallbackDisposition::Current)
        );
        assert_eq!(
            f.port.callback(tag, NativeEvent::Mark(8)),
            Ok(CallbackDisposition::InvalidOrder)
        );
        assert_eq!(
            f.port.callback(tag, NativeEvent::Mark(7)),
            Ok(CallbackDisposition::Current)
        );
        assert_eq!(
            f.port.callback(tag, NativeEvent::Mark(7)),
            Ok(CallbackDisposition::InvalidOrder)
        );
        assert_eq!(
            f.port.callback(tag, NativeEvent::Paused),
            Ok(CallbackDisposition::Current)
        );
        assert_eq!(
            f.port.callback(tag, NativeEvent::Mark(9)),
            Ok(CallbackDisposition::InvalidOrder)
        );
        assert_eq!(
            f.port.callback(tag, NativeEvent::Resumed),
            Ok(CallbackDisposition::Current)
        );
        assert_eq!(
            f.port.callback(tag, NativeEvent::Mark(9)),
            Ok(CallbackDisposition::Current)
        );
        f.sink.document_epoch().advance();
        assert_eq!(
            f.port.callback(tag, NativeEvent::Mark(12)),
            Ok(CallbackDisposition::Stale)
        );
        drop(native);
        assert_eq!(
            f.port.callback(tag, NativeEvent::Cancelled),
            Ok(CallbackDisposition::StaleRetired)
        );
        assert_eq!(
            f.port
                .accounting()
                .map_err(|e| e.to_string())?
                .charged_bytes,
            0
        );
        Ok(())
    }

    #[tokio::test]
    async fn render_reservation_allows_urgent_dispatch_and_retains_charge_until_worker_returns(
    ) -> Result<(), String> {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let port = &f.port;
        let policy = AdmissionPolicy {
            native_plan: Some(NativeSpeechPlan {
                pitch: 0,
                manager_revision: 1,
            }),
            render_scratch: 64 * 512 + 8192,
            ..AdmissionPolicy::default()
        };
        let charge = ENTRY_CHARGE + 512 + policy.render_scratch;
        let (entered_tx, entered_rx) = std::sync::mpsc::sync_channel(0);
        let (resume_tx, resume_rx) = std::sync::mpsc::sync_channel(0);
        std::thread::scope(|scope| -> Result<(), String> {
            let worker_origin = &origin;
            let worker = scope.spawn(move || {
                port.submit_payload_at_boundary(
                    worker_origin,
                    Priority::Reading,
                    512,
                    &[],
                    policy,
                    || {
                        entered_tx.send(()).map_err(|_| ErrorCode::Fault)?;
                        resume_rx
                            .recv_timeout(Duration::from_secs(5))
                            .map_err(|_| ErrorCode::Fault)?;
                        Ok("old rendered speech".into())
                    },
                    || {},
                )
            });
            entered_rx
                .recv_timeout(Duration::from_secs(5))
                .map_err(|e| e.to_string())?;
            let held = port.accounting().map_err(|e| e.to_string())?;
            assert_eq!(
                (
                    held.rendering,
                    held.entries,
                    held.charged_bytes,
                    held.committed
                ),
                (1, 1, charge, 0)
            );
            assert!(port.take_dispatch().map_err(|e| e.to_string())?.is_none());
            assert_eq!(
                port.submit_payload_at_boundary(
                    &origin,
                    Priority::Background,
                    512,
                    &[],
                    policy,
                    || Err(ErrorCode::Fault),
                    || {}
                ),
                Err(ErrorCode::Busy)
            );
            let preparation = NativePreparation {
                profile: NativePronunciation {
                    form: SpeechForm::Running,
                    route: origin.route,
                    manager_revision: 1,
                    level: okur_core::settings::Punctuation::All,
                    processing: okur_core::settings::TextProcessing::default(),
                    pitch: 0,
                },
                dictionary: &[],
                stage_limit: 128,
            };
            // Actual bounded renderer, not an already rendered alert.
            let feedback = port
                .submit_pronounced(
                    &origin,
                    Priority::Interactive,
                    "intentional!",
                    &[],
                    preparation,
                )
                .map_err(|e| e.to_string())?;
            let alert = port
                .submit_pronounced(
                    &origin,
                    Priority::Critical,
                    "urgent alert!",
                    &[],
                    preparation,
                )
                .map_err(|e| e.to_string())?;
            let ready = port
                .take_dispatch()
                .map_err(|e| e.to_string())?
                .ok_or("urgent dispatch")?;
            assert_eq!(ready.tag(), alert);
            let mut native = port.begin_native_call(&ready).map_err(|e| e.to_string())?;
            let mut called = false;
            native
                .invoke_prepared(port, origin.route, 1, |text, mark, pitch| {
                    called = true;
                    assert_eq!(
                        text,
                        okur_core::pronounce::spoken_in(
                            "urgent alert!",
                            preparation.profile.level,
                            preparation.profile.processing,
                            &[]
                        )
                    );
                    assert_eq!((mark, pitch), (None, 0));
                    Ok(())
                })
                .map_err(|e| e.to_string())?;
            assert!(called);
            drop(native);
            assert_eq!(
                port.callback(alert, NativeEvent::Completed),
                Ok(CallbackDisposition::Current)
            );
            let ready = port
                .take_dispatch()
                .map_err(|e| e.to_string())?
                .ok_or("interactive dispatch")?;
            assert_eq!(ready.tag(), feedback);
            let mut native = port.begin_native_call(&ready).map_err(|e| e.to_string())?;
            native
                .invoke_prepared(port, origin.route, 1, |_, _, _| Ok(()))
                .map_err(|e| e.to_string())?;
            drop(native);
            assert_eq!(
                port.callback(feedback, NativeEvent::Completed),
                Ok(CallbackDisposition::Current)
            );
            // Stopping does not reclaim still-owned renderer scratch.
            port.control().interrupt().map_err(|e| e.to_string())?;
            assert_eq!(
                port.accounting().map_err(|e| e.to_string())?.charged_bytes,
                charge
            );
            resume_tx.send(()).map_err(|e| e.to_string())?;
            assert_eq!(worker.join().map_err(|_| "worker")?, Err(ErrorCode::Stale));
            Ok(())
        })?;
        let final_state = port.accounting().map_err(|e| e.to_string())?;
        assert_eq!(
            (
                final_state.rendering,
                final_state.entries,
                final_state.charged_bytes,
                final_state.committed
            ),
            (0, 0, 0, 2)
        );
        Ok(())
    }

    #[tokio::test]
    async fn playback_control_waits_for_exact_native_observation_and_never_retries_unknown(
    ) -> Result<(), String> {
        let mut f = Fixture::new()?;
        let original = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let port = &f.port;
        let profile = NativePronunciation {
            form: SpeechForm::Running,
            route: original.route,
            manager_revision: 1,
            level: okur_core::settings::Punctuation::All,
            processing: okur_core::settings::TextProcessing::default(),
            pitch: 0,
        };
        let preparation = NativePreparation {
            profile,
            dictionary: &[],
            stage_limit: 128,
        };
        let tag = port
            .submit_pronounced(
                &original,
                Priority::Interactive,
                "pause fixture",
                &[],
                preparation,
            )
            .map_err(|e| e.to_string())?;
        let ready = f.next().map_err(|e| e.to_string())?;
        let mut native = port.begin_native_call(&ready).map_err(|e| e.to_string())?;
        let mut calls = 0;
        assert_eq!(
            native.invoke_playback_control(port, profile.route, 1, true, || {
                calls += 1;
                Ok(())
            }),
            Err(ErrorCode::Stale)
        );
        native
            .invoke_prepared(port, profile.route, 1, |_, _, _| Ok(()))
            .map_err(|e| e.to_string())?;
        assert_eq!(
            native.invoke_playback_control(port, profile.route, 1, true, || {
                calls += 1;
                Ok(())
            }),
            Err(ErrorCode::Unsupported)
        );
        let mut started = native
            .retain_progress(NativeProgress::Started)
            .map_err(|e| e.to_string())?;
        assert_eq!(started.acknowledge(port), Ok(CallbackDisposition::Current));
        assert_eq!(
            port.callback(tag, NativeEvent::Paused),
            Ok(CallbackDisposition::InvalidOrder)
        );
        assert_eq!(
            native.invoke_playback_control(port, profile.route, 2, true, || {
                calls += 1;
                Ok(())
            }),
            Err(ErrorCode::Stale)
        );
        {
            let held = port.ledger().map_err(|e| e.to_string())?;
            assert_eq!(
                native.invoke_playback_control(port, profile.route, 1, true, || {
                    calls += 1;
                    Ok(())
                }),
                Err(ErrorCode::Busy)
            );
            assert_eq!(calls, 0);
            drop(held);
        }
        assert_eq!(
            native.invoke_playback_control(port, profile.route, 1, true, || {
                calls += 1;
                Ok(())
            }),
            Ok(())
        );
        assert_eq!(
            native.invoke_playback_control(port, profile.route, 1, true, || {
                calls += 1;
                Ok(())
            }),
            Err(ErrorCode::Busy)
        );
        assert_eq!(
            native.invoke_playback_control(port, profile.route, 1, false, || {
                calls += 1;
                Ok(())
            }),
            Err(ErrorCode::Busy)
        );
        assert_eq!(calls, 1);
        let mut paused = native
            .retain_progress(NativeProgress::Paused)
            .map_err(|e| e.to_string())?;
        assert_eq!(paused.acknowledge(port), Ok(CallbackDisposition::Current));
        assert_eq!(
            native.invoke_playback_control(port, profile.route, 1, false, || {
                calls += 1;
                Ok(())
            }),
            Ok(())
        );
        let mut resumed = native
            .retain_progress(NativeProgress::Resumed)
            .map_err(|e| e.to_string())?;
        assert_eq!(resumed.acknowledge(port), Ok(CallbackDisposition::Current));
        assert_eq!(
            native.invoke_playback_control(port, profile.route, 1, true, || {
                calls += 1;
                Err(crate::synthesizer::TtsError::SynthesisFailed(
                    "unknown pause".into(),
                ))
            }),
            Err(ErrorCode::OutcomeUnknown)
        );
        assert!(port.control().cancellation_requested(tag));
        assert_eq!(
            native.invoke_playback_control(port, profile.route, 1, true, || {
                calls += 1;
                Ok(())
            }),
            Err(ErrorCode::Busy)
        );
        assert_eq!(calls, 3);
        assert_eq!(
            native.invoke_cancel(port, profile.route, 1, || Ok(())),
            Ok(())
        );
        let mut terminal = native.release(NativeTerminal::Unknown);
        assert_eq!(
            terminal.acknowledge(port),
            Ok(CallbackDisposition::StaleRetired)
        );
        assert_eq!(
            port.accounting().map_err(|e| e.to_string())?.charged_bytes,
            0
        );
        Ok(())
    }

    #[tokio::test]
    async fn native_backing_reservation_exact_drain_and_priority_capacity() -> Result<(), String> {
        use crate::synthesizer::NativeOperationIdentity;
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let port = &f.port;
        let map = |e: ErrorCode| e.to_string();
        let preparation = NativePreparation {
            profile: NativePronunciation {
                form: SpeechForm::Running,
                route: origin.route,
                manager_revision: 1,
                pitch: 0,
                level: okur_core::settings::Punctuation::All,
                processing: okur_core::settings::TextProcessing::default(),
            },
            dictionary: &[],
            stage_limit: 128,
        };
        let tag = port
            .submit_pronounced(
                &origin,
                Priority::Background,
                "original backing",
                &[],
                preparation,
            )
            .map_err(map)?;
        let ready = port.take_dispatch().map_err(map)?.ok_or("dispatch")?;
        let mut native = port.begin_native_call(&ready).map_err(map)?;
        let base = port.accounting().map_err(map)?;
        assert_eq!(base.native_backing_bytes, 0);
        assert!(matches!(
            native.reserve_backing(port, origin.route, 2, 100),
            Err(ErrorCode::Stale)
        ));
        assert!(matches!(
            native.reserve_backing(port, origin.route, 1, MAX_OUTPUT_BYTES),
            Err(ErrorCode::InvalidBudget)
        ));
        {
            let _held = port.ledger().map_err(map)?;
            assert!(matches!(
                native.reserve_backing(port, origin.route, 1, 100),
                Err(ErrorCode::Busy)
            ));
        }
        assert_eq!(port.accounting().map_err(map)?, base);
        // Test-only capacities chosen from the existing logical ceiling,
        // not proposed production platform allowances.
        let bytes = Ledger::class_ceiling(Priority::Background) - base.charged_bytes;
        let mut backing = native
            .reserve_backing(port, origin.route, 1, bytes)
            .map_err(map)?;
        let identity = backing.identity();
        assert_eq!(identity.tag(), tag);
        assert_eq!(backing.reserved_bytes(), bytes);
        assert!(matches!(
            native.reserve_backing(port, origin.route, 1, 1),
            Err(ErrorCode::Stale)
        ));
        let charged = port.accounting().map_err(map)?;
        assert_eq!(charged.native_backing_bytes, bytes);
        assert_eq!(charged.charged_bytes, base.charged_bytes + bytes);
        assert_eq!(charged.entries, base.entries);
        assert!(matches!(
            port.submit(&origin, Priority::Background, "extra"),
            Err(ErrorCode::Busy)
        ));
        port.submit(&origin, Priority::Critical, "urgent")
            .map_err(map)?;
        port.submit(&origin, Priority::Interactive, "interactive")
            .map_err(map)?;
        assert!(port.accounting().map_err(map)?.charged_bytes <= MAX_OUTPUT_BYTES);
        native
            .invoke_prepared(port, origin.route, 1, |_, _, _| Ok(()))
            .map_err(map)?;
        let mut receipt = native.release(NativeTerminal::Completed);
        assert_eq!(receipt.acknowledge(port), Err(ErrorCode::Busy));
        assert_eq!(port.original_tag_pending(tag), Ok(true));
        assert!(port.take_dispatch().map_err(map)?.is_none());
        assert_eq!(
            backing.release_after_drain(NativeOperationIdentity::new(tag, 2)),
            Err(ErrorCode::Stale)
        );
        {
            let _held = port.ledger().map_err(map)?;
            assert_eq!(backing.release_after_drain(identity), Err(ErrorCode::Busy));
        }
        assert_eq!(port.accounting().map_err(map)?.native_backing_bytes, bytes);
        port.control().interrupt().map_err(map)?;
        assert_eq!(port.accounting().map_err(map)?.native_backing_bytes, bytes);
        assert_eq!(receipt.acknowledge(port), Err(ErrorCode::Busy));
        assert_eq!(port.original_tag_pending(tag), Ok(true));
        backing.release_after_drain(identity).map_err(map)?;
        assert_eq!(backing.release_after_drain(identity), Err(ErrorCode::Stale));
        assert_eq!(port.accounting().map_err(map)?.native_backing_bytes, 0);
        assert_eq!(port.original_tag_pending(tag), Ok(true));
        assert_eq!(
            receipt.acknowledge(port),
            Ok(CallbackDisposition::StaleRetired)
        );
        assert_eq!(port.original_tag_pending(tag), Ok(false));
        assert_eq!(port.accounting().map_err(map)?.charged_bytes, 0);
        Ok(())
    }

    #[tokio::test]
    async fn native_backing_unused_release_and_abandonment_fail_closed() -> Result<(), String> {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let port = &f.port;
        let map = |e: ErrorCode| e.to_string();
        let preparation = NativePreparation {
            profile: NativePronunciation {
                form: SpeechForm::Running,
                route: origin.route,
                manager_revision: 1,
                pitch: 0,
                level: okur_core::settings::Punctuation::All,
                processing: okur_core::settings::TextProcessing::default(),
            },
            dictionary: &[],
            stage_limit: 128,
        };
        for abandoned in [false, true] {
            port.submit_pronounced(&origin, Priority::Interactive, "backing", &[], preparation)
                .map_err(map)?;
            let ready = port.take_dispatch().map_err(map)?.ok_or("dispatch")?;
            let mut native = port.begin_native_call(&ready).map_err(map)?;
            let mut backing = native
                .reserve_backing(port, origin.route, 1, 512)
                .map_err(map)?;
            if !abandoned {
                backing
                    .release_after_drain(backing.identity())
                    .map_err(map)?;
                assert_eq!(
                    native.invoke_prepared(port, origin.route, 1, |_, _, _| Ok(())),
                    Err(ErrorCode::CancelledBeforeDispatch)
                );
                let mut terminal = native.release(NativeTerminal::Cancelled);
                assert_eq!(terminal.acknowledge(port), Ok(CallbackDisposition::Current));
                assert_eq!(port.accounting().map_err(map)?.charged_bytes, 0);
            } else {
                drop(backing);
                let mut terminal = native.release(NativeTerminal::Cancelled);
                assert_eq!(terminal.acknowledge(port), Err(ErrorCode::Busy));
                assert_eq!(port.accounting().map_err(map)?.native_backing_bytes, 512);
                assert!(port.take_dispatch().map_err(map)?.is_none());
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn backing_drain_after_partial_construction_route_loss_and_replacement(
    ) -> Result<(), String> {
        use crate::synthesizer::{NativeOperationIdentity, TtsError};
        let map = |e: ErrorCode| e.to_string();
        for invoked in [false, true] {
            let mut f = Fixture::new()?;
            let origin = f.origin(SourceSequence::FIRST).await.map_err(map)?;
            let port = &f.port;
            let profile = NativePronunciation {
                form: SpeechForm::Running,
                route: origin.route,
                manager_revision: 1,
                pitch: 0,
                level: okur_core::settings::Punctuation::All,
                processing: okur_core::settings::TextProcessing::default(),
            };
            let preparation = NativePreparation {
                profile,
                dictionary: &[],
                stage_limit: 128,
            };
            let tag = port
                .submit_pronounced(&origin, Priority::Interactive, "backing", &[], preparation)
                .map_err(map)?;
            let ready = port.take_dispatch().map_err(map)?.ok_or("dispatch")?;
            let mut native = port.begin_native_call(&ready).map_err(map)?;
            let mut backing = native
                .reserve_backing(port, origin.route, 1, 512)
                .map_err(map)?;
            let identity = backing.identity();
            // Controlled explicit adapter allocation, not opaque OS capacity.
            let retained = Arc::new(vec![0u8; 512]);
            let weak = Arc::downgrade(&retained);
            let delayed = retained.clone();
            if invoked {
                assert_eq!(
                    native.invoke_prepared(port, origin.route, 1, |_, _, _| {
                        Err(TtsError::SynthesisFailed(
                            "controlled partial construction".into(),
                        ))
                    }),
                    Err(ErrorCode::OutcomeUnknown)
                );
            }
            assert_eq!(native.manager_invocation_committed(), invoked);
            assert_eq!(
                port.accounting().map_err(map)?.attempted,
                u64::from(invoked)
            );
            let next = Route {
                backend_revision: origin.route.backend_revision + 1,
                settings_revision: origin.route.settings_revision,
            };
            port.replace_route(next).map_err(map)?;
            assert_eq!(port.route_ready(next), Ok(false));
            let mut terminal = native.release(if invoked {
                NativeTerminal::Unknown
            } else {
                NativeTerminal::Cancelled
            });
            drop(retained);
            assert!(weak.upgrade().is_some());
            assert_eq!(terminal.acknowledge(port), Err(ErrorCode::Busy));
            assert_eq!(port.accounting().map_err(map)?.native_backing_bytes, 512);
            assert_eq!(
                backing.release_after_drain(NativeOperationIdentity::new(tag, 2)),
                Err(ErrorCode::Stale)
            );
            // Replacement cannot reconfigure while a delayed owner remains.
            assert!(matches!(port.health_ticket(), Err(ErrorCode::Busy)));
            drop(delayed);
            assert!(weak.upgrade().is_none());
            backing.release_after_drain(identity).map_err(map)?;
            assert_eq!(port.route_ready(next), Ok(false));
            assert_eq!(
                terminal.acknowledge(port),
                Ok(CallbackDisposition::StaleRetired)
            );
            assert_eq!(port.route_ready(next), Ok(true));
            let end = port.accounting().map_err(map)?;
            assert_eq!(end.charged_bytes, 0);
            assert_eq!(end.unknown, u64::from(invoked));
            assert_eq!(end.cancelled_before_dispatch, u64::from(!invoked));
            let probe = port.health_ticket().map_err(map)?;
            port.report_health(
                probe,
                HealthEvidence::SelectedUsable {
                    observed_at: Instant::now(),
                },
            )
            .map_err(map)?;
            let fresh = f
                .origin(SourceSequence::FIRST.checked_next().ok_or("sequence")?)
                .await
                .map_err(map)?;
            let new_tag = f
                .port
                .submit_pronounced(
                    &fresh,
                    Priority::Interactive,
                    "replacement",
                    &[],
                    NativePreparation {
                        profile: NativePronunciation {
                            form: SpeechForm::Running,
                            route: next,
                            manager_revision: 2,
                            ..profile
                        },
                        ..preparation
                    },
                )
                .map_err(map)?;
            let ready = f
                .port
                .take_dispatch()
                .map_err(map)?
                .ok_or("replacement dispatch")?;
            let mut replacement = f.port.begin_native_call(&ready).map_err(map)?;
            let mut replacement_backing = replacement
                .reserve_backing(&f.port, next, 2, 256)
                .map_err(map)?;
            assert_eq!(backing.release_after_drain(identity), Err(ErrorCode::Stale));
            assert_eq!(
                f.port.callback(tag, NativeEvent::Completed),
                Ok(CallbackDisposition::Stale)
            );
            assert_eq!(f.port.accounting().map_err(map)?.native_backing_bytes, 256);
            replacement
                .invoke_prepared(&f.port, next, 2, |_, _, _| Ok(()))
                .map_err(map)?;
            assert_eq!(replacement.tag(), new_tag);
            replacement_backing
                .release_after_drain(replacement_backing.identity())
                .map_err(map)?;
            let mut receipt = replacement.release(NativeTerminal::Completed);
            assert_eq!(
                receipt.acknowledge(&f.port),
                Ok(CallbackDisposition::Current)
            );
            assert_eq!(f.port.accounting().map_err(map)?.charged_bytes, 0);
        }
        Ok(())
    }

    #[tokio::test]
    async fn explicit_presentation_forms_match_legacy_text_and_pitch() -> Result<(), String> {
        use crate::speech::{SilentSynthesizers, TtsManager};
        use crate::synthesizer::{NativeOperationIdentity, TtsEngine, TtsError, VoiceInfo};
        use okur_core::settings::{NumberProcessing, Punctuation, Synthesizer, TextProcessing};
        type Captured = Arc<Mutex<Option<(NativeOperationIdentity, String, i32)>>>;
        struct Engine(Captured);
        impl TtsEngine for Engine {
            fn name(&self) -> &str {
                "presentation fixture"
            }
            fn speak(&mut self, _: &str, _: bool) -> Result<(), TtsError> {
                Err(TtsError::Unsupported("tagged only".into()))
            }
            fn speak_tagged(
                &mut self,
                identity: NativeOperationIdentity,
                text: &str,
                mark: Option<u64>,
                pitch: i32,
            ) -> Result<(), TtsError> {
                assert_eq!(mark, None);
                *self
                    .0
                    .lock()
                    .map_err(|_| TtsError::InitFailed("fixture".into()))? =
                    Some((identity, text.to_owned(), pitch));
                Ok(())
            }
            fn stop(&mut self) -> Result<(), TtsError> {
                Ok(())
            }
            fn pause(&mut self) -> Result<(), TtsError> {
                Ok(())
            }
            fn resume(&mut self) -> Result<(), TtsError> {
                Ok(())
            }
            fn set_rate(&mut self, _: i32) -> Result<(), TtsError> {
                Ok(())
            }
            fn get_rate(&self) -> i32 {
                0
            }
            fn set_volume(&mut self, _: u16) -> Result<(), TtsError> {
                Ok(())
            }
            fn get_volume(&self) -> u16 {
                100
            }
            fn is_speaking(&self) -> bool {
                false
            }
            fn get_voices(&self) -> Vec<VoiceInfo> {
                Vec::new()
            }
            fn set_voice(&mut self, _: &str) -> Result<(), TtsError> {
                Ok(())
            }
            fn wait_until_done(&mut self, _: u32) -> Result<(), TtsError> {
                Ok(())
            }
        }
        let captured: Captured = Arc::default();
        let mut manager = TtsManager::with_engine(
            Arc::new(SilentSynthesizers),
            Box::new(Engine(captured.clone())),
            Synthesizer::Auto,
        );
        manager.pitch = 2;
        manager.indicate_caps = true;
        manager.punctuation = Punctuation::Most;
        manager.text = TextProcessing {
            numbers: NumberProcessing::ByJaws,
            ..TextProcessing::default()
        };
        let dictionary = [okur_core::dictionary::DictionaryEntry::new(
            "café noir",
            "coffee",
        )];
        okur_core::speech::SpeechOutput::set_dictionary(&mut manager, &dictionary);
        let map = |e: ErrorCode| e.to_string();
        let mut f = Fixture::new()?;
        f.port.set_history_enabled(true).map_err(map)?;
        let mut sequence = SourceSequence::FIRST;
        for (form, text) in [
            (SpeechForm::Running, "café noir שלום 42 2.5 $1,250.50 2nd"),
            (SpeechForm::Symbols, "café noir, 2.5 MB"),
            (SpeechForm::Character, "İ"),
            (SpeechForm::Character, "😀"),
            (SpeechForm::Character, " "),
            (SpeechForm::Phonetic, "J"),
            (SpeechForm::Phonetic, "x"),
        ] {
            let original = f.origin(sequence).await.map_err(map)?;
            sequence = sequence.checked_next().ok_or("sequence")?;
            let expected = match form {
                SpeechForm::Running => okur_core::pronounce::spoken_in(
                    text,
                    manager.punctuation,
                    manager.text,
                    &dictionary,
                ),
                SpeechForm::Symbols => {
                    okur_core::pronounce::spoken_symbols_in(text, manager.text, &dictionary)
                }
                SpeechForm::Character => okur_core::pronounce::character(text),
                SpeechForm::Phonetic => okur_core::pronounce::phonetic(text),
            };
            let pitch = manager.pitch
                + if matches!(form, SpeechForm::Character | SpeechForm::Phonetic) {
                    okur_core::pronounce::character_pitch(text, true)
                } else {
                    0
                };
            let tag = manager
                .prepare_fenced_presentation(
                    &f.port,
                    original.route,
                    &original,
                    Priority::Interactive,
                    text,
                    form,
                    512,
                )
                .map_err(map)?
                .run()
                .map_err(map)?;
            let ready = f.next().map_err(map)?;
            let mut dispatch = f.port.begin_native_call(&ready).map_err(map)?;
            manager
                .invoke_fenced_speech(&f.port, original.route, &mut dispatch)
                .map_err(map)?;
            let (identity, actual, actual_pitch) = captured
                .lock()
                .map_err(|_| "fixture")?
                .take()
                .ok_or("invocation")?;
            assert_eq!(identity.tag(), tag);
            assert_eq!((actual, actual_pitch), (expected, pitch));
            let mut receipt = dispatch.release(NativeTerminal::Completed);
            assert_eq!(
                receipt.acknowledge(&f.port),
                Ok(CallbackDisposition::Current)
            );
            assert_eq!(f.port.accounting().map_err(map)?.charged_bytes, 0);
        }
        assert!(f.port.history_summaries().map_err(map)?.is_empty());
        // Explicit voice selection retires the original manager
        // generation, even when the new voice has a different language.
        // This does not assert automatic per-span language detection.
        let original = f.origin(sequence).await.map_err(map)?;
        let job = manager
            .prepare_fenced_presentation(
                &f.port,
                original.route,
                &original,
                Priority::Interactive,
                "Ada",
                SpeechForm::Character,
                128,
            )
            .map_err(map)?;
        manager
            .set_voice("fixture-second-voice")
            .map_err(|e| e.to_string())?;
        assert_eq!(job.run(), Err(ErrorCode::Stale));
        assert_eq!(f.port.accounting().map_err(map)?.charged_bytes, 0);
        assert!(f.port.take_dispatch().map_err(map)?.is_none());
        Ok(())
    }

    #[tokio::test]
    async fn native_ready_handover_does_not_certify_terminal_effect() -> Result<(), String> {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let port = &f.port;
        let map = |e: ErrorCode| e.to_string();
        let preparation = NativePreparation {
            profile: NativePronunciation {
                form: SpeechForm::Running,
                route: origin.route,
                manager_revision: 1,
                pitch: 0,
                level: okur_core::settings::Punctuation::All,
                processing: okur_core::settings::TextProcessing::default(),
            },
            dictionary: &[],
            stage_limit: 128,
        };
        let tag = port
            .submit_pronounced(
                &origin,
                Priority::Interactive,
                "unused payload",
                &[],
                preparation,
            )
            .map_err(map)?;
        let ready = port.take_dispatch().map_err(map)?.ok_or("dispatch")?;
        let native = port.begin_native_call(&ready).map_err(map)?;
        assert_eq!(
            port.callback(tag, NativeEvent::Started),
            Ok(CallbackDisposition::InvalidOrder)
        );
        let retained = port.accounting().map_err(map)?;
        assert!(retained.charged_bytes > 0);
        assert_eq!(retained.attempted, 0);
        assert!(!native.manager_invocation_committed());
        // Actual owner returns the unused payload without native work.
        // Premature terminal reports cannot drain or revoke the route.
        drop(native);
        let state = f.admission.output_state();
        for event in [
            NativeEvent::Completed,
            NativeEvent::Failed,
            NativeEvent::Unknown,
        ] {
            assert_eq!(
                port.callback(tag, event),
                Ok(CallbackDisposition::InvalidOrder)
            );
            assert_eq!(port.accounting().map_err(map)?, retained);
            assert_eq!(f.admission.output_state(), state);
        }
        assert_eq!(
            port.callback(tag, NativeEvent::Cancelled),
            Ok(CallbackDisposition::Current)
        );
        let cancelled = port.accounting().map_err(map)?;
        assert_eq!(cancelled.charged_bytes, 0);
        assert_eq!(cancelled.attempted, 0);
        assert_eq!(cancelled.cancelled_before_dispatch, 1);
        assert_eq!(cancelled.interrupted, 0);
        let tag = port
            .submit_pronounced(
                &origin,
                Priority::Interactive,
                "invoked payload",
                &[],
                preparation,
            )
            .map_err(map)?;
        let ready = port.take_dispatch().map_err(map)?.ok_or("dispatch")?;
        let mut native = port.begin_native_call(&ready).map_err(map)?;
        native
            .invoke_prepared(port, origin.route, 1, |_, _, _| Ok(()))
            .map_err(map)?;
        assert!(native.manager_invocation_committed());
        assert_eq!(port.accounting().map_err(map)?.attempted, 1);
        let mut receipt = native.release(NativeTerminal::Completed);
        assert_eq!(receipt.tag(), tag);
        assert_eq!(receipt.acknowledge(port), Ok(CallbackDisposition::Current));
        assert_eq!(port.accounting().map_err(map)?.completed, 1);
        assert_eq!(port.accounting().map_err(map)?.charged_bytes, 0);
        Ok(())
    }

    #[tokio::test]
    async fn retained_native_progress_prevents_terminal_overtaking_and_rejects_loss(
    ) -> Result<(), String> {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let other = Fixture::new()?;
        let port = &f.port;
        let profile = NativePronunciation {
            form: SpeechForm::Running,
            route: origin.route,
            manager_revision: 1,
            level: okur_core::settings::Punctuation::All,
            processing: okur_core::settings::TextProcessing::default(),
            pitch: 0,
        };
        let preparation = NativePreparation {
            profile,
            dictionary: &[],
            stage_limit: 128,
        };
        let tag = port
            .submit_pronounced(
                &origin,
                Priority::Interactive,
                "exact progress",
                &[],
                preparation,
            )
            .map_err(|e| e.to_string())?;
        let ready = f.next().map_err(|e| e.to_string())?;
        let mut native = port.begin_native_call(&ready).map_err(|e| e.to_string())?;
        assert_eq!(
            port.callback(tag, NativeEvent::Started),
            Ok(CallbackDisposition::InvalidOrder)
        );
        assert!(matches!(
            native.retain_progress(NativeProgress::Started),
            Err(ErrorCode::Stale)
        ));
        native
            .invoke_prepared(port, profile.route, 1, |_, _, _| Ok(()))
            .map_err(|e| e.to_string())?;
        let mut accepted = native
            .retain_progress(NativeProgress::Accepted)
            .map_err(|e| e.to_string())?;
        assert_eq!(accepted.acknowledge(&other.port), Err(ErrorCode::Stale));
        {
            let held = port.ledger().map_err(|e| e.to_string())?;
            assert_eq!(accepted.acknowledge(port), Err(ErrorCode::Busy));
            assert!(matches!(
                native.retain_progress(NativeProgress::Started),
                Err(ErrorCode::Busy)
            ));
            assert!(held.charged > 0);
        }
        assert_eq!(
            port.callback(tag, NativeEvent::Accepted),
            Err(ErrorCode::Busy)
        );
        assert_eq!(accepted.acknowledge(port), Ok(CallbackDisposition::Current));
        let mut started = native
            .retain_progress(NativeProgress::Started)
            .map_err(|e| e.to_string())?;
        drop(accepted); // old consumed receipt cannot clear new slot
        assert_eq!(port.accounting().map_err(|e| e.to_string())?.started, 0);
        let mut terminal = native.release(NativeTerminal::Completed);
        assert_eq!(terminal.acknowledge(port), Err(ErrorCode::Busy));
        assert_eq!(started.acknowledge(port), Ok(CallbackDisposition::Current));
        assert_eq!(started.acknowledge(port), Err(ErrorCode::Stale));
        assert_eq!(terminal.acknowledge(port), Ok(CallbackDisposition::Current));
        assert_eq!(
            port.accounting().map_err(|e| e.to_string())?.charged_bytes,
            0
        );

        let tag = port
            .submit_pronounced(
                &origin,
                Priority::Interactive,
                "lost progress",
                &[],
                preparation,
            )
            .map_err(|e| e.to_string())?;
        let ready = f.next().map_err(|e| e.to_string())?;
        let mut native = port.begin_native_call(&ready).map_err(|e| e.to_string())?;
        native
            .invoke_prepared(port, profile.route, 1, |_, _, _| Ok(()))
            .map_err(|e| e.to_string())?;
        let lost = native
            .retain_progress(NativeProgress::Started)
            .map_err(|e| e.to_string())?;
        {
            let held = port.ledger().map_err(|e| e.to_string())?;
            drop(lost);
            assert!(port.control().cancellation_requested(tag));
            assert!(held.charged > 0);
        }
        assert_eq!(
            f.admission.output_state().availability,
            OutputAvailability::Unavailable
        );
        let mut terminal = native.release(NativeTerminal::Unknown);
        assert_eq!(
            terminal.acknowledge(port),
            Ok(CallbackDisposition::StaleRetired)
        );
        assert_eq!(
            port.accounting().map_err(|e| e.to_string())?.charged_bytes,
            0
        );
        Ok(())
    }

    #[tokio::test]
    async fn scoped_native_stop_is_exact_single_use_and_independent_of_ledger() -> Result<(), String>
    {
        let mut f = Fixture::new()?;
        let original = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let port = &f.port;
        let profile = NativePronunciation {
            form: SpeechForm::Running,
            route: original.route,
            manager_revision: 1,
            level: okur_core::settings::Punctuation::All,
            processing: okur_core::settings::TextProcessing::default(),
            pitch: 0,
        };
        let preparation = NativePreparation {
            profile,
            dictionary: &[],
            stage_limit: 128,
        };
        let tag = port
            .submit_pronounced(
                &original,
                Priority::Interactive,
                "stop fixture",
                &[],
                preparation,
            )
            .map_err(|e| e.to_string())?;
        let ready = port
            .take_dispatch()
            .map_err(|e| e.to_string())?
            .ok_or("dispatch")?;
        let mut native = port.begin_native_call(&ready).map_err(|e| e.to_string())?;
        assert_eq!(
            native.invoke_cancel(port, profile.route, 1, || Err(
                crate::synthesizer::TtsError::InitFailed("unexpected".into())
            )),
            Err(ErrorCode::Stale)
        );
        native
            .invoke_prepared(port, profile.route, 1, |_, _, _| Ok(()))
            .map_err(|e| e.to_string())?;
        assert_eq!(
            native.invoke_cancel(port, profile.route, 1, || Err(
                crate::synthesizer::TtsError::InitFailed("unexpected".into())
            )),
            Err(ErrorCode::Stale)
        );
        let replacement = Route {
            settings_revision: profile.route.settings_revision + 1,
            ..profile.route
        };
        port.replace_route(replacement).map_err(|e| e.to_string())?;
        let charge = port.accounting().map_err(|e| e.to_string())?.charged_bytes;
        let mut calls = 0;
        {
            let held = port.ledger().map_err(|e| e.to_string())?;
            assert_eq!(
                native.invoke_cancel(port, replacement, 1, || {
                    calls += 1;
                    Ok(())
                }),
                Err(ErrorCode::Stale)
            );
            assert_eq!(
                native.invoke_cancel(port, profile.route, 2, || {
                    calls += 1;
                    Ok(())
                }),
                Err(ErrorCode::Stale)
            );
            assert_eq!(
                native.invoke_cancel(port, profile.route, 1, || {
                    calls += 1;
                    Err(crate::synthesizer::TtsError::SynthesisFailed(
                        "unknown stop".into(),
                    ))
                }),
                Err(ErrorCode::OutcomeUnknown)
            );
            assert_eq!(
                native.invoke_cancel(port, profile.route, 1, || {
                    calls += 1;
                    Ok(())
                }),
                Err(ErrorCode::Stale)
            );
            assert_eq!(calls, 1);
            assert_eq!(held.charged, charge);
        }
        assert_eq!(
            port.accounting().map_err(|e| e.to_string())?.charged_bytes,
            charge
        );
        assert_eq!(port.route_ready(replacement), Ok(false));
        let mut receipt = native.release(NativeTerminal::Cancelled);
        assert_eq!(receipt.tag(), tag);
        assert_eq!(
            receipt.acknowledge(port),
            Ok(CallbackDisposition::StaleRetired)
        );
        assert_eq!(port.route_ready(replacement), Ok(true));
        assert_eq!(
            port.accounting().map_err(|e| e.to_string())?.charged_bytes,
            0
        );
        Ok(())
    }

    #[tokio::test]
    async fn detached_pronunciation_reservation_rejects_changed_generation_and_releases_on_drop(
    ) -> Result<(), String> {
        let mut f = Fixture::new()?;
        let original = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let port = &f.port;
        let generation = Arc::new(AtomicU64::new(1));
        let dictionary: Arc<[okur_core::dictionary::DictionaryEntry]> =
            vec![okur_core::dictionary::DictionaryEntry::new(
                "hello",
                "greetings",
            )]
            .into();
        let profile = NativePronunciation {
            form: SpeechForm::Running,
            route: original.route,
            manager_revision: 1,
            level: okur_core::settings::Punctuation::All,
            processing: okur_core::settings::TextProcessing::default(),
            pitch: 0,
        };
        let preparation = NativePreparation {
            profile,
            dictionary: &dictionary,
            stage_limit: 512,
        };
        let make = || {
            port.prepare_detached(
                &original,
                Priority::Interactive,
                "hello!",
                &[],
                preparation,
                &dictionary,
                &generation,
            )
        };
        let dropped = make().map_err(|e| e.to_string())?;
        assert_eq!(Arc::strong_count(&dictionary), 2);
        assert_eq!(port.accounting().map_err(|e| e.to_string())?.rendering, 1);
        assert!(matches!(make(), Err(ErrorCode::Busy)));
        drop(dropped);
        assert_eq!(Arc::strong_count(&dictionary), 1);
        assert_eq!(
            port.accounting().map_err(|e| e.to_string())?,
            Accounting::default()
        );
        let changed = make().map_err(|e| e.to_string())?;
        generation.store(2, Ordering::Release);
        assert_eq!(changed.run(), Err(ErrorCode::Stale));
        assert_eq!(Arc::strong_count(&dictionary), 1);
        assert_eq!(
            port.accounting().map_err(|e| e.to_string())?,
            Accounting::default()
        );
        assert!(matches!(make(), Err(ErrorCode::Stale)));
        Ok(())
    }

    #[tokio::test]
    async fn render_reservation_releases_on_error_contention_and_success() -> Result<(), String> {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let port = &f.port;
        let policy = AdmissionPolicy {
            native_plan: Some(NativeSpeechPlan {
                pitch: 0,
                manager_revision: 1,
            }),
            render_scratch: 4096,
            ..AdmissionPolicy::default()
        };
        assert_eq!(
            port.submit_payload_at_boundary(
                &origin,
                Priority::Interactive,
                512,
                &[],
                policy,
                || Err(ErrorCode::InvalidBudget),
                || {}
            ),
            Err(ErrorCode::InvalidBudget)
        );
        assert_eq!(
            port.accounting().map_err(|e| e.to_string())?,
            Accounting::default()
        );
        let mut held = None;
        let result = port.submit_payload_at_boundary(
            &origin,
            Priority::Interactive,
            512,
            &[],
            policy,
            || {
                // Hold the ledger across the final nonblocking acquisition.
                held = Some(port.ledger()?);
                Ok("bounded".into())
            },
            || {},
        );
        assert_eq!(result, Err(ErrorCode::Busy));
        assert_eq!(
            held.as_ref().ok_or("lock")?.charged,
            ENTRY_CHARGE + 512 + 4096
        );
        drop(held);
        assert_eq!(
            port.accounting().map_err(|e| e.to_string())?,
            Accounting::default()
        );
        let tag = port
            .submit_payload_at_boundary(
                &origin,
                Priority::Interactive,
                512,
                &[],
                policy,
                || Ok("bounded".into()),
                || {},
            )
            .map_err(|e| e.to_string())?;
        let a = port.accounting().map_err(|e| e.to_string())?;
        assert_eq!(
            (a.rendering, a.entries, a.charged_bytes, a.committed),
            (0, 1, ENTRY_CHARGE + 7, 1)
        );
        let ready = port
            .take_dispatch()
            .map_err(|e| e.to_string())?
            .ok_or("dispatch")?;
        assert_eq!(ready.tag(), tag);
        let mut native = port.begin_native_call(&ready).map_err(|e| e.to_string())?;
        native
            .invoke_prepared(port, origin.route, 1, |_, _, _| Ok(()))
            .map_err(|e| e.to_string())?;
        drop(native);
        assert_eq!(
            port.callback(tag, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        assert_eq!(
            port.accounting().map_err(|e| e.to_string())?.charged_bytes,
            0
        );
        Ok(())
    }

    /// Content-free timing evidence from the actual bounded renderer,
    /// C1 observation admission and existing scheduler. Not native
    /// playback, allocator measurements or a real-time acceptance gate.
    #[tokio::test]
    #[ignore = "explicit portable output performance qualification"]
    async fn bounded_pronunciation_timing_fixture() -> Result<(), String> {
        use okur_core::dictionary::DictionaryEntry;
        use okur_core::settings::{DateProcessing, NumberProcessing, Punctuation, TextProcessing};
        const SAMPLES: usize = 128;
        let dictionary: Arc<[DictionaryEntry]> = (0..12)
            .map(|i| DictionaryEntry::new(format!("unused{i}"), "unmatched"))
            .chain(std::iter::once(DictionaryEntry::new(
                "total",
                "aggregate amount",
            )))
            .collect::<Vec<_>>()
            .into();
        let ordinary: Arc<[DictionaryEntry]> = Vec::new().into();
        let cases = [
            (
                "short",
                "heading level 2, next item!".to_owned(),
                ordinary.clone(),
                256,
                TextProcessing::default(),
            ),
            (
                "unicode",
                "שלום😀 café é! ".repeat(32),
                ordinary.clone(),
                2048,
                TextProcessing::default(),
            ),
            (
                "dictionary",
                "total getElementById. ".repeat(32),
                dictionary,
                2048,
                TextProcessing::default(),
            ),
            (
                "numeric",
                "12/3/2026, $1,250.50 and 12345. ".repeat(16),
                ordinary.clone(),
                2048,
                TextProcessing {
                    numbers: NumberProcessing::FullNumbers,
                    dates: DateProcessing::ExtendedTranslation,
                    ..TextProcessing::default()
                },
            ),
            (
                "number-words",
                "12/3/2026, $1,250.50, 42 and 2nd. ".repeat(8),
                ordinary,
                2048,
                TextProcessing {
                    numbers: NumberProcessing::ByJaws,
                    dates: DateProcessing::ExtendedTranslation,
                    ..TextProcessing::default()
                },
            ),
        ];
        let percentile = |samples: &mut [u128], percent: usize| -> Result<u128, String> {
            samples.sort_unstable();
            let index = (samples.len() * percent).div_ceil(100).saturating_sub(1);
            samples
                .get(index)
                .copied()
                .ok_or_else(|| "sample".to_owned())
        };
        for (label, text, dictionary, stage_limit, processing) in cases {
            let expected =
                okur_core::pronounce::spoken_in(&text, Punctuation::All, processing, &dictionary);
            let mut prepare_ns = Vec::with_capacity(SAMPLES);
            let mut dispatch_ns = Vec::with_capacity(SAMPLES);
            let mut peak = 0;
            for _ in 0..SAMPLES {
                let mut f = Fixture::new()?;
                let origin = f
                    .origin(SourceSequence::FIRST)
                    .await
                    .map_err(|e| e.to_string())?;
                let generation = Arc::new(AtomicU64::new(1));
                let preparation = NativePreparation {
                    profile: NativePronunciation {
                        form: SpeechForm::Running,
                        route: origin.route,
                        manager_revision: 1,
                        level: Punctuation::All,
                        processing,
                        pitch: 0,
                    },
                    dictionary: &dictionary,
                    stage_limit,
                };
                let started = Instant::now();
                let job = f
                    .port
                    .prepare_detached(
                        &origin,
                        Priority::Interactive,
                        &text,
                        &[],
                        preparation,
                        &dictionary,
                        &generation,
                    )
                    .map_err(|e| format!("{label}: {e}"))?;
                let charge = f
                    .port
                    .accounting()
                    .map_err(|e| e.to_string())?
                    .charged_bytes;
                peak = peak.max(charge);
                let tag = job.run().map_err(|e| format!("{label}: {e}"))?;
                prepare_ns.push(started.elapsed().as_nanos());
                let dispatch_started = Instant::now();
                let ready = f.next().map_err(|e| e.to_string())?;
                let mut native = f
                    .port
                    .begin_native_call(&ready)
                    .map_err(|e| e.to_string())?;
                native
                    .invoke_prepared(&f.port, origin.route, 1, |spoken, mark, _| {
                        assert_eq!(spoken, expected);
                        assert_eq!(mark, None);
                        Ok(())
                    })
                    .map_err(|e| e.to_string())?;
                dispatch_ns.push(dispatch_started.elapsed().as_nanos());
                let mut release = native.release(NativeTerminal::Completed);
                assert_eq!(release.tag(), tag);
                assert_eq!(
                    release.acknowledge(&f.port),
                    Ok(CallbackDisposition::Current)
                );
                assert_eq!(
                    f.port
                        .accounting()
                        .map_err(|e| e.to_string())?
                        .charged_bytes,
                    0
                );
            }
            eprintln!("W2_BENCH {label} samples={SAMPLES} input_bytes={} output_bytes={} logical_peak_bytes={peak} prepare_ns_p50={} p95={} p99={} dispatch_ns_p50={} p95={} p99={}",
                text.len(), expected.len(), percentile(&mut prepare_ns, 50)?, percentile(&mut prepare_ns, 95)?,
                percentile(&mut prepare_ns, 99)?, percentile(&mut dispatch_ns, 50)?,
                percentile(&mut dispatch_ns, 95)?, percentile(&mut dispatch_ns, 99)?);
        }
        Ok(())
    }

    #[tokio::test]
    async fn pronounced_preparation_respects_protection_and_existing_shared_budget(
    ) -> Result<(), String> {
        use okur_core::settings::{Punctuation, TextProcessing};
        let mut f = Fixture::new()?;
        let original = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let profile = NativePronunciation {
            form: SpeechForm::Running,
            route: original.route,
            manager_revision: 1,
            level: Punctuation::All,
            processing: TextProcessing::default(),
            pitch: 0,
        };
        let preparation = NativePreparation {
            profile,
            dictionary: &[],
            stage_limit: 512,
        };
        let mut protected = original.clone();
        protected.identity.sensitivity = Sensitivity::Protected;
        assert_eq!(
            f.port.submit_pronounced(
                &protected,
                Priority::Interactive,
                "synthetic protected",
                &[],
                preparation
            ),
            Err(ErrorCode::Protected)
        );
        assert_eq!(
            f.port.submit_pronounced(
                &original,
                Priority::Interactive,
                "x",
                &[],
                NativePreparation {
                    stage_limit: MAX_UTTERANCE_BYTES,
                    ..preparation
                }
            ),
            Err(ErrorCode::InvalidBudget)
        );
        assert_eq!(
            f.port.submit_pronounced(
                &original,
                Priority::Interactive,
                "a b",
                &[SpeechMark {
                    id: 1,
                    byte_offset: 2
                }],
                preparation
            ),
            Err(ErrorCode::Unsupported)
        );
        assert_eq!(f.port.accounting().map_err(|e| e.to_string())?.entries, 0);
        // Fill the original byte budget until a temporary renderer
        // reservation cannot fit. Existing committed payloads survive.
        let long = "x".repeat(MAX_UTTERANCE_BYTES);
        let mut count = 0;
        while f
            .port
            .submit(&original, Priority::Interactive, &long)
            .is_ok()
        {
            count += 1;
        }
        assert!(count > 0);
        let before = f.port.accounting().map_err(|e| e.to_string())?;
        assert_eq!(
            f.port
                .submit_pronounced(&original, Priority::Interactive, "hello!", &[], preparation),
            Err(ErrorCode::Busy)
        );
        assert_eq!(f.port.accounting().map_err(|e| e.to_string())?, before);
        f.port.control().interrupt().map_err(|e| e.to_string())?;
        assert_eq!(
            f.port
                .accounting()
                .map_err(|e| e.to_string())?
                .charged_bytes,
            0
        );
        Ok(())
    }

    #[tokio::test]
    async fn exact_terminal_receipt_retains_identity_across_busy_and_epoch_retirement(
    ) -> Result<(), String> {
        let mut f = Fixture::new()?;
        let other = Fixture::new()?;
        let original = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let tag = f
            .port
            .submit(
                &original,
                Priority::Interactive,
                "synthetic released payload",
            )
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        let native = f
            .port
            .begin_native_call(&prepared)
            .map_err(|e| e.to_string())?;
        let charge = f
            .port
            .accounting()
            .map_err(|e| e.to_string())?
            .charged_bytes;
        let mut receipt = native.release(NativeTerminal::Cancelled);
        assert_eq!(receipt.tag(), tag);
        assert_eq!(receipt.acknowledge(&other.port), Err(ErrorCode::Stale));
        {
            let held = f.port.ledger().map_err(|e| e.to_string())?;
            assert_eq!(receipt.acknowledge(&f.port), Err(ErrorCode::Busy));
            assert_eq!(held.charged, charge);
            f.port.control().interrupt().map_err(|e| e.to_string())?;
            assert_eq!(receipt.acknowledge(&f.port), Err(ErrorCode::Busy));
            assert_eq!(held.entries.len(), 1);
        }
        assert_eq!(
            receipt.acknowledge(&f.port),
            Ok(CallbackDisposition::StaleRetired)
        );
        assert_eq!(receipt.acknowledge(&f.port), Err(ErrorCode::Stale));
        let end = f.port.accounting().map_err(|e| e.to_string())?;
        assert_eq!(end.retired, 1);
        assert_eq!(end.charged_bytes, 0);
        Ok(())
    }

    #[tokio::test]
    async fn exact_native_offset_mapping_never_rounds_or_fabricates_marks() -> Result<(), String> {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let text = "א😀é!";
        let marks = [
            SpeechMark {
                id: 11,
                byte_offset: 0,
            },
            SpeechMark {
                id: 13,
                byte_offset: 2,
            },
            SpeechMark {
                id: 17,
                byte_offset: 6,
            },
            SpeechMark {
                id: 19,
                byte_offset: 9,
            },
        ];
        let tag = f
            .port
            .submit_marked(&origin, Priority::Reading, text, &marks)
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        let native = f
            .port
            .begin_native_call(&prepared)
            .map_err(|e| e.to_string())?;
        for (unit, expected) in [
            (OffsetUnit::Utf8Byte, [0, 2, 6, 9]),
            (OffsetUnit::Utf16, [0, 1, 3, 5]),
            (OffsetUnit::UnicodeScalar, [0, 1, 2, 4]),
        ] {
            let actual: Vec<_> = native.native_marks(unit).collect();
            assert_eq!(
                actual,
                marks
                    .iter()
                    .zip(expected)
                    .map(|(mark, position)| (mark.id, position))
                    .collect::<Vec<_>>()
            );
            for (id, position) in actual {
                assert_eq!(native.mark_at_native_offset(unit, position), Ok(Some(id)));
            }
        }
        assert_eq!(
            native.mark_at_native_offset(OffsetUnit::Utf16, 2),
            Err(ErrorCode::InvalidBoundary)
        );
        assert_eq!(
            native.mark_at_native_offset(OffsetUnit::Utf8Byte, 3),
            Err(ErrorCode::InvalidBoundary)
        );
        assert_eq!(native.mark_at_native_offset(OffsetUnit::Utf16, 4), Ok(None));
        assert_eq!(
            native.mark_at_native_offset(OffsetUnit::Utf8Byte, text.len() as u64),
            Ok(None)
        );
        assert_eq!(
            native.mark_at_native_offset(OffsetUnit::UnicodeScalar, 100),
            Err(ErrorCode::InvalidBoundary)
        );
        // Translation alone is not progress authority.
        assert_eq!(
            f.port.callback(tag, NativeEvent::Mark(11)),
            Ok(CallbackDisposition::InvalidOrder)
        );
        drop(native);
        assert_eq!(
            f.port.callback(tag, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        assert_eq!(
            f.port
                .accounting()
                .map_err(|e| e.to_string())?
                .charged_bytes,
            0
        );
        Ok(())
    }

    #[tokio::test]
    async fn unmarked_or_oversized_manifest_cannot_claim_progress() -> Result<(), String> {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let text = "x".repeat(MAX_UTTERANCE_MARKS + 1);
        let marks: Vec<_> = (0..=MAX_UTTERANCE_MARKS)
            .map(|i| SpeechMark {
                id: i as u64 + 1,
                byte_offset: i,
            })
            .collect();
        assert_eq!(
            f.port
                .submit_marked(&origin, Priority::Reading, &text, &marks),
            Err(ErrorCode::InvalidBudget)
        );
        let tag = f
            .port
            .submit(&origin, Priority::Reading, "unmarked")
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        let native = f
            .port
            .begin_native_call(&prepared)
            .map_err(|e| e.to_string())?;
        assert!(native.marks().is_empty());
        assert_eq!(
            f.port.callback(tag, NativeEvent::Started),
            Ok(CallbackDisposition::Current)
        );
        assert_eq!(
            f.port.callback(tag, NativeEvent::Mark(1)),
            Ok(CallbackDisposition::InvalidOrder)
        );
        drop(native);
        assert_eq!(
            f.port.callback(tag, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        Ok(())
    }

    #[tokio::test]
    async fn marked_inventory_stress_releases_exact_charge_after_terminal() -> Result<(), String> {
        let mut f = Fixture::new()?;
        let text = "x".repeat(MAX_UTTERANCE_BYTES);
        let marks: Vec<_> = (0..MAX_UTTERANCE_MARKS)
            .map(|i| SpeechMark {
                id: i as u64 + 1,
                byte_offset: i,
            })
            .collect();
        let mut sequence = SourceSequence::FIRST;
        let mut total = 0u64;
        for round in 0..128 {
            // Refresh independently before new synthetic captures, never
            // extend existing origins. The fixture's C1 lease is short.
            f.ready()?;
            let origin = f.origin(sequence).await.map_err(|e| e.to_string())?;
            sequence = sequence.checked_next().ok_or("sequence")?;
            let mut admitted = Vec::new();
            loop {
                match f
                    .port
                    .submit_marked(&origin, Priority::Reading, &text, &marks)
                {
                    Ok(tag) => admitted.push(tag),
                    Err(ErrorCode::Busy) => break,
                    Err(e) => return Err(e.to_string()),
                }
            }
            assert!(!admitted.is_empty());
            for _ in 0..INTERACTIVE_RESERVED_SLOTS {
                admitted.push(
                    f.port
                        .submit_marked(&origin, Priority::Interactive, &text, &marks)
                        .map_err(|e| e.to_string())?,
                );
            }
            for _ in 0..CRITICAL_RESERVED_SLOTS {
                admitted.push(
                    f.port
                        .submit_marked(&origin, Priority::Critical, &text, &marks)
                        .map_err(|e| e.to_string())?,
                );
            }
            let inventory = f.port.accounting().map_err(|e| e.to_string())?;
            assert_eq!(inventory.entries, admitted.len());
            assert_eq!(
                inventory.charged_bytes,
                admitted.len()
                    * (ENTRY_CHARGE + text.len() + std::mem::size_of_val(marks.as_slice()))
            );
            assert!(inventory.charged_bytes <= MAX_OUTPUT_BYTES);
            total += admitted.len() as u64;
            let prepared = f.next().map_err(|e| e.to_string())?;
            let native = f
                .port
                .begin_native_call(&prepared)
                .map_err(|e| e.to_string())?;
            let tag = native.tag();
            assert_eq!(
                f.port.callback(tag, NativeEvent::Started),
                Ok(CallbackDisposition::Current)
            );
            if round % 2 == 0 {
                f.port.control().interrupt().map_err(|e| e.to_string())?;
                assert_eq!(
                    f.port.callback(tag, NativeEvent::Mark(1)),
                    Ok(CallbackDisposition::Stale)
                );
                let pending = f.port.accounting().map_err(|e| e.to_string())?;
                assert_eq!(pending.entries, 1);
                assert_eq!(
                    pending.charged_bytes,
                    ENTRY_CHARGE + text.len() + std::mem::size_of_val(marks.as_slice())
                );
                drop(native);
                assert_eq!(
                    f.port.callback(tag, NativeEvent::Cancelled),
                    Ok(CallbackDisposition::StaleRetired)
                );
            } else {
                assert_eq!(
                    f.port.callback(tag, NativeEvent::Mark(1)),
                    Ok(CallbackDisposition::Current)
                );
                drop(native);
                assert_eq!(
                    f.port.callback(tag, NativeEvent::Completed),
                    Ok(CallbackDisposition::Current)
                );
                // Revoke all remaining pending inventory.
                f.port.control().interrupt().map_err(|e| e.to_string())?;
            }
            let end = f.port.accounting().map_err(|e| e.to_string())?;
            assert_eq!(end.committed, total);
            assert_eq!(end.retired, total);
            assert_eq!(end.entries, 0);
            assert_eq!(end.charged_bytes, 0);
        }
        assert!(total > 1000);
        Ok(())
    }

    #[tokio::test]
    async fn abandoned_preparation_wakes_and_releases_without_ledger_access() -> Result<(), String>
    {
        use std::sync::atomic::AtomicUsize;
        use std::task::Wake;
        struct Counter(AtomicUsize);
        impl Wake for Counter {
            fn wake(self: Arc<Self>) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }

        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let first = f
            .port
            .submit(&origin, Priority::Interactive, "first")
            .map_err(|e| e.to_string())?;
        let second = f
            .port
            .submit(&origin, Priority::Interactive, "second")
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        assert_eq!(prepared.tag(), first);
        let counter = Arc::new(Counter(AtomicUsize::new(0)));
        let waker = Waker::from(counter.clone());
        f.port.register_work_waker(&waker);
        let held = f.port.ledger().map_err(|e| e.to_string())?;
        assert!(matches!(
            f.port.begin_native_call(&prepared),
            Err(ErrorCode::Busy)
        ));
        drop(prepared);
        assert_eq!(counter.0.load(Ordering::Relaxed), 1);
        assert_eq!(held.entries.len(), 2);
        drop(held);
        let next = f.next().map_err(|e| e.to_string())?;
        assert_eq!(next.tag(), second);
        let accounting = f.port.accounting().map_err(|e| e.to_string())?;
        assert_eq!(accounting.cancelled_before_dispatch, 1);
        assert_eq!(accounting.entries, 1);
        assert_eq!(
            f.port.callback(first, NativeEvent::Cancelled),
            Ok(CallbackDisposition::Stale)
        );
        drop(next);
        let end = f.port.accounting().map_err(|e| e.to_string())?;
        assert_eq!(end.cancelled_before_dispatch, 2);
        assert_eq!(end.charged_bytes, 0);
        Ok(())
    }

    #[tokio::test]
    async fn old_token_drop_cannot_cancel_replacement_or_native_inventory() -> Result<(), String> {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        // Later ID is dispatched first, proving Drop uses identity rather
        // than a monotonic high-water mark of prepared output IDs.
        let second = f
            .port
            .submit(&origin, Priority::Reading, "second")
            .map_err(|e| e.to_string())?;
        let first = f
            .port
            .submit(&origin, Priority::Critical, "first")
            .map_err(|e| e.to_string())?;
        let old = f.next().map_err(|e| e.to_string())?;
        assert_eq!(old.tag(), first);
        assert_eq!(
            f.port.callback(first, NativeEvent::Cancelled),
            Ok(CallbackDisposition::Current)
        );
        let replacement = f.next().map_err(|e| e.to_string())?;
        assert_eq!(replacement.tag(), second);
        drop(old);
        let native = f
            .port
            .begin_native_call(&replacement)
            .map_err(|e| e.to_string())?;
        drop(replacement);
        assert_eq!(f.port.accounting().map_err(|e| e.to_string())?.entries, 1);
        assert!(f.port.take_dispatch().map_err(|e| e.to_string())?.is_none());
        // Dropping the shared payload is not proof of native release.
        drop(native);
        assert_eq!(f.port.accounting().map_err(|e| e.to_string())?.entries, 1);
        assert_eq!(
            f.port.callback(second, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        let end = f.port.accounting().map_err(|e| e.to_string())?;
        assert_eq!(end.entries, 0);
        assert_eq!(end.charged_bytes, 0);
        assert_eq!(end.retired, 2);
        Ok(())
    }

    #[tokio::test]
    async fn tagged_watchdog_revokes_without_ledger_and_keeps_native_charge() -> Result<(), String>
    {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let tag = f
            .port
            .submit(&origin, Priority::Reading, "stalled")
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        let control = f.port.control();
        assert_eq!(control.native_operation_lost(tag), Err(ErrorCode::Stale));
        let native = f
            .port
            .begin_native_call(&prepared)
            .map_err(|e| e.to_string())?;
        {
            let held = f.port.ledger().map_err(|e| e.to_string())?;
            let epoch = control
                .native_operation_lost(tag)
                .map_err(|e| e.to_string())?;
            assert!(epoch > tag.epoch());
            assert_eq!(
                f.admission.output_state().availability,
                OutputAvailability::Unavailable
            );
            assert_eq!(held.entries.len(), 1);
            assert!(held.charged > 0);
            assert_eq!(control.native_operation_lost(tag), Err(ErrorCode::Stale));
        }
        f.ready()?;
        let fresh = f
            .origin(SourceSequence::FIRST.checked_next().ok_or("seq")?)
            .await
            .map_err(|e| e.to_string())?;
        let next = f
            .port
            .submit(&fresh, Priority::Interactive, "fresh")
            .map_err(|e| e.to_string())?;
        assert!(f.port.take_dispatch().map_err(|e| e.to_string())?.is_none());
        drop(native);
        assert_eq!(
            f.port.callback(tag, NativeEvent::Failed),
            Ok(CallbackDisposition::StaleRetired)
        );
        let replacement = f.next().map_err(|e| e.to_string())?;
        assert_eq!(replacement.tag(), next);
        let new_native = f
            .port
            .begin_native_call(&replacement)
            .map_err(|e| e.to_string())?;
        assert_eq!(control.native_operation_lost(tag), Err(ErrorCode::Stale));
        assert_eq!(control.epoch(), next.epoch());
        drop(new_native);
        assert_eq!(
            f.port.callback(next, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        let end = f.port.accounting().map_err(|e| e.to_string())?;
        assert_eq!(end.entries, 0);
        assert_eq!(end.charged_bytes, 0);
        Ok(())
    }

    #[tokio::test]
    async fn watchdog_for_retired_operation_cannot_revoke_same_epoch_replacement(
    ) -> Result<(), String> {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let old = f
            .port
            .submit(&origin, Priority::Interactive, "first")
            .map_err(|e| e.to_string())?;
        let new = f
            .port
            .submit(&origin, Priority::Interactive, "second")
            .map_err(|e| e.to_string())?;
        let first = f.next().map_err(|e| e.to_string())?;
        let native = f
            .port
            .begin_native_call(&first)
            .map_err(|e| e.to_string())?;
        drop(native);
        assert_eq!(
            f.port.callback(old, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        let replacement = f.next().map_err(|e| e.to_string())?;
        let native = f
            .port
            .begin_native_call(&replacement)
            .map_err(|e| e.to_string())?;
        let control = f.port.control();
        assert_eq!(old.epoch(), new.epoch());
        assert_eq!(control.native_operation_lost(old), Err(ErrorCode::Stale));
        assert_eq!(control.epoch(), new.epoch());
        drop(native);
        assert_eq!(
            f.port.callback(new, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        Ok(())
    }

    #[tokio::test]
    async fn speech_mode_retirement_and_muted_probe_cannot_authorize_output() -> Result<(), String>
    {
        use okur_core::settings::{LessSpeech, SpeechMode};
        let mut f = Fixture::new()?;
        let original = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let tag = f
            .port
            .submit(&original, Priority::Reading, "original")
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        let native = f
            .port
            .begin_native_call(&prepared)
            .map_err(|e| e.to_string())?;
        let control = f.port.control();
        let old_ticket = f.port.health_ticket().map_err(|e| e.to_string())?;
        let muted = f
            .port
            .set_speech_mode(SpeechMode::Less, LessSpeech::Muted)
            .map_err(|e| e.to_string())?;
        assert_eq!(
            muted.availability,
            OutputAvailability::MutedWithoutAlternative
        );
        assert!(muted.epoch > tag.epoch());
        assert!(control.cancellation_requested(tag));
        assert_eq!(
            f.port.report_health(
                old_ticket,
                HealthEvidence::SelectedUsable {
                    observed_at: Instant::now()
                }
            ),
            Err(ErrorCode::Stale)
        );
        assert!(matches!(f.port.health_ticket(), Err(ErrorCode::Busy)));
        assert_eq!(
            f.port
                .submit_interrupting_reading(&original, Priority::Critical, "suppressed"),
            Err(ErrorCode::Unsupported)
        );
        drop(native);
        assert_eq!(
            f.port.callback(tag, NativeEvent::Cancelled),
            Ok(CallbackDisposition::StaleRetired)
        );
        let ticket = f.port.health_ticket().map_err(|e| e.to_string())?;
        let report = f
            .port
            .report_health(
                ticket,
                HealthEvidence::SelectedUsable {
                    observed_at: Instant::now(),
                },
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(report, muted);
        assert!(f.port.health_deadline().is_err());
        assert_eq!(
            f.port
                .set_speech_mode(SpeechMode::Less, LessSpeech::Muted)
                .map_err(|e| e.to_string())?,
            muted
        );
        let on_demand = f
            .port
            .set_speech_mode(SpeechMode::Less, LessSpeech::OnDemand)
            .map_err(|e| e.to_string())?;
        assert!(on_demand.epoch > muted.epoch);
        f.ready()?;
        let fresh = f
            .origin(SourceSequence::FIRST.checked_next().ok_or("sequence")?)
            .await
            .map_err(|e| e.to_string())?;
        assert_eq!(
            f.port.submit(&fresh, Priority::Critical, "unsolicited"),
            Err(ErrorCode::Unsupported)
        );
        let full = f
            .port
            .set_speech_mode(SpeechMode::Full, LessSpeech::OnDemand)
            .map_err(|e| e.to_string())?;
        assert_eq!(full.availability, OutputAvailability::Unknown);
        f.ready()?;
        let fresh = f
            .origin(
                SourceSequence::FIRST
                    .checked_next()
                    .and_then(|s| s.checked_next())
                    .ok_or("sequence")?,
            )
            .await
            .map_err(|e| e.to_string())?;
        let tag = f
            .port
            .submit(&fresh, Priority::Critical, "fresh full")
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        let native = f
            .port
            .begin_native_call(&prepared)
            .map_err(|e| e.to_string())?;
        drop(native);
        assert_eq!(
            f.port.callback(tag, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        let end = f.port.accounting().map_err(|e| e.to_string())?;
        assert_eq!(end.committed, 2);
        assert_eq!(end.committed, end.retired);
        assert_eq!(end.charged_bytes, 0);
        Ok(())
    }

    // Controlled manager only: these tests establish the shared settings
    // transaction, never actual SAPI selection or endpoint/acoustic proof.
    fn profile_fixture_manager() -> crate::speech::TtsManager {
        use crate::synthesizer::{TtsEngine, TtsError, VoiceInfo};
        struct Controlled;
        impl TtsEngine for Controlled {
            fn name(&self) -> &str {
                "Controlled selected profile"
            }
            fn speak(&mut self, _: &str, _: bool) -> Result<(), TtsError> {
                Err(TtsError::Unsupported(
                    "no playback in profile fixture".into(),
                ))
            }
            fn stop(&mut self) -> Result<(), TtsError> {
                Ok(())
            }
            fn pause(&mut self) -> Result<(), TtsError> {
                Ok(())
            }
            fn resume(&mut self) -> Result<(), TtsError> {
                Ok(())
            }
            fn set_rate(&mut self, _: i32) -> Result<(), TtsError> {
                Ok(())
            }
            fn get_rate(&self) -> i32 {
                4
            }
            fn set_volume(&mut self, _: u16) -> Result<(), TtsError> {
                Ok(())
            }
            fn get_volume(&self) -> u16 {
                100
            }
            fn is_speaking(&self) -> bool {
                false
            }
            fn get_voices(&self) -> Vec<VoiceInfo> {
                Vec::new()
            }
            fn set_voice(&mut self, _: &str) -> Result<(), TtsError> {
                Ok(())
            }
            fn wait_until_done(&mut self, _: u32) -> Result<(), TtsError> {
                Ok(())
            }
        }
        crate::speech::TtsManager::with_engine(
            Arc::new(crate::speech::SilentSynthesizers),
            Box::new(Controlled),
            okur_core::settings::Synthesizer::Sapi5,
        )
    }

    fn profile_fixture_catalog() -> Vec<okur_core::speech::InstalledVoice> {
        vec![okur_core::speech::InstalledVoice {
            id: "controlled-token".into(),
            name: "Controlled voice".into(),
        }]
    }

    #[tokio::test]
    async fn selected_profile_preview_command_drains_old_output_before_ui_and_persists_verified_voice(
    ) -> Result<(), String> {
        use crate::command_admission::tests::{
            commit_focus, queue_preview_settings, rearm, typed_reading_fixture_with_policy,
        };
        use crate::command_admission::TerminalOutcome;
        use crate::command_profile::ReaderMode;
        use crate::events::document_publication::DocumentReadingBinding;
        use crate::host::committed_reading::HostReading;
        use crate::host::{finish_preview_settings_open, FocusRouteDriver, SharedReadingOwner};
        use crate::settings_file::SettingsFolder;
        use crate::speech::selected_profile::ProfileOwner;
        use okur_core::settings::selected_profile::SelectedProfile;
        use okur_core::settings::{Settings, SettingsStore, Synthesizer};
        use okur_core::settings_layers::SettingsLayers;
        use okur_core::ui::{FromUi, ToUi, Value};
        use okur_core::{AomNode, Role, ScreenReaderEngine, VirtualBuffer};
        use std::sync::atomic::{AtomicBool, Ordering};
        struct ControlledOwner(Arc<AtomicBool>);
        impl SharedReadingOwner for ControlledOwner {
            fn attach(
                &mut self,
                _: &crate::events::EventSink,
                _: &OutputPort,
            ) -> Result<(), crate::RuntimeError> {
                Ok(())
            }
            fn supports_preview_settings(&self) -> bool {
                true
            }
            fn preview_settings_ready(&mut self) -> Result<bool, ErrorCode> {
                Ok(self.0.load(Ordering::Acquire))
            }
            fn ready_binding(&mut self) -> Result<Option<Arc<DocumentReadingBinding>>, ErrorCode> {
                Ok(None)
            }
            fn poll(&mut self, reading: Option<&mut HostReading>) -> Result<(), ErrorCode> {
                if reading.is_some() {
                    return Err(ErrorCode::Fault);
                }
                Ok(())
            }
            fn native_drained(&mut self, _: Option<&HostReading>) -> Result<bool, ErrorCode> {
                Ok(self.0.load(Ordering::Acquire))
            }
        }
        let map = |e: ErrorCode| e.to_string();
        let (mut f, focus, connection, _native_owner) = typed_reading_fixture_with_policy(true)?;
        let port = connection.port().ok_or("original port")?;
        let admission = f.sink.command_admission().ok_or("original command lane")?;
        let generation = f.eligibility.lease.generation;
        f.eligibility.mode = ReaderMode::NativeFocus;
        admission.publish_fixture_readiness(generation, false);
        rearm(&mut f)?;
        let mut initial = Settings::default();
        initial.voice.synthesizer = Synthesizer::Sapi5;
        let profile = ProfileOwner::new(
            port.clone(),
            SelectedProfile::from_voice(&initial.voice).map_err(map)?,
            profile_fixture_catalog(),
        )
        .map_err(map)?;
        let root = tempfile::tempdir().map_err(|e| e.to_string())?;
        let files = SettingsFolder::at(root.path());
        files.save(&SettingsLayers::with_global(&initial));
        // No stale startup write receipt can satisfy the new revision.
        let _ = files.take_save_report();
        let mut engine = ScreenReaderEngine::new(
            okur_core::VirtualCursor::new(VirtualBuffer::from_aom(&AomNode::new(
                0,
                Role::Document,
            ))),
            Box::new(okur_core::speech::MockSpeechOutput::new()),
        );
        engine.set_settings(initial.clone());
        engine.app_mode = okur_core::engine::AppMode::NativeControl;
        let ui = okur_core::ui::RecordingUiHost::default();
        engine.set_ui(Box::new(ui.clone()));
        engine.set_settings_store(Box::new(files.clone()));
        engine
            .set_selected_profile_control(Box::new(profile.control()))
            .map_err(map)?;
        engine.defer_selected_settings_notices();
        let engine = std::sync::Mutex::new(engine);
        let old_work = commit_focus(&mut f)?;
        let origin = port
            .command_origin(&old_work.output_origin())
            .map_err(map)?;
        let tag = port
            .submit(&origin, Priority::Interactive, "controlled original focus")
            .map_err(map)?;
        old_work
            .finish(TerminalOutcome::Completed)
            .map_err(|e| format!("{e:?}"))?;
        let prepared = port
            .take_dispatch()
            .map_err(map)?
            .ok_or("original prepared dispatch")?;
        let native = port.begin_native_call(&prepared).map_err(map)?;
        let native_ready = Arc::new(AtomicBool::new(false));
        let mut driver = FocusRouteDriver::new_reading_fixture(
            Box::new(focus),
            connection,
            Box::new(ControlledOwner(native_ready.clone())),
        );
        let id = queue_preview_settings(&mut f)?;
        let mut records = Vec::new();
        driver.service(&mut f.reducer, &f.sink, &engine, Some(generation), |r| {
            records.push(r)
        });
        let mut work = driver.take_settings_transition();
        assert_eq!(work.as_ref().map(|work| work.id()), Some(id));
        assert_eq!(admission.accounting().running, 1);
        assert!(!admission.ready_for_generation(generation));
        admission.publish_fixture_readiness(generation, true);
        assert!(!admission.ready_for_generation(generation));
        assert!(rearm(&mut f).is_err());
        assert!(port.control().cancellation_requested(tag));
        assert_eq!(driver.preview_settings_ready(), Ok(false));
        assert!(ui.take().is_empty());
        assert_eq!(files.load().resolve(None, None).voice, initial.voice);
        drop(native);
        assert_eq!(
            port.callback(tag, NativeEvent::Cancelled),
            Ok(CallbackDisposition::StaleRetired)
        );
        assert_eq!(driver.preview_settings_ready(), Ok(false));
        native_ready.store(true, Ordering::Release);
        assert_eq!(driver.preview_settings_ready(), Ok(false));
        let probe = port.health_ticket().map_err(map)?;
        port.report_health(
            probe,
            HealthEvidence::SelectedUsable {
                observed_at: Instant::now(),
            },
        )
        .map_err(map)?;
        assert_eq!(driver.preview_settings_ready(), Ok(true));
        let mut engine = engine.lock().map_err(|_| "engine lock")?;
        engine.open_selected_settings().map_err(map)?;
        finish_preview_settings_open(&mut work, &engine).map_err(|e| format!("{e:?}"))?;
        assert!(work.is_some());
        let dialog = ui
            .take()
            .into_iter()
            .find_map(|message| match message {
                ToUi::DialogShow { dialog } => Some(dialog.id),
                _ => None,
            })
            .ok_or("actual settings dialog")?;
        assert!(engine.selected_settings_ui(&FromUi::DialogShown { id: dialog }));
        finish_preview_settings_open(&mut work, &engine).map_err(|e| format!("{e:?}"))?;
        assert!(work.is_none());
        assert_eq!(admission.accounting().running, 0);
        assert_eq!(
            f.reducer
                .take_terminal()
                .map(|terminal| (terminal.id, terminal.outcome)),
            Some((id, TerminalOutcome::Completed))
        );
        assert!(engine.selected_settings_ui(&FromUi::DialogChanged {
            id: dialog,
            control: "pane:voice.rate".into(),
            value: Value::Number(4)
        }));
        assert!(engine.selected_settings_ui(&FromUi::DialogPressed {
            id: dialog,
            control: "ok".into()
        }));
        assert_eq!(files.load().resolve(None, None).voice, initial.voice);
        assert!(!engine.selected_settings_tick());
        let mut change = profile
            .claim()
            .map_err(map)?
            .ok_or("exact native profile request")?;
        let requested = change.requested().clone();
        assert_eq!(requested.rate, 4);
        change.begin(tag.route()).map_err(map)?;
        assert_eq!(change.ready(), Ok(true));
        let manager = profile_fixture_manager();
        change.bind_verified(&requested, &manager).map_err(map)?;
        let probe = port.health_ticket().map_err(map)?;
        port.report_health(
            probe,
            HealthEvidence::SelectedUsable {
                observed_at: Instant::now(),
            },
        )
        .map_err(map)?;
        change.applied().map_err(map)?;
        assert!(!engine.selected_settings_tick());
        assert_eq!(
            SettingsFolder::at(root.path())
                .load()
                .resolve(None, None)
                .voice
                .rate,
            4
        );
        // Pending, applied and persisted receipts are actual existing
        // accessible dialogs; consume each exact current one before exit.
        let mut closed = false;
        for _ in 0..8 {
            for message in ui.take() {
                if let ToUi::DialogShow { dialog } = message {
                    engine.selected_settings_ui(&FromUi::DialogPressed {
                        id: dialog.id,
                        control: "ok".into(),
                    });
                }
            }
            if engine.selected_settings_tick() {
                closed = true;
                break;
            }
        }
        assert!(closed);
        assert!(!admission.ready_for_generation(generation));
        assert_eq!(port.accounting().map_err(map)?.charged_bytes, 0);
        Ok(())
    }

    #[tokio::test]
    async fn selected_profile_settings_ui_persists_only_verified_replacement() -> Result<(), String>
    {
        use crate::settings_file::SettingsFolder;
        use crate::speech::selected_profile::ProfileOwner;
        use okur_core::settings::selected_profile::{SelectedProfile, SelectedProfileControl};
        use okur_core::settings::{Settings, SettingsStore, Synthesizer};
        use okur_core::settings_layers::SettingsLayers;
        use okur_core::ui::{FromUi, ToUi, Value};
        use okur_core::{AccessibilityEvent, AomNode, Role, ScreenReaderEngine, VirtualBuffer};
        let map = |e: ErrorCode| e.to_string();
        let mut f = Fixture::new()?;
        let original = f.origin(SourceSequence::FIRST).await.map_err(map)?;
        let tag = f
            .port
            .submit(&original, Priority::Reading, "old profile")
            .map_err(map)?;
        let prepared = f.next().map_err(map)?;
        let native = f.port.begin_native_call(&prepared).map_err(map)?;
        let old_probe = f.port.health_ticket().map_err(map)?;
        let mut initial = Settings::default();
        initial.voice.synthesizer = Synthesizer::Sapi5;
        let previous = SelectedProfile::from_voice(&initial.voice).map_err(map)?;
        let owner = ProfileOwner::new(f.port.clone(), previous.clone(), profile_fixture_catalog())
            .map_err(map)?;
        let control = owner.control();
        let root = tempfile::tempdir().map_err(|e| e.to_string())?;
        let files = SettingsFolder::at(root.path());
        files.save(&SettingsLayers::with_global(&initial));
        assert_eq!(files.load().resolve(None, None).voice, initial.voice);
        let mut engine = ScreenReaderEngine::new(
            okur_core::VirtualCursor::new(VirtualBuffer::from_aom(&AomNode::new(
                0,
                Role::Document,
            ))),
            Box::new(okur_core::speech::MockSpeechOutput::new()),
        );
        engine.set_settings(initial.clone());
        let ui = okur_core::ui::RecordingUiHost::default();
        engine.set_ui(Box::new(ui.clone()));
        engine.set_settings_store(Box::new(files.clone()));
        engine
            .set_selected_profile_control(Box::new(control.clone()))
            .map_err(map)?;
        engine.execute_command("SettingsCenter");
        let id = ui
            .take()
            .into_iter()
            .find_map(|message| match message {
                ToUi::DialogShow { dialog } => Some(dialog.id),
                _ => None,
            })
            .ok_or("settings dialog")?;
        engine.handle_accessibility_event(&AccessibilityEvent::Ui(FromUi::DialogChanged {
            id,
            control: "pane:voice.rate".into(),
            value: Value::Number(4),
        }));
        engine.handle_accessibility_event(&AccessibilityEvent::Ui(FromUi::DialogPressed {
            id,
            control: "ok".into(),
        }));
        assert_eq!(engine.settings.voice, initial.voice);
        assert_eq!(files.load().resolve(None, None).voice, initial.voice);
        let mut change = owner.claim().map_err(map)?.ok_or("original request")?;
        assert_eq!(change.requested().rate, 4);
        assert!(owner.claim().map_err(map)?.is_none());
        let requested = change.requested().clone();
        assert_eq!(
            control.request(previous.clone(), requested.clone()),
            Err(ErrorCode::Busy)
        );
        let route = change.begin(tag.route()).map_err(map)?;
        assert!(f.port.control().cancellation_requested(tag));
        assert_eq!(change.ready(), Ok(false));
        assert!(matches!(f.port.health_ticket(), Err(ErrorCode::Busy)));
        assert_eq!(
            f.port.report_health(
                old_probe,
                HealthEvidence::SelectedUsable {
                    observed_at: Instant::now(),
                }
            ),
            Err(ErrorCode::Stale)
        );
        let manager = profile_fixture_manager();
        assert_eq!(
            change.bind_verified(&requested, &manager),
            Err(ErrorCode::Busy)
        );
        drop(native);
        assert_eq!(
            f.port.callback(tag, NativeEvent::Cancelled),
            Ok(CallbackDisposition::StaleRetired)
        );
        assert_eq!(change.ready(), Ok(true));
        assert!(matches!(f.port.health_ticket(), Err(ErrorCode::Busy)));
        assert_eq!(
            engine.on_idle_at(None),
            Some(okur_core::messages::msg::selected_profile_pending().to_string())
        );
        let pending_dialog = ui.take().into_iter().find_map(|message| match message {
            ToUi::DialogShow { dialog } if dialog.controls.iter().any(|control| {
                matches!(&control.kind, okur_core::ui::ControlKind::Message { text } if text == &okur_core::messages::msg::selected_profile_pending().to_string())
            }) => Some(dialog.id),
            _ => None,
        }).ok_or("accessible pending status")?;
        assert_eq!(files.load().resolve(None, None).voice, initial.voice);
        change.bind_verified(&requested, &manager).map_err(map)?;
        assert_eq!(change.applied(), Err(ErrorCode::Stale));
        assert_eq!(files.load().resolve(None, None).voice, initial.voice);
        f.ready()?;
        change.applied().map_err(map)?;
        assert_eq!(f.port.route_ready(route), Ok(true));
        assert_eq!(files.load().resolve(None, None).voice, initial.voice);
        engine.on_idle_at(None);
        assert_eq!(engine.settings.voice.rate, 4);
        assert_eq!(
            SettingsFolder::at(root.path())
                .load()
                .resolve(None, None)
                .voice
                .rate,
            4
        );
        engine.handle_accessibility_event(&AccessibilityEvent::Ui(FromUi::DialogPressed {
            id: pending_dialog,
            control: "ok".into(),
        }));
        assert_eq!(
            engine.on_idle_at(None),
            Some(okur_core::messages::msg::selected_profile_applied().to_string())
        );
        let applied_dialog = ui.take().into_iter().find_map(|message| match message {
            ToUi::DialogShow { dialog } if dialog.controls.iter().any(|control| {
                matches!(&control.kind, okur_core::ui::ControlKind::Message { text } if text == &okur_core::messages::msg::selected_profile_applied().to_string())
            }) => Some(dialog.id),
            _ => None,
        }).ok_or("accessible applied status")?;
        engine.handle_accessibility_event(&AccessibilityEvent::Ui(FromUi::DialogPressed {
            id: applied_dialog,
            control: "ok".into(),
        }));
        assert_eq!(
            engine.on_idle_at(None),
            Some(okur_core::messages::msg::settings_files_saved().to_string())
        );
        assert_eq!(
            control.result(change.revision(), true),
            Err(ErrorCode::Stale)
        );
        assert_eq!(f.port.accounting().map_err(map)?.charged_bytes, 0);
        Ok(())
    }

    #[tokio::test]
    async fn selected_profile_revoked_route_receipt_cannot_be_saved() -> Result<(), String> {
        use crate::speech::selected_profile::ProfileOwner;
        use okur_core::settings::selected_profile::{
            ApplyResult, SelectedProfile, SelectedProfileControl,
        };
        let map = |e: ErrorCode| e.to_string();
        let f = Fixture::new()?;
        let previous = SelectedProfile {
            voice_id: None,
            rate: 0,
            volume: 100,
        };
        let requested = SelectedProfile {
            rate: 4,
            ..previous.clone()
        };
        let owner = ProfileOwner::new(f.port.clone(), previous.clone(), profile_fixture_catalog())
            .map_err(map)?;
        let control = owner.control();
        let revision = control
            .request(previous.clone(), requested.clone())
            .map_err(map)?;
        let mut change = owner.claim().map_err(map)?.ok_or("original request")?;
        change
            .begin(Route {
                backend_revision: 1,
                settings_revision: 1,
            })
            .map_err(map)?;
        assert_eq!(change.ready(), Ok(true));
        let manager = profile_fixture_manager();
        change.bind_verified(&requested, &manager).map_err(map)?;
        f.ready()?;
        change.applied().map_err(map)?;
        // Independent stop after the native result was published but before
        // the core consumed it must prevent a stale successful commit.
        f.admission.emergency_stop();
        assert_eq!(
            control.result(revision, true),
            Ok(Some(ApplyResult::Uncertain))
        );
        assert!(matches!(f.port.health_ticket(), Err(ErrorCode::Stale)));
        assert!(matches!(
            control.request(previous, requested),
            Err(ErrorCode::Stale)
        ));
        Ok(())
    }

    #[tokio::test]
    async fn selected_profile_renewed_health_cannot_revive_original_receipt() -> Result<(), String>
    {
        use crate::speech::selected_profile::ProfileOwner;
        use okur_core::settings::selected_profile::{
            ApplyResult, SelectedProfile, SelectedProfileControl,
        };
        let map = |e: ErrorCode| e.to_string();
        let f = Fixture::new()?;
        let previous = SelectedProfile {
            voice_id: None,
            rate: 0,
            volume: 100,
        };
        let requested = SelectedProfile {
            rate: 4,
            ..previous.clone()
        };
        let owner = ProfileOwner::new(f.port.clone(), previous.clone(), profile_fixture_catalog())
            .map_err(map)?;
        let control = owner.control();
        let revision = control
            .request(previous.clone(), requested.clone())
            .map_err(map)?;
        let mut change = owner.claim().map_err(map)?.ok_or("original request")?;
        let route = change
            .begin(Route {
                backend_revision: 1,
                settings_revision: 1,
            })
            .map_err(map)?;
        let manager = profile_fixture_manager();
        change.bind_verified(&requested, &manager).map_err(map)?;
        f.ready()?;
        change.applied().map_err(map)?;
        let old_epoch = f.admission.output_state().epoch;
        f.port.control().interrupt().map_err(map)?;
        // The same manager and route can obtain genuinely new usable
        // health, but it cannot validate the old application receipt.
        f.ready()?;
        assert_ne!(f.admission.output_state().epoch, old_epoch);
        assert_eq!(f.port.route_ready(route), Ok(true));
        assert!(f.port.health_deadline().is_ok());
        assert_eq!(
            control.result(revision, true),
            Ok(Some(ApplyResult::Uncertain))
        );
        assert!(matches!(f.port.health_ticket(), Err(ErrorCode::Stale)));
        assert_eq!(control.request(previous, requested), Err(ErrorCode::Stale));
        Ok(())
    }

    #[tokio::test]
    async fn selected_profile_refusal_and_lost_manager_never_claim_applied() -> Result<(), String> {
        use crate::speech::selected_profile::ProfileOwner;
        use okur_core::settings::selected_profile::{
            ApplyResult, SelectedProfile, SelectedProfileControl,
        };
        let map = |e: ErrorCode| e.to_string();
        let f = Fixture::new()?;
        let original = Route {
            backend_revision: 1,
            settings_revision: 1,
        };
        let previous = SelectedProfile {
            voice_id: None,
            rate: 0,
            volume: 100,
        };
        let requested = SelectedProfile {
            voice_id: Some("controlled-token".into()),
            rate: 4,
            volume: 100,
        };
        let owner = ProfileOwner::new(f.port.clone(), previous.clone(), profile_fixture_catalog())
            .map_err(map)?;
        let control = owner.control();
        assert!(matches!(
            ProfileOwner::new(f.port.clone(), previous.clone(), profile_fixture_catalog()),
            Err(ErrorCode::Busy)
        ));
        let alias = SelectedProfile {
            voice_id: Some("Controlled voice".into()),
            ..requested.clone()
        };
        assert_eq!(
            control.request(previous.clone(), alias),
            Err(ErrorCode::Unsupported)
        );
        assert!(owner.claim().map_err(map)?.is_none());
        let revision = control
            .request(previous.clone(), requested.clone())
            .map_err(map)?;
        let mut rejected = owner.claim().map_err(map)?.ok_or("reject claim")?;
        rejected.reject().map_err(map)?;
        assert_eq!(
            control.result(revision, true),
            Ok(Some(ApplyResult::Rejected))
        );
        assert!(f.port.health_deadline().is_ok());
        let revision = control
            .request(previous.clone(), requested.clone())
            .map_err(map)?;
        assert_eq!(
            control.result(revision, false),
            Ok(Some(ApplyResult::Rejected))
        );
        assert!(owner.claim().map_err(map)?.is_none());
        let revision = control
            .request(previous.clone(), requested.clone())
            .map_err(map)?;
        let mut change = owner.claim().map_err(map)?.ok_or("replacement")?;
        change.begin(original).map_err(map)?;
        assert_eq!(change.ready(), Ok(true));
        let manager = profile_fixture_manager();
        change.bind_verified(&requested, &manager).map_err(map)?;
        f.ready()?;
        change.applied().map_err(map)?;
        drop(manager);
        assert_eq!(
            control.result(revision, true),
            Ok(Some(ApplyResult::Uncertain))
        );
        assert!(matches!(f.port.health_ticket(), Err(ErrorCode::Stale)));
        assert_eq!(control.request(previous, requested), Err(ErrorCode::Stale));
        assert_eq!(f.port.accounting().map_err(map)?.charged_bytes, 0);
        Ok(())
    }

    #[tokio::test]
    async fn route_replacement_waits_for_exact_native_drain_and_fresh_probe() -> Result<(), String>
    {
        let mut f = Fixture::new()?;
        let original = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let old_probe = f.port.health_ticket().map_err(|e| e.to_string())?;
        let tag = f
            .port
            .submit(&original, Priority::Reading, "old route")
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        let native = f
            .port
            .begin_native_call(&prepared)
            .map_err(|e| e.to_string())?;
        let pending = f
            .port
            .submit(&original, Priority::Interactive, "old pending")
            .map_err(|e| e.to_string())?;
        let route = Route {
            backend_revision: tag.route().backend_revision + 1,
            settings_revision: tag.route().settings_revision,
        };
        f.port.replace_route(route).map_err(|e| e.to_string())?;
        assert!(f.port.control().cancellation_requested(tag));
        assert_eq!(f.port.route_ready(tag.route()), Err(ErrorCode::Stale));
        assert_eq!(f.port.route_ready(route), Ok(false));
        assert!(matches!(f.port.health_ticket(), Err(ErrorCode::Busy)));
        assert_eq!(
            f.port.report_health(
                old_probe,
                HealthEvidence::SelectedUsable {
                    observed_at: Instant::now()
                }
            ),
            Err(ErrorCode::Stale)
        );
        assert_eq!(
            f.port.callback(pending, NativeEvent::Completed),
            Ok(CallbackDisposition::Stale)
        );
        assert_eq!(
            f.port.callback(tag, NativeEvent::Cancelled),
            Err(ErrorCode::Busy)
        );
        drop(native);
        assert_eq!(f.port.route_ready(route), Ok(false));
        assert_eq!(
            f.port.callback(tag, NativeEvent::Cancelled),
            Ok(CallbackDisposition::StaleRetired)
        );
        assert_eq!(f.port.route_ready(route), Ok(true));
        let probe = f.port.health_ticket().map_err(|e| e.to_string())?;
        f.port
            .report_health(
                probe,
                HealthEvidence::SelectedUsable {
                    observed_at: Instant::now(),
                },
            )
            .map_err(|e| e.to_string())?;
        let fresh = f
            .origin(SourceSequence::FIRST.checked_next().ok_or("sequence")?)
            .await
            .map_err(|e| e.to_string())?;
        let new_tag = f
            .port
            .submit(&fresh, Priority::Critical, "fresh route")
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        let native = f
            .port
            .begin_native_call(&prepared)
            .map_err(|e| e.to_string())?;
        assert_eq!(native.tag().route(), route);
        assert_eq!(native.text(), "fresh route");
        assert_eq!(
            f.port.callback(tag, NativeEvent::Failed),
            Ok(CallbackDisposition::Stale)
        );
        drop(native);
        assert_eq!(
            f.port.callback(new_tag, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        assert_eq!(
            f.port
                .accounting()
                .map_err(|e| e.to_string())?
                .charged_bytes,
            0
        );
        Ok(())
    }

    #[tokio::test]
    async fn shared_payload_release_is_required_but_not_native_terminal_evidence(
    ) -> Result<(), String> {
        use std::sync::atomic::AtomicUsize;
        use std::task::Wake;
        struct Counter(AtomicUsize);
        impl Wake for Counter {
            fn wake(self: Arc<Self>) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }
        let mut f = Fixture::new()?;
        let original = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let tag = f
            .port
            .submit_marked(
                &original,
                Priority::Reading,
                "retained",
                &[SpeechMark {
                    id: 1,
                    byte_offset: 0,
                }],
            )
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        let native = f
            .port
            .begin_native_call(&prepared)
            .map_err(|e| e.to_string())?;
        let charge = f
            .port
            .accounting()
            .map_err(|e| e.to_string())?
            .charged_bytes;
        assert_eq!(
            f.port.callback(tag, NativeEvent::Completed),
            Err(ErrorCode::Busy)
        );
        f.port.control().interrupt().map_err(|e| e.to_string())?;
        assert_eq!(
            f.port.callback(tag, NativeEvent::Cancelled),
            Err(ErrorCode::Busy)
        );
        let wake = Arc::new(Counter(AtomicUsize::new(0)));
        let waker = Waker::from(wake.clone());
        f.port.register_work_waker(&waker);
        {
            let held = f.port.ledger().map_err(|e| e.to_string())?;
            drop(native);
            assert_eq!(wake.0.load(Ordering::Relaxed), 1);
            assert_eq!(held.charged, charge);
            assert_eq!(held.entries.len(), 1);
        }
        assert!(f.port.take_dispatch().map_err(|e| e.to_string())?.is_none());
        assert_eq!(
            f.port
                .accounting()
                .map_err(|e| e.to_string())?
                .charged_bytes,
            charge
        );
        assert_eq!(
            f.port.callback(tag, NativeEvent::Cancelled),
            Ok(CallbackDisposition::StaleRetired)
        );
        assert_eq!(
            f.port
                .accounting()
                .map_err(|e| e.to_string())?
                .charged_bytes,
            0
        );
        Ok(())
    }

    #[tokio::test]
    async fn watchdog_claim_serializes_terminal_and_replacement_attempt() -> Result<(), String> {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let tag = f
            .port
            .submit(&origin, Priority::Interactive, "old")
            .map_err(|e| e.to_string())?;
        let pending = f
            .port
            .submit(&origin, Priority::Interactive, "pending")
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        let native = f
            .port
            .begin_native_call(&prepared)
            .map_err(|e| e.to_string())?;
        let control = f.port.control();
        drop(native);
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|scope| -> Result<(), String> {
            let claimant = scope.spawn(|| {
                control.native_operation_lost_at_boundary(tag, || {
                    barrier.wait();
                    barrier.wait();
                })
            });
            barrier.wait();
            let result = (|| -> Result<(), String> {
                assert!(control.cancellation_requested(tag));
                assert_eq!(
                    f.port.callback(tag, NativeEvent::Completed),
                    Ok(CallbackDisposition::StaleRetired)
                );
                assert!(!control.cancellation_requested(tag));
                let accounting = f.port.accounting().map_err(|e| e.to_string())?;
                assert_eq!(accounting.retired, 1);
                assert_eq!(accounting.entries, 1);
                assert!(f.port.take_dispatch().map_err(|e| e.to_string())?.is_none());
                assert_eq!(control.native_operation_lost(tag), Err(ErrorCode::Stale));
                Ok(())
            })();
            barrier.wait();
            let epoch = claimant
                .join()
                .map_err(|_| "watchdog panic")?
                .map_err(|e| e.to_string())?;
            assert!(epoch > tag.epoch());
            result
        })?;
        assert!(f.port.take_dispatch().map_err(|e| e.to_string())?.is_none());
        assert_eq!(
            f.port.callback(pending, NativeEvent::Completed),
            Ok(CallbackDisposition::Stale)
        );
        f.ready()?;
        let fresh = f
            .origin(SourceSequence::FIRST.checked_next().ok_or("sequence")?)
            .await
            .map_err(|e| e.to_string())?;
        let new_tag = f
            .port
            .submit(&fresh, Priority::Critical, "replacement")
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        let native = f
            .port
            .begin_native_call(&prepared)
            .map_err(|e| e.to_string())?;
        assert_eq!(control.native_operation_lost(tag), Err(ErrorCode::Stale));
        assert!(!control.cancellation_requested(new_tag));
        drop(native);
        assert_eq!(
            f.port.callback(new_tag, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        let end = f.port.accounting().map_err(|e| e.to_string())?;
        assert_eq!(end.committed, end.retired);
        assert_eq!(end.charged_bytes, 0);
        Ok(())
    }

    #[tokio::test]
    async fn stale_terminal_failure_does_not_revoke_independent_feedback() -> Result<(), String> {
        for failure in [NativeEvent::Failed, NativeEvent::Unknown] {
            let mut f = Fixture::new()?;
            let origin = f
                .origin(SourceSequence::FIRST)
                .await
                .map_err(|e| e.to_string())?;
            let old = f
                .port
                .submit(&origin, Priority::Reading, "old")
                .map_err(|e| e.to_string())?;
            let prepared = f.next().map_err(|e| e.to_string())?;
            let native = f
                .port
                .begin_native_call(&prepared)
                .map_err(|e| e.to_string())?;
            let fresh = f
                .origin(SourceSequence::FIRST.checked_next().ok_or("sequence")?)
                .await
                .map_err(|e| e.to_string())?;
            let alert = f
                .port
                .submit_interrupting_reading(&fresh, Priority::Critical, "independent")
                .map_err(|e| e.to_string())?;
            let control = f.port.control();
            assert!(control.cancellation_requested(old));
            drop(native);
            assert_eq!(
                f.port.callback(old, failure),
                Ok(CallbackDisposition::StaleRetired)
            );
            assert_eq!(control.epoch(), alert.epoch());
            let prepared = f.next().map_err(|e| e.to_string())?;
            let native = f
                .port
                .begin_native_call(&prepared)
                .map_err(|e| e.to_string())?;
            drop(native);
            assert_eq!(
                f.port.callback(alert, NativeEvent::Completed),
                Ok(CallbackDisposition::Current)
            );
            assert_eq!(
                f.port
                    .accounting()
                    .map_err(|e| e.to_string())?
                    .charged_bytes,
                0
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn detached_history_snapshot_cannot_reappear_after_clear_or_enable() -> Result<(), String>
    {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let port = &f.port;
        let map = |e: ErrorCode| e.to_string();
        let dictionary: Arc<[okur_core::dictionary::DictionaryEntry]> = Vec::new().into();
        let generation = Arc::new(AtomicU64::new(1));
        let route = origin.route;
        let preparation = NativePreparation {
            profile: NativePronunciation {
                form: SpeechForm::Running,
                route,
                manager_revision: 1,
                pitch: 0,
                level: okur_core::settings::Punctuation::All,
                processing: okur_core::settings::TextProcessing::default(),
            },
            dictionary: &dictionary,
            stage_limit: 128,
        };
        // Disabled at reservation, cleared during rendering, cleared
        // after commit, default excluded, and genuinely eligible.
        for case in 0..5 {
            port.set_history_enabled(case != 0).map_err(map)?;
            let job = port
                .prepare_detached_with_history(
                    &origin,
                    Priority::Interactive,
                    "synthetic history",
                    &[],
                    preparation,
                    &dictionary,
                    &generation,
                    case != 3,
                )
                .map_err(map)?;
            if case == 0 {
                port.set_history_enabled(true).map_err(map)?;
            }
            if case == 1 {
                port.clear_history().map_err(map)?;
            }
            let tag = job.run().map_err(map)?;
            if case == 2 {
                port.clear_history().map_err(map)?;
            }
            let ready = port.take_dispatch().map_err(map)?.ok_or("dispatch")?;
            let mut native = port.begin_native_call(&ready).map_err(map)?;
            assert!(port.history_summaries().map_err(map)?.is_empty());
            native
                .invoke_prepared(port, route, 1, |_, _, _| Ok(()))
                .map_err(map)?;
            assert_eq!(
                port.history_summaries().map_err(map)?.len(),
                usize::from(case == 4)
            );
            let mut terminal = native.release(NativeTerminal::Completed);
            assert_eq!(terminal.acknowledge(port), Ok(CallbackDisposition::Current));
            assert_eq!(port.accounting().map_err(map)?.charged_bytes, 0);
            if case == 4 {
                assert_eq!(
                    port.history_item_text(tag).map_err(map)?.as_str(),
                    "synthetic history"
                );
            }
        }
        port.clear_history().map_err(map)?;
        let job = port
            .prepare_detached_with_history(
                &origin,
                Priority::Interactive,
                "cancelled before invocation",
                &[],
                preparation,
                &dictionary,
                &generation,
                true,
            )
            .map_err(map)?;
        job.run().map_err(map)?;
        let ready = port.take_dispatch().map_err(map)?.ok_or("dispatch")?;
        let mut native = port.begin_native_call(&ready).map_err(map)?;
        port.control().interrupt().map_err(map)?;
        assert_eq!(
            native.invoke_prepared(port, route, 1, |_, _, _| Err(
                crate::synthesizer::TtsError::Unsupported("unexpected".into())
            )),
            Err(ErrorCode::CancelledBeforeDispatch)
        );
        let mut terminal = native.release(NativeTerminal::Cancelled);
        assert_eq!(
            terminal.acknowledge(port),
            Ok(CallbackDisposition::StaleRetired)
        );
        assert!(port.history_summaries().map_err(map)?.is_empty());
        assert_eq!(port.accounting().map_err(map)?.charged_bytes, 0);
        Ok(())
    }

    #[tokio::test]
    async fn history_is_explicit_bounded_and_never_claims_acoustic_delivery() -> Result<(), String>
    {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let off = f
            .port
            .submit_history_eligible(&origin, Priority::Interactive, "disabled", &[])
            .map_err(|e| e.to_string())?;
        f.port
            .set_history_enabled(true)
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        drop(
            f.port
                .begin_native_call(&prepared)
                .map_err(|e| e.to_string())?,
        );
        assert_eq!(
            f.port.callback(off, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        assert!(f
            .port
            .history_summaries()
            .map_err(|e| e.to_string())?
            .is_empty());
        let tag = f
            .port
            .submit_history_eligible(&origin, Priority::Interactive, "ordinary synthetic", &[])
            .map_err(|e| e.to_string())?;
        assert!(f
            .port
            .history_summaries()
            .map_err(|e| e.to_string())?
            .is_empty());
        let prepared = f.next().map_err(|e| e.to_string())?;
        drop(
            f.port
                .begin_native_call(&prepared)
                .map_err(|e| e.to_string())?,
        );
        let summary = |port: &OutputPort| -> Result<HistorySummary, String> {
            port.history_summaries()
                .map_err(|e| e.to_string())?
                .last()
                .copied()
                .ok_or("history".into())
        };
        assert_eq!(summary(&f.port)?.stage, HistoryStage::Attempted);
        assert!(!summary(&f.port)?.started);
        assert_eq!(
            f.port.callback(tag, NativeEvent::Accepted),
            Ok(CallbackDisposition::Current)
        );
        assert!(summary(&f.port)?.accepted);
        assert!(!summary(&f.port)?.started);
        assert_eq!(
            f.port.callback(tag, NativeEvent::Started),
            Ok(CallbackDisposition::Current)
        );
        assert_eq!(summary(&f.port)?.stage, HistoryStage::Started);
        assert!(summary(&f.port)?.started);
        f.port.control().interrupt().map_err(|e| e.to_string())?;
        assert_eq!(
            f.port.callback(tag, NativeEvent::Cancelled),
            Ok(CallbackDisposition::StaleRetired)
        );
        assert_eq!(summary(&f.port)?.stage, HistoryStage::Cancelled);
        assert!(summary(&f.port)?.stale_terminal);
        assert_eq!(
            f.port
                .history_item_text(tag)
                .map_err(|e| e.to_string())?
                .as_str(),
            "ordinary synthetic"
        );
        // No text in the Debug representation of diagnostic summaries.
        assert!(!format!(
            "{:?}",
            f.port.history_summaries().map_err(|e| e.to_string())?
        )
        .contains("ordinary synthetic"));
        Ok(())
    }

    #[tokio::test]
    async fn history_clear_and_default_exclusion_prevent_recreation_and_recursion(
    ) -> Result<(), String> {
        let mut f = Fixture::new()?;
        f.port
            .set_history_enabled(true)
            .map_err(|e| e.to_string())?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let pending = f
            .port
            .submit_history_eligible(&origin, Priority::Interactive, "pending old", &[])
            .map_err(|e| e.to_string())?;
        f.port.clear_history().map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        drop(
            f.port
                .begin_native_call(&prepared)
                .map_err(|e| e.to_string())?,
        );
        assert_eq!(
            f.port.callback(pending, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        let tag = f
            .port
            .submit_history_eligible(&origin, Priority::Interactive, "history item", &[])
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        drop(
            f.port
                .begin_native_call(&prepared)
                .map_err(|e| e.to_string())?,
        );
        assert_eq!(
            f.port.history_summaries().map_err(|e| e.to_string())?.len(),
            1
        );
        f.port
            .set_history_enabled(false)
            .map_err(|e| e.to_string())?;
        f.port
            .set_history_enabled(true)
            .map_err(|e| e.to_string())?;
        assert_eq!(
            f.port.callback(tag, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        assert!(f.port.history_item_text(tag).is_err());
        let viewer = f
            .port
            .submit(&origin, Priority::Interactive, "history viewer")
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        drop(
            f.port
                .begin_native_call(&prepared)
                .map_err(|e| e.to_string())?,
        );
        assert_eq!(
            f.port.callback(viewer, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        assert!(f
            .port
            .history_summaries()
            .map_err(|e| e.to_string())?
            .is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn history_cannot_record_revoked_pending_output_or_unclassified_capture(
    ) -> Result<(), String> {
        let mut f = Fixture::new()?;
        f.port
            .set_history_enabled(true)
            .map_err(|e| e.to_string())?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let tag = f
            .port
            .submit_history_eligible(&origin, Priority::Interactive, "synthetic old", &[])
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        f.sink.document_epoch().advance();
        assert!(matches!(
            f.port.begin_native_call(&prepared),
            Err(ErrorCode::CancelledBeforeDispatch)
        ));
        assert_eq!(
            f.port.callback(tag, NativeEvent::Cancelled),
            Ok(CallbackDisposition::StaleRetired)
        );
        assert!(f
            .port
            .history_summaries()
            .map_err(|e| e.to_string())?
            .is_empty());
        for sensitivity in [
            Sensitivity::Sensitive,
            Sensitivity::Protected,
            Sensitivity::Unknown,
        ] {
            let mut f = Fixture::new()?;
            f.port
                .set_history_enabled(true)
                .map_err(|e| e.to_string())?;
            let mut metadata = f.metadata(SourceSequence::FIRST);
            metadata.sensitivity = sensitivity;
            let envelope = crate::events::LiveEnvelope::new(
                f.sink.live_generation().ok_or("generation")?,
                metadata,
                okur_core::event::AccessibilityEvent::AppNotification {
                    text: "SYNTHETIC_PRIVATE_CANARY".into(),
                    politeness: okur_core::event::Politeness::Assertive,
                    app: None,
                },
            );
            // C1 allows Sensitive envelopes; W2 is deliberately stricter
            // for all non-ordinary output. Preserve the frozen C1 contract.
            if sensitivity == Sensitivity::Sensitive {
                assert!(envelope.is_ok());
            } else {
                assert!(matches!(envelope, Err(ErrorCode::Protected)));
            }
            let old = f
                .origin(SourceSequence::FIRST)
                .await
                .map_err(|e| e.to_string())?;
            let mut changed = f.context;
            changed.sensitivity = sensitivity;
            let generation = f.sink.live_generation().ok_or("generation")?;
            let publication = f.sink.publish_live_contexts(generation, &[changed]);
            if sensitivity == Sensitivity::Sensitive {
                let generation = publication.map_err(|e| e.to_string())?;
                f.sink
                    .register_live_source(generation, f.source)
                    .map_err(|e| e.to_string())?;
                f.ready()?;
            } else {
                // Protected and Unknown fail closed at C1 context
                // publication and invalidate existing authority.
                assert_eq!(publication, Err(ErrorCode::Protected));
            }
            assert!(f.admission.output_capture_lease(f.source).is_none());
            assert!(matches!(
                f.port.begin_observation(
                    f.source,
                    SourceSequence::FIRST.checked_next().ok_or("sequence")?
                ),
                Err(ErrorCode::Stale)
            ));
            assert_eq!(
                f.port
                    .submit_history_eligible(&old, Priority::Interactive, "synthetic stale", &[]),
                Err(ErrorCode::Stale)
            );
            assert!(f
                .port
                .history_summaries()
                .map_err(|e| e.to_string())?
                .is_empty());
        }
        Ok(())
    }

    #[tokio::test]
    async fn history_rejects_protected_unknown_and_evicts_with_utf8_bound() -> Result<(), String> {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        f.port
            .set_history_enabled(true)
            .map_err(|e| e.to_string())?;
        for sensitivity in [
            Sensitivity::Sensitive,
            Sensitivity::Protected,
            Sensitivity::Unknown,
        ] {
            let mut invalid = origin.clone();
            invalid.identity.sensitivity = sensitivity;
            assert_eq!(
                f.port.submit_history_eligible(
                    &invalid,
                    Priority::Interactive,
                    "PRIVATE_CANARY",
                    &[]
                ),
                Err(ErrorCode::Protected)
            );
        }
        assert!(f
            .port
            .history_summaries()
            .map_err(|e| e.to_string())?
            .is_empty());
        let text = format!("{}😀", "x".repeat(MAX_HISTORY_TEXT - 1));
        let mut first = None;
        for _ in 0..(MAX_HISTORY_ENTRIES + 5) {
            let tag = f
                .port
                .submit_history_eligible(&origin, Priority::Interactive, &text, &[])
                .map_err(|e| e.to_string())?;
            first.get_or_insert(tag);
            let prepared = f.next().map_err(|e| e.to_string())?;
            drop(
                f.port
                    .begin_native_call(&prepared)
                    .map_err(|e| e.to_string())?,
            );
            assert_eq!(
                f.port.callback(tag, NativeEvent::Completed),
                Ok(CallbackDisposition::Current)
            );
            let kept = f.port.history_item_text(tag).map_err(|e| e.to_string())?;
            assert_eq!(kept.as_str().len(), MAX_HISTORY_TEXT - 1);
        }
        assert!(f.port.history_item_text(first.ok_or("first")?).is_err());
        let ledger = f.port.ledger().map_err(|e| e.to_string())?;
        assert!(ledger.history.items.len() <= MAX_HISTORY_ENTRIES);
        assert!(ledger.history.charged <= MAX_HISTORY_BYTES);
        assert_eq!(
            ledger.history.charged,
            ledger
                .history
                .items
                .iter()
                .map(|item| HISTORY_ITEM_CHARGE + item.text.len())
                .sum::<usize>()
        );
        assert!(ledger
            .history
            .items
            .iter()
            .all(|item| item.summary.truncated && !item.text.contains("PRIVATE_CANARY")));
        Ok(())
    }

    #[tokio::test]
    async fn explicit_interrupt_retires_reading_but_preserves_independent_alerts(
    ) -> Result<(), String> {
        use std::sync::atomic::AtomicUsize;
        use std::task::Wake;
        struct Counter(AtomicUsize);
        impl Wake for Counter {
            fn wake(self: Arc<Self>) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }

        let mut f = Fixture::new()?;
        let reading = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let active = f
            .port
            .submit_marked(
                &reading,
                Priority::Reading,
                "read active",
                &[SpeechMark {
                    id: 1,
                    byte_offset: 0,
                }],
            )
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        let native = f
            .port
            .begin_native_call(&prepared)
            .map_err(|e| e.to_string())?;
        assert_eq!(
            f.port.callback(active, NativeEvent::Started),
            Ok(CallbackDisposition::Current)
        );
        let queued = f
            .port
            .submit(&reading, Priority::Reading, "read queued")
            .map_err(|e| e.to_string())?;
        let s2 = SourceSequence::FIRST.checked_next().ok_or("sequence")?;
        let s3 = s2.checked_next().ok_or("sequence")?;
        let s4 = s3.checked_next().ok_or("sequence")?;
        let a = f.origin(s2).await.map_err(|e| e.to_string())?;
        let b = f.origin(s3).await.map_err(|e| e.to_string())?;
        let focus = f.origin(s4).await.map_err(|e| e.to_string())?;
        let one = f
            .port
            .submit(&a, Priority::Critical, "identical alert")
            .map_err(|e| e.to_string())?;
        let two = f
            .port
            .submit(&b, Priority::Critical, "identical alert")
            .map_err(|e| e.to_string())?;
        let control = f.port.control();
        let counter = Arc::new(Counter(AtomicUsize::new(0)));
        let waker = Waker::from(counter.clone());
        control.register_cancel_waker(&waker);
        let epoch = control.epoch();
        let next = f
            .port
            .submit_interrupting_reading(&focus, Priority::Interactive, "focus")
            .map_err(|e| e.to_string())?;
        assert_eq!(control.epoch(), epoch);
        assert_eq!(counter.0.load(Ordering::Relaxed), 1);
        {
            let held = f.port.ledger().map_err(|e| e.to_string())?;
            assert!(control.cancellation_requested(active));
            assert!(!control.cancellation_requested(one));
            assert!(!held.entries.iter().any(|e| e.tag == queued));
            assert_eq!(held.entries.len(), 4);
        }
        assert_eq!(
            f.port.callback(active, NativeEvent::Mark(1)),
            Ok(CallbackDisposition::Stale)
        );
        assert!(f.port.take_dispatch().map_err(|e| e.to_string())?.is_none());
        drop(native);
        assert_eq!(
            f.port.callback(active, NativeEvent::Cancelled),
            Ok(CallbackDisposition::StaleRetired)
        );
        assert!(!control.cancellation_requested(active));
        for tag in [one, two, next] {
            let prepared = f.next().map_err(|e| e.to_string())?;
            assert_eq!(prepared.tag(), tag);
            let native = f
                .port
                .begin_native_call(&prepared)
                .map_err(|e| e.to_string())?;
            assert!(!control.cancellation_requested(active));
            assert!(!control.cancellation_requested(tag));
            drop(native);
            assert_eq!(
                f.port.callback(tag, NativeEvent::Completed),
                Ok(CallbackDisposition::Current)
            );
        }
        let end = f.port.accounting().map_err(|e| e.to_string())?;
        assert_eq!(
            (
                end.committed,
                end.retired,
                end.completed,
                end.interrupted,
                end.cancelled_before_dispatch
            ),
            (5, 5, 3, 1, 1)
        );
        assert_eq!(end.charged_bytes, 0);
        Ok(())
    }

    #[tokio::test]
    async fn rejected_interrupt_has_no_effect_and_prepared_reading_cannot_dispatch(
    ) -> Result<(), String> {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let reading = f
            .port
            .submit(&origin, Priority::Reading, "read")
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        let mut expired = origin.clone();
        expired.expires_at = Instant::now();
        assert_eq!(
            f.port
                .submit_interrupting_reading(&expired, Priority::Interactive, "stale"),
            Err(ErrorCode::Stale)
        );
        assert_eq!(
            f.port
                .submit_interrupting_reading(&origin, Priority::Reading, "invalid policy"),
            Err(ErrorCode::Unsupported)
        );
        {
            let ledger = f.port.ledger().map_err(|e| e.to_string())?;
            assert!(!ledger.entries.first().ok_or("entry")?.preempted);
        }
        let alert = f
            .port
            .submit_interrupting_reading(&origin, Priority::Critical, "urgent")
            .map_err(|e| e.to_string())?;
        assert!(matches!(
            f.port.begin_native_call(&prepared),
            Err(ErrorCode::CancelledBeforeDispatch)
        ));
        assert_eq!(
            f.port.callback(reading, NativeEvent::Cancelled),
            Ok(CallbackDisposition::StaleRetired)
        );
        let next = f.next().map_err(|e| e.to_string())?;
        assert_eq!(next.tag(), alert);
        let native = f.port.begin_native_call(&next).map_err(|e| e.to_string())?;
        drop(native);
        assert_eq!(
            f.port.callback(alert, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        assert_eq!(
            f.port
                .accounting()
                .map_err(|e| e.to_string())?
                .charged_bytes,
            0
        );
        Ok(())
    }

    #[tokio::test]
    async fn saturated_interrupt_admission_does_not_cancel_unrelated_output() -> Result<(), String>
    {
        let mut f = Fixture::new()?;
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let reading = f
            .port
            .submit(&origin, Priority::Reading, "active")
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        let native = f
            .port
            .begin_native_call(&prepared)
            .map_err(|e| e.to_string())?;
        let control = f.port.control();
        for _ in 0..(MAX_OUTPUTS - INTERACTIVE_RESERVED_SLOTS - 1) {
            f.port
                .submit(&origin, Priority::Critical, "independent")
                .map_err(|e| e.to_string())?;
        }
        for _ in 0..INTERACTIVE_RESERVED_SLOTS {
            f.port
                .submit(&origin, Priority::Interactive, "intentional")
                .map_err(|e| e.to_string())?;
        }
        assert_eq!(
            f.port
                .submit_interrupting_reading(&origin, Priority::Critical, "full"),
            Err(ErrorCode::Busy)
        );
        assert_eq!(
            f.port
                .submit_interrupting_reading(&origin, Priority::Interactive, "full"),
            Err(ErrorCode::Busy)
        );
        assert!(!control.cancellation_requested(reading));
        assert_eq!(
            f.port.accounting().map_err(|e| e.to_string())?.entries,
            MAX_OUTPUTS
        );
        assert_eq!(
            f.port.callback(reading, NativeEvent::Started),
            Ok(CallbackDisposition::Current)
        );
        control.interrupt().map_err(|e| e.to_string())?;
        assert!(control.cancellation_requested(reading));
        drop(native);
        assert_eq!(
            f.port.callback(reading, NativeEvent::Cancelled),
            Ok(CallbackDisposition::StaleRetired)
        );
        let end = f.port.accounting().map_err(|e| e.to_string())?;
        assert_eq!(end.committed, MAX_OUTPUTS as u64);
        assert_eq!(end.retired, end.committed);
        assert_eq!(end.charged_bytes, 0);
        Ok(())
    }

    #[tokio::test]
    async fn interrupted_producer_cannot_resume_with_old_reading_origin() -> Result<(), String> {
        let mut f = Fixture::new()?;
        let original = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let clone = original.clone();
        assert!(f
            .port
            .reading_is_current(&original)
            .map_err(|e| e.to_string())?);
        let next = SourceSequence::FIRST.checked_next().ok_or("sequence")?;
        let feedback = f.origin(next).await.map_err(|e| e.to_string())?;
        // Even an interruption with no Reading inventory must retire a
        // producer that is acquiring its next unit off the scheduler.
        let tag = f
            .port
            .submit_interrupting_reading(&feedback, Priority::Interactive, "focus")
            .map_err(|e| e.to_string())?;
        assert!(!f
            .port
            .reading_is_current(&clone)
            .map_err(|e| e.to_string())?);
        assert_eq!(
            f.port
                .submit(&original, Priority::Reading, "old continuation"),
            Err(ErrorCode::Stale)
        );
        assert_eq!(
            f.port.submit_marked(
                &clone,
                Priority::Reading,
                "old",
                &[SpeechMark {
                    id: 1,
                    byte_offset: 0
                }]
            ),
            Err(ErrorCode::Stale)
        );
        assert_eq!(
            f.port
                .submit_history_eligible(&clone, Priority::Reading, "old", &[]),
            Err(ErrorCode::Stale)
        );
        assert_eq!(
            f.port
                .submit(&feedback, Priority::Reading, "not a fresh read"),
            Err(ErrorCode::Stale)
        );
        let prepared = f.next().map_err(|e| e.to_string())?;
        drop(
            f.port
                .begin_native_call(&prepared)
                .map_err(|e| e.to_string())?,
        );
        assert_eq!(
            f.port.callback(tag, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        let fresh = f
            .origin(next.checked_next().ok_or("sequence")?)
            .await
            .map_err(|e| e.to_string())?;
        assert!(f
            .port
            .reading_is_current(&fresh)
            .map_err(|e| e.to_string())?);
        let reading = f
            .port
            .submit(&fresh, Priority::Reading, "new reading")
            .map_err(|e| e.to_string())?;
        let prepared = f.next().map_err(|e| e.to_string())?;
        drop(
            f.port
                .begin_native_call(&prepared)
                .map_err(|e| e.to_string())?,
        );
        assert_eq!(
            f.port.callback(reading, NativeEvent::Completed),
            Ok(CallbackDisposition::Current)
        );
        Ok(())
    }

    #[tokio::test]
    async fn capture_started_before_interrupt_cannot_acquire_new_reading_generation(
    ) -> Result<(), String> {
        let mut f = Fixture::new()?;
        let first = SourceSequence::FIRST;
        let capture = f
            .port
            .begin_observation(f.source, first)
            .map_err(|e| e.to_string())?;
        // Use a separate original origin for the interruption; enqueue
        // the first capture before reducing it, to preserve C1 sequence.
        let metadata = f.metadata(first);
        let envelope = crate::events::LiveEnvelope::new(
            capture.lease.generation,
            metadata,
            okur_core::event::AccessibilityEvent::AppNotification {
                text: "synthetic delayed".into(),
                politeness: okur_core::event::Politeness::Assertive,
                app: None,
            },
        )
        .map_err(|e| e.to_string())?;
        assert!(matches!(
            f.sink
                .send_live(envelope, &f.context.resolved, Some(capture.document_epoch)),
            Admission::Accepted(_)
        ));
        let mut delayed = f.receiver.recv_scoped().await.ok_or("receipt")?;
        let receipt = delayed.take_output_receipt().ok_or("receipt")?;
        let feedback = f
            .origin(first.checked_next().ok_or("sequence")?)
            .await
            .map_err(|e| e.to_string())?;
        f.port
            .submit_interrupting_reading(&feedback, Priority::Critical, "urgent")
            .map_err(|e| e.to_string())?;
        let old = capture.admitted(receipt, None).map_err(|e| e.to_string())?;
        assert_eq!(
            f.port.submit(&old, Priority::Reading, "old"),
            Err(ErrorCode::Stale)
        );
        // The delayed independent observation retains its original
        // authority for non-reading presentation, not new reading.
        assert!(f
            .port
            .submit(&old, Priority::Critical, "independent")
            .is_ok());
        Ok(())
    }

    #[tokio::test]
    async fn failed_interrupt_does_not_retire_producer_generation() -> Result<(), String> {
        let mut f = Fixture::new()?;
        let original = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let mut expired = original.clone();
        expired.expires_at = Instant::now();
        assert_eq!(
            f.port
                .submit_interrupting_reading(&expired, Priority::Critical, "old"),
            Err(ErrorCode::Stale)
        );
        assert!(f
            .port
            .reading_is_current(&original)
            .map_err(|e| e.to_string())?);
        {
            let _ledger = f.port.ledger().map_err(|e| e.to_string())?;
            f.admission.commit_reading_cut(u64::MAX);
        }
        let mut original = original;
        original.reading_generation = u64::MAX;
        assert_eq!(
            f.port
                .submit_interrupting_reading(&original, Priority::Critical, "overflow"),
            Err(ErrorCode::Fault)
        );
        assert!(f
            .port
            .reading_is_current(&original)
            .map_err(|e| e.to_string())?);
        assert_eq!(f.port.accounting().map_err(|e| e.to_string())?.committed, 0);
        Ok(())
    }

    #[tokio::test]
    async fn full_lane_emergency_and_document_revocation_are_independent() -> Result<(), String> {
        let mut f = Fixture::new()?;
        let a = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        for _ in 0..(MAX_OUTPUTS - INTERACTIVE_RESERVED_SLOTS) {
            f.port
                .submit(&a, Priority::Critical, "synthetic")
                .map_err(|e| e.to_string())?;
        }
        assert_eq!(
            f.port.submit(&a, Priority::Critical, "overflow"),
            Err(ErrorCode::Busy)
        );
        for _ in 0..INTERACTIVE_RESERVED_SLOTS {
            f.port
                .submit(&a, Priority::Interactive, "intentional")
                .map_err(|e| e.to_string())?;
        }
        assert_eq!(
            f.port.submit(&a, Priority::Critical, "overflow"),
            Err(ErrorCode::Busy)
        );
        let ledger = f.port.ledger().map_err(|e| e.to_string())?;
        let before = f.port.control().epoch();
        f.admission.emergency_control().stop();
        assert!(f.port.control().epoch() > before);
        drop(ledger);
        assert!(f.port.take_dispatch().map_err(|e| e.to_string())?.is_none());
        assert_eq!(
            f.port
                .accounting()
                .map_err(|e| e.to_string())?
                .charged_bytes,
            0
        );
        let mut f = Fixture::new()?;
        let a = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        f.sink.document_epoch().advance();
        assert_eq!(
            f.port.submit(&a, Priority::Reading, "stale document"),
            Err(ErrorCode::Stale)
        );
        Ok(())
    }

    #[tokio::test]
    async fn backend_failure_and_protected_origin_are_rejected() -> Result<(), String> {
        let mut f = Fixture::new()?;
        let mut metadata = f.metadata(SourceSequence::FIRST);
        metadata.sensitivity = Sensitivity::Protected;
        assert!(matches!(
            crate::events::LiveEnvelope::new(
                f.sink.live_generation().ok_or("generation")?,
                metadata,
                okur_core::event::AccessibilityEvent::AppNotification {
                    text: "synthetic protected canary".into(),
                    politeness: okur_core::event::Politeness::Assertive,
                    app: None,
                }
            ),
            Err(ErrorCode::Protected)
        ));
        let origin = f
            .origin(SourceSequence::FIRST)
            .await
            .map_err(|e| e.to_string())?;
        let tag = f
            .port
            .submit(&origin, Priority::Interactive, "ordinary")
            .map_err(|e| e.to_string())?;
        let dispatch = f.next().map_err(|e| e.to_string())?;
        assert_eq!(
            f.port.callback(tag, NativeEvent::Mark(1)),
            Ok(CallbackDisposition::InvalidOrder)
        );
        let dispatch = f
            .port
            .begin_native_call(&dispatch)
            .map_err(|e| e.to_string())?;
        drop(dispatch);
        assert_eq!(
            f.port.callback(tag, NativeEvent::Failed),
            Ok(CallbackDisposition::Current)
        );
        assert_eq!(
            f.admission.output_state().availability,
            OutputAvailability::Unavailable
        );
        assert_eq!(
            f.port.submit(&origin, Priority::Critical, "old"),
            Err(ErrorCode::Stale)
        );
        Ok(())
    }
}
