//! Bounded history of the SAME exclusive plain-field publication. No task,
//! transport, independent budget or action authority. Recovery uses a fresh
//! original-revision numeric field query, never the consumed page token.
use super::*;
mod logical_unit;
pub use logical_unit::*;
use okur_core::semantic_contract::{DocumentTextFragment, FragmentCoordinate, ScopeState};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlainFragmentExtent {
    pub object: ObjectRef,
    pub utf8_start: u64,
    pub utf8_bytes: usize,
    pub coordinate: FragmentCoordinate,
    pub last: bool,
}

#[derive(Clone, Copy)]
pub(super) struct FragmentCheckpoint {
    extent: PlainFragmentExtent,
    digest: [u8; 32],
}
impl FragmentCheckpoint {
    pub(super) fn new(fragment: &DocumentTextFragment<'_>) -> Self {
        Self {
            extent: PlainFragmentExtent {
                object: fragment.object,
                utf8_start: fragment.utf8_start,
                utf8_bytes: fragment.text.len(),
                coordinate: fragment.coordinate,
                last: fragment.last,
            },
            digest: Sha256::digest(fragment.text.as_bytes()).into(),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct PieceCheckpoint {
    pub(super) fragment: FragmentCheckpoint,
    pub(super) consumed: usize,
    pub(super) output_bytes: usize,
    pub(super) stream: PlainParagraphStream,
    pub(super) words: WordBoundaryStream,
}

pub(super) fn digest_content(text: &str, words: &[(u64, u64)]) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update((text.len() as u64).to_le_bytes());
    digest.update(text.as_bytes());
    for (start, end) in words {
        digest.update(start.to_le_bytes());
        digest.update(end.to_le_bytes());
    }
    digest.finalize().into()
}

struct Entry {
    descriptor: PlainPieceDescriptor,
    checkpoint: PieceCheckpoint,
    digest: [u8; 32],
    words_start: u64,
    words_end: u64,
    normalized_end: u64,
    resident: Option<Arc<PublishedPlainPiece>>,
}

pub(super) struct PlainHistory {
    entries: Vec<Entry>,
    capacity: usize,
    serial: u64,
    demand: Option<PlainRefetchRequest>,
    _lease: CacheLease,
}
impl PlainHistory {
    pub(super) fn new(
        state: &Arc<TransferState>,
        capacity: usize,
    ) -> Result<Option<Self>, Rejection> {
        if capacity == 0 {
            return Ok(None);
        }
        if capacity > 256 {
            return Err(Rejection::InvalidChunk);
        }
        let bytes = capacity
            .checked_mul(std::mem::size_of::<Entry>())
            .and_then(|n| n.checked_add(32))
            .ok_or(Rejection::InvalidChunk)?;
        let lease = CacheBudget::reserve(&state._lease.0, bytes)?;
        let mut entries = Vec::new();
        entries
            .try_reserve_exact(capacity)
            .map_err(|_| Rejection::WouldBlock)?;
        if entries.capacity() != capacity {
            return Err(Rejection::InvalidChunk);
        }
        Ok(Some(Self {
            entries,
            capacity,
            serial: 0,
            demand: None,
            _lease: lease,
        }))
    }
    pub(super) fn can_append(&self) -> bool {
        self.demand.is_none() && self.entries.len() < self.capacity
    }
    pub(super) fn append(
        &mut self,
        piece: &Arc<PublishedPlainPiece>,
        words_start: u64,
    ) -> Result<(), Rejection> {
        if !self.can_append() {
            return Err(Rejection::WouldBlock);
        }
        let checkpoint = piece.checkpoint.ok_or(Rejection::InvalidChunk)?;
        self.entries.push(Entry {
            descriptor: piece.descriptor,
            checkpoint,
            digest: piece.digest,
            words_start,
            words_end: words_start
                .checked_add(piece.words.len() as u64)
                .ok_or(Rejection::InvalidChunk)?,
            normalized_end: piece
                .descriptor
                .utf8_start
                .checked_add(piece.text.len() as u64)
                .ok_or(Rejection::InvalidChunk)?,
            resident: Some(piece.clone()),
        });
        Ok(())
    }
}

/// Missing history is explicit even if a later end receipt establishes totals.
#[allow(clippy::large_enum_variant)]
pub enum PlainHistoryLookup {
    Resident(Arc<PublishedPlainPiece>),
    Demand(PlainPieceDescriptor),
    Unknown,
}

/// Logical lookup coordinates for the restricted plain-field history.
/// LineEnd and Word locate the closing metadata, not the whole unit's text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlainHistoryUnit {
    Piece,
    Byte,
    LineEnd,
    Word,
}
impl PlainHistoryUnit {
    fn total(self, progress: PlainFieldProgress) -> u64 {
        match self {
            Self::Piece => progress.pieces,
            Self::Byte => progress.normalized_bytes,
            Self::LineEnd => progress.lines,
            Self::Word => progress.words,
        }
    }
}

/// Fresh numeric source query, not an acquisition page or reusable token.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlainRefetchRequest {
    key: DocumentTransferKey,
    serial: u64,
    descriptor: PlainPieceDescriptor,
    fragment: PlainFragmentExtent,
}
impl PlainRefetchRequest {
    pub fn descriptor(self) -> PlainPieceDescriptor {
        self.descriptor
    }
    pub fn fragment(self) -> PlainFragmentExtent {
        self.fragment
    }
    pub fn key(self) -> DocumentTransferKey {
        self.key
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlainRefetchObservation {
    pub source: SourceRef,
    pub before: ScopeState,
    pub after: ScopeState,
    pub permission: Permission,
    pub sensitivity: Sensitivity,
    pub extent: PlainFragmentExtent,
}

/// Real original acquisition, already charged before allocation. The
/// internal credit can never be used for forward page admission.
pub struct PlainRefetchCredit {
    request: PlainRefetchRequest,
    checkpoint: PieceCheckpoint,
    digest: [u8; 32],
    rendered: Option<Arc<PublishedPlainPiece>>,
    acquired: Option<AcquiredDocumentBytes>,
    observation: Option<PlainRefetchObservation>,
    reply_started: bool,
    initialized: bool,
    _metadata: CacheLease,
}

pub struct PendingPlainRefetch {
    request: PlainRefetchRequest,
    piece: Arc<PublishedPlainPiece>,
}

impl DocumentPlainFieldBuilder {
    fn history(&self, transaction: &DocumentTransaction) -> Result<&PlainHistory, Rejection> {
        if !Arc::ptr_eq(&self.state, &transaction.state) {
            return Err(Rejection::Stale);
        }
        self.state.validate(&self.sink)?;
        self.publication
            .as_ref()
            .and_then(|p| p.history.as_ref())
            .ok_or(Rejection::Unsupported)
    }
    fn history_mut(&mut self) -> Result<&mut PlainHistory, Rejection> {
        self.publication
            .as_mut()
            .and_then(|p| p.history.as_mut())
            .ok_or(Rejection::Unsupported)
    }
    fn lookup_history(
        &self,
        transaction: &DocumentTransaction,
        matches: impl Fn(&Entry) -> bool,
    ) -> Result<PlainHistoryLookup, Rejection> {
        let result = self
            .history(transaction)?
            .entries
            .iter()
            .find(|entry| matches(entry))
            .map_or(PlainHistoryLookup::Unknown, |entry| match &entry.resident {
                Some(pin) => PlainHistoryLookup::Resident(pin.clone()),
                None => PlainHistoryLookup::Demand(entry.descriptor),
            });
        self.state.validate(&self.sink)?;
        Ok(result)
    }
    pub fn published_piece(
        &self,
        transaction: &DocumentTransaction,
        ordinal: u64,
    ) -> Result<PlainHistoryLookup, Rejection> {
        self.lookup_history(transaction, |entry| entry.descriptor.ordinal == ordinal)
    }
    /// Word ordinal locates the piece containing its closed range, NOT
    /// necessarily all text of that word (which may span evicted pieces).
    pub fn published_word(
        &self,
        transaction: &DocumentTransaction,
        ordinal: u64,
    ) -> Result<PlainHistoryLookup, Rejection> {
        self.lookup_history(transaction, |entry| {
            entry.words_start <= ordinal && ordinal < entry.words_end
        })
    }
    /// Concatenated normalized field byte offset (no inter-line separators).
    pub fn published_byte(
        &self,
        transaction: &DocumentTransaction,
        offset: u64,
    ) -> Result<PlainHistoryLookup, Rejection> {
        self.lookup_history(transaction, |entry| {
            entry.descriptor.utf8_start <= offset && offset < entry.normalized_end
        })
    }
    /// Locate a true logical line closure, not an arbitrary fragment edge.
    pub fn published_line_end(
        &self,
        transaction: &DocumentTransaction,
        ordinal: u64,
    ) -> Result<PlainHistoryLookup, Rejection> {
        self.lookup_history(transaction, |entry| {
            entry.descriptor.line_ordinal == ordinal && entry.descriptor.line_end
        })
    }

    /// Only the independently confirmed original end can establish that a
    /// coordinate lies outside the document. In-range forgotten metadata
    /// stays Unknown; an evicted descriptor stays Demand.
    pub fn published_unit_to_end(
        &self,
        transaction: &DocumentTransaction,
        receipt: &PublishedPlainEndReceipt,
        unit: PlainHistoryUnit,
        index: u64,
    ) -> Result<Option<PlainHistoryLookup>, Rejection> {
        self.history(transaction)?;
        receipt.validate(transaction)?;
        if index >= unit.total(receipt.coverage().progress()) {
            return Ok(None);
        }
        let result = match unit {
            PlainHistoryUnit::Piece => self.published_piece(transaction, index)?,
            PlainHistoryUnit::Byte => self.published_byte(transaction, index)?,
            PlainHistoryUnit::LineEnd => self.published_line_end(transaction, index)?,
            PlainHistoryUnit::Word => self.published_word(transaction, index)?,
        };
        receipt.validate(transaction)?;
        Ok(Some(result))
    }

    pub fn evict_published_piece(&mut self, ordinal: u64) -> Option<Arc<PublishedPlainPiece>> {
        self.history_mut()
            .ok()?
            .entries
            .iter_mut()
            .find(|entry| entry.descriptor.ordinal == ordinal)?
            .resident
            .take()
    }
    pub fn forget_published_piece(&mut self, ordinal: u64) -> bool {
        let Ok(history) = self.history_mut() else {
            return false;
        };
        let Some(index) = history
            .entries
            .iter()
            .position(|entry| entry.descriptor.ordinal == ordinal && entry.resident.is_none())
        else {
            return false;
        };
        history.entries.remove(index);
        if history
            .demand
            .is_some_and(|request| request.descriptor.ordinal == ordinal)
        {
            history.demand = None;
        }
        true
    }

    /// Only a known evicted piece is recoverable. Reserve the existing
    /// actual acquisition worker, slot/bytes and scratch before native work.
    /// A single demand blocks forward publication until install or abandon.
    pub fn reserve_plain_refetch(
        &mut self,
        transaction: &DocumentTransaction,
        descriptor: PlainPieceDescriptor,
        allowance: DocumentPageAllowance,
        scratch_bytes: usize,
    ) -> Result<PlainRefetchCredit, Rejection> {
        let history = self.history(transaction)?;
        if history.demand.is_some() {
            return Err(Rejection::WouldBlock);
        }
        let entry = history
            .entries
            .iter()
            .find(|entry| entry.resident.is_none() && entry.descriptor == descriptor)
            .ok_or(Rejection::Stale)?;
        let checkpoint = entry.checkpoint;
        let digest = entry.digest;
        let fragment = checkpoint.fragment.extent;
        if !matches!(fragment.coordinate, FragmentCoordinate::Numeric { .. }) {
            return Err(Rejection::Unsupported);
        }
        let serial = history.serial.checked_add(1).ok_or(Rejection::Stale)?;
        let request = PlainRefetchRequest {
            key: self.state.key,
            serial,
            descriptor,
            fragment,
        };
        let metadata = CacheBudget::reserve(
            &self.state._lease.0,
            std::mem::size_of::<PlainRefetchCredit>() + 32,
        )?;
        let acquired = transaction
            .reserve_acquisition(allowance, scratch_bytes, Sequence::FIRST, None)?
            .allocate_bytes(fragment.utf8_bytes)?;
        let history = self.history_mut()?;
        history.serial = serial;
        history.demand = Some(request);
        Ok(PlainRefetchCredit {
            request,
            checkpoint,
            digest,
            rendered: None,
            acquired: Some(acquired),
            observation: None,
            reply_started: false,
            initialized: false,
            _metadata: metadata,
        })
    }

    pub fn abandon_plain_refetch(&mut self, request: PlainRefetchRequest) -> bool {
        let Ok(history) = self.history_mut() else {
            return false;
        };
        if history.demand != Some(request) {
            return false;
        }
        history.demand = None;
        true
    }

    /// Busy retains the pending owner at the caller. An abandoned/forgotten
    /// request cannot recreate the interval. No forward totals are advanced.
    pub fn install_plain_refetch(
        &mut self,
        transaction: &DocumentTransaction,
        pending: &PendingPlainRefetch,
    ) -> Result<(), Rejection> {
        pending.piece.validate(transaction)?;
        let state = self.state.clone();
        let sink = self.sink.clone();
        if !Arc::ptr_eq(&state, &transaction.state) {
            return Err(Rejection::Stale);
        }
        let history = self.history_mut()?;
        if history.demand != Some(pending.request) {
            return Err(Rejection::Stale);
        }
        let entry = history
            .entries
            .iter_mut()
            .find(|entry| {
                entry.resident.is_none() && entry.descriptor == pending.request.descriptor
            })
            .ok_or(Rejection::Stale)?;
        let live = sink.live.try_read().map_err(|_| Rejection::WouldBlock)?;
        validate_locked(&sink, &live, state.key, state.generation, state.epoch)?;
        let _commit = state.commit.try_lock().map_err(|_| Rejection::WouldBlock)?;
        if state.terminal.get().is_some() {
            return Err(Rejection::Stale);
        }
        entry.resident = Some(pending.piece.clone());
        history.demand = None;
        Ok(())
    }
}

impl PlainRefetchCredit {
    pub fn request(&self) -> PlainRefetchRequest {
        self.request
    }
    pub fn native_destination(&mut self) -> Result<(&DocumentCredit, &mut [u8]), Rejection> {
        // Once the owner reports the reply length, even an early Busy
        // must not turn the same acquisition into another native query.
        if self.reply_started {
            return Err(Rejection::Stale);
        }
        self.acquired
            .as_mut()
            .ok_or(Rejection::Stale)?
            .native_destination()
    }

    fn discard(&mut self) {
        self.rendered = None;
        self.acquired = None;
    }

    /// Mark the independently returned initialized UTF-8 length. Busy
    /// permits retrying only this length acknowledgement, not writing
    /// another reply into the original acquired destination.
    pub fn set_reply_len(&mut self, initialized: usize) -> Result<(), Rejection> {
        if self.initialized {
            return Err(Rejection::Stale);
        }
        self.reply_started = true;
        if initialized != self.request.fragment.utf8_bytes {
            self.discard();
            return Err(Rejection::Stale);
        }
        let result = self
            .acquired
            .as_mut()
            .ok_or(Rejection::Stale)?
            .set_reply_len(initialized);
        match result {
            Ok(()) => {
                self.initialized = true;
                Ok(())
            }
            Err(Rejection::WouldBlock) => Err(Rejection::WouldBlock),
            Err(reason) => {
                self.discard();
                Err(reason)
            }
        }
    }

    /// Retain the original raw reply or prepared immutable piece on Busy.
    /// The owner must still independently monitor and retire native
    /// revision/permission authority, not refresh the observation here.
    pub fn prepare(&mut self, observation: &PlainRefetchObservation) -> Result<(), Rejection> {
        let result = self.prepare_inner(observation);
        if matches!(result,Err(reason) if reason!=Rejection::WouldBlock) {
            self.discard();
        }
        result
    }

    pub fn finish(
        &mut self,
        observation: &PlainRefetchObservation,
    ) -> Result<PendingPlainRefetch, Rejection> {
        let result = (|| {
            self.prepare_inner(observation)?;
            self.acquired.as_ref().ok_or(Rejection::Stale)?.validate()?;
            let piece = self.rendered.take().ok_or(Rejection::Stale)?;
            Ok(PendingPlainRefetch {
                request: self.request,
                piece,
            })
        })();
        if !matches!(result, Err(Rejection::WouldBlock)) {
            self.discard();
        }
        result
    }

    fn prepare_inner(&mut self, observation: &PlainRefetchObservation) -> Result<(), Rejection> {
        let acquired = self.acquired.as_ref().ok_or(Rejection::Stale)?;
        if !self.initialized {
            return Err(Rejection::InvalidChunk);
        }
        if observation.permission != Permission::Granted
            || observation.sensitivity != Sensitivity::Ordinary
        {
            return Err(Rejection::Protected);
        }
        if self.observation.is_some_and(|known| known != *observation) {
            return Err(Rejection::Stale);
        }
        if observation.source != self.request.key.source
            || observation.extent != self.request.fragment
        {
            return Err(Rejection::Stale);
        }
        for resolved in [&observation.before, &observation.after] {
            self.request
                .key
                .validate(resolved, observation.sensitivity)
                .map_err(|_| Rejection::Stale)?;
        }
        self.observation = Some(*observation);
        acquired.validate()?;
        if self.rendered.is_some() {
            return Ok(());
        }
        let raw = acquired.text()?;
        if raw.len() != self.request.fragment.utf8_bytes
            || <[u8; 32]>::from(Sha256::digest(raw.as_bytes())) != self.checkpoint.fragment.digest
        {
            return Err(Rejection::Stale);
        }
        let input = raw
            .get(self.checkpoint.consumed..)
            .ok_or(Rejection::InvalidChunk)?;
        let desc = self.request.descriptor;
        // Reserve the same bounded normalizer output plus a worst-case
        // word vector before allocation, including retained owner metadata.
        let count = self
            .checkpoint
            .output_bytes
            .checked_add(2)
            .ok_or(Rejection::InvalidChunk)?;
        let charge = |text: usize, words: usize| {
            words
                .checked_mul(std::mem::size_of::<(u64, u64)>())?
                .checked_add(text)?
                .checked_add(std::mem::size_of::<PublishedPlainPiece>())?
                .checked_add(std::mem::size_of::<PendingPlainRefetch>())?
                .checked_add(128)
        };
        let bytes = charge(self.checkpoint.output_bytes, count).ok_or(Rejection::InvalidChunk)?;
        let state = acquired.credit.worker.0.clone();
        let lease = CacheBudget::reserve(&state._lease.0, bytes)?;
        let mut output = Vec::new();
        let mut words = Vec::new();
        output
            .try_reserve_exact(self.checkpoint.output_bytes)
            .map_err(|_| Rejection::WouldBlock)?;
        words
            .try_reserve_exact(count)
            .map_err(|_| Rejection::WouldBlock)?;
        if charge(output.capacity(), words.capacity()).is_none_or(|n| n > bytes) {
            return Err(Rejection::InvalidChunk);
        }
        output.resize(self.checkpoint.output_bytes, 0);
        let mut stream = self.checkpoint.stream;
        let progress = stream
            .push(input, self.request.fragment.last, &mut output)
            .map_err(|_| Rejection::InvalidChunk)?;
        let fragment_done =
            progress.consumed == input.len() && (!self.request.fragment.last || progress.finished);
        if desc.raw_start.checked_add(progress.consumed as u64) != Some(desc.raw_end)
            || progress.line_end != desc.line_end
            || progress.finished != desc.field_done
            || fragment_done != desc.fragment_done
        {
            return Err(Rejection::Stale);
        }
        output.truncate(progress.written);
        let text = String::from_utf8(output).map_err(|_| Rejection::InvalidChunk)?;
        let mut scanner = self.checkpoint.words;
        let mut overflow = false;
        scanner
            .push(&text, desc.line_end, |start, end| {
                if words.len() < words.capacity() {
                    words.push((start, end));
                } else {
                    overflow = true;
                }
            })
            .map_err(|_| Rejection::InvalidChunk)?;
        if overflow {
            return Err(Rejection::InvalidChunk);
        }
        let digest = digest_content(&text, &words);
        if digest != self.digest {
            return Err(Rejection::Stale);
        }
        let piece = Arc::new(PublishedPlainPiece {
            state,
            descriptor: desc,
            text,
            words,
            checkpoint: Some(self.checkpoint),
            digest,
            _lease: lease,
        });
        self.rendered = Some(piece);
        Ok(())
    }
}
