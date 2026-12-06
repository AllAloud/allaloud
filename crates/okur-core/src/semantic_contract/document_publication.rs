//! DOC-P01 additive transfer vocabulary. The registered native owner supplies
//! identities; this module cannot establish authority or authorize output.
//! Payloads are borrowed so validation does not require another document copy.
mod coverage;
pub use coverage::*;

use super::*;

pub const DOCUMENT_PAGE_NODES: usize = 1_000;
pub const DOCUMENT_PAGE_BYTES: usize = 1024 * 1024;
pub const DOCUMENT_CACHE_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DocumentTransferKey {
    pub source: SourceRef,
    pub scope: Scope,
    pub root: RevisionRef,
    pub transfer: RequestId,
    pub source_sequence: SourceSequence,
}
impl DocumentTransferKey {
    /// The caller must obtain current from the registered owner, not the page.
    pub fn validate(self, current: &ScopeState, sensitivity: Sensitivity) -> Result<(), ErrorCode> {
        if sensitivity != Sensitivity::Ordinary {
            return Err(ErrorCode::Protected);
        }
        if self.source.session != self.scope.session
            || self.source.provider != self.scope.provider
            || !current.matches(
                self.scope,
                RequestTarget::Object(self.root.object),
                ScopeMatch::Document,
                Some(self.root),
                None,
            )
        {
            return Err(ErrorCode::Stale);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DocumentSnapshot {
    Full,
    Delta { base: RevisionRef },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DocumentBegin {
    pub key: DocumentTransferKey,
    pub snapshot: DocumentSnapshot,
    pub known_nodes: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DocumentContinuation {
    pub key: DocumentTransferKey,
    pub id: ContinuationId,
    pub native_range: Option<ProviderRangeToken>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DocumentPageHeader {
    pub key: DocumentTransferKey,
    pub sequence: Sequence,
    pub requested: Option<DocumentContinuation>,
    pub next: Option<DocumentContinuation>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DocumentTerminal {
    Complete,
    Cancelled,
    Failed(ErrorCode),
    Superseded,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DocumentAdmissionError {
    WouldBlock,
    Stale,
    InvalidChunk,
    Protected,
    Unsupported,
}

/// Logical field identity is independent of the chosen chunk boundaries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DocumentTextField {
    Name,
    Text,
    Value,
}

/// Absolute offsets in the original, unnormalized logical field. Native
/// tokens remain opaque; numeric coordinates are never invented for them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FragmentCoordinate {
    Numeric {
        unit: OffsetUnit,
        start: u64,
        end: u64,
    },
    Opaque {
        token: ProviderRangeToken,
    },
}

pub struct DocumentTextFragment<'a> {
    pub key: DocumentTransferKey,
    pub object: ObjectRef,
    pub field: DocumentTextField,
    pub utf8_start: u64,
    pub coordinate: FragmentCoordinate,
    pub text: &'a str,
    pub last: bool,
}

/// Choose a UTF-8 scalar boundary, not a grapheme boundary: combining
/// sequences may span fragments, and consumers must preserve that fact.
/// No allocation or normalization; native owners must separately bound reads.
pub fn document_fragment_prefix(text: &str, max_bytes: usize) -> Result<&str, ErrorCode> {
    let mut end = text.len().min(max_bytes);
    while !text.is_char_boundary(end) {
        end = end.checked_sub(1).ok_or(ErrorCode::InvalidBoundary)?;
    }
    if end == 0 && !text.is_empty() {
        return Err(ErrorCode::InvalidBudget);
    }
    text.get(..end).ok_or(ErrorCode::InvalidBoundary)
}

pub fn document_fragment_units(text: &str, unit: OffsetUnit) -> Result<u64, ErrorCode> {
    let count = match unit {
        OffsetUnit::Utf8Byte => text.len(),
        OffsetUnit::UnicodeScalar => text.chars().count(),
        OffsetUnit::Utf16 => text.encode_utf16().count(),
    };
    u64::try_from(count).map_err(|_| ErrorCode::InvalidBoundary)
}

/// Constant-space coverage verifier for a single logical field. Numeric
/// offsets must be contiguous, in one unit, and agree with the actual text.
/// Opaque range continuity must additionally be attested by its native owner.
pub struct DocumentFragmentCoverage {
    key: DocumentTransferKey,
    object: ObjectRef,
    field: DocumentTextField,
    utf8_end: u64,
    coordinate: FragmentCoordinate,
    finished: bool,
}

impl DocumentFragmentCoverage {
    pub fn new(
        key: DocumentTransferKey,
        object: ObjectRef,
        field: DocumentTextField,
        initial: FragmentCoordinate,
    ) -> Result<Self, ErrorCode> {
        if !object.belongs_to(key.scope) {
            return Err(ErrorCode::Stale);
        }
        if matches!(initial, FragmentCoordinate::Numeric { start, end, .. } if start != end) {
            return Err(ErrorCode::InvalidBoundary);
        }
        Ok(Self {
            key,
            object,
            field,
            utf8_end: 0,
            coordinate: initial,
            finished: false,
        })
    }

    pub fn accept(
        &mut self,
        fragment: &DocumentTextFragment<'_>,
        native_continuity_attested: bool,
    ) -> Result<(), ErrorCode> {
        if fragment.key != self.key
            || fragment.object != self.object
            || fragment.field != self.field
        {
            return Err(ErrorCode::Stale);
        }
        if self.finished
            || fragment.utf8_start != self.utf8_end
            || fragment.text.len() > DOCUMENT_PAGE_BYTES
            || (fragment.text.is_empty() && !fragment.last)
        {
            return Err(ErrorCode::InvalidBoundary);
        }
        match (self.coordinate, fragment.coordinate) {
            (
                FragmentCoordinate::Numeric { unit, end, .. },
                FragmentCoordinate::Numeric {
                    unit: next_unit,
                    start,
                    end: next_end,
                },
            ) if unit == next_unit
                && end == start
                && start.checked_add(document_fragment_units(fragment.text, unit)?)
                    == Some(next_end) => {}
            (FragmentCoordinate::Opaque { .. }, FragmentCoordinate::Opaque { .. })
                if native_continuity_attested => {}
            _ => return Err(ErrorCode::InvalidBoundary),
        }
        self.utf8_end = self
            .utf8_end
            .checked_add(document_fragment_units(
                fragment.text,
                OffsetUnit::Utf8Byte,
            )?)
            .ok_or(ErrorCode::InvalidBoundary)?;
        self.coordinate = fragment.coordinate;
        self.finished = fragment.last;
        Ok(())
    }

    pub fn is_complete(&self) -> bool {
        self.finished
    }
    pub fn utf8_end(&self) -> u64 {
        self.utf8_end
    }
}

/// A consumer-issued acquisition allowance. This value describes the maximum
/// page work; it is not itself a reservation. The runtime must own actual
/// ingress/cache leases before issuing it and retain them until ownership ends.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DocumentPageAllowance {
    nodes: usize,
    bytes: usize,
}
impl DocumentPageAllowance {
    pub fn new(nodes: usize, bytes: usize) -> Result<Self, ErrorCode> {
        if nodes > DOCUMENT_PAGE_NODES || bytes == 0 || bytes > DOCUMENT_PAGE_BYTES {
            return Err(ErrorCode::InvalidBudget);
        }
        Ok(Self { nodes, bytes })
    }

    pub fn nodes(self) -> usize {
        self.nodes
    }
    pub fn bytes(self) -> usize {
        self.bytes
    }

    pub fn accepts(self, nodes: usize, retained_bytes: usize) -> bool {
        nodes <= self.nodes && retained_bytes <= self.bytes
    }
}

/// Stable structure references use C0 identities, never replay node numbers.
/// A structural record carries an existing AOM role/state/metadata; the
/// relation is independent of transport page boundaries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DocumentNodePosition {
    pub object: ObjectRef,
    pub parent: Option<ObjectRef>,
    pub ordinal: u64,
}

/// Constant-space ordering guard. Advance only after an accepted page;
/// WouldBlock must leave this state unchanged. Provider-end verification,
/// structural/fragment coverage and atomic install remain separate gates.
pub struct DocumentPageOrder {
    key: DocumentTransferKey,
    next_sequence: Option<Sequence>,
    continuation: Option<DocumentContinuation>,
    provider_end: bool,
}

impl DocumentPageOrder {
    pub fn new(key: DocumentTransferKey) -> Self {
        Self {
            key,
            next_sequence: Some(Sequence::FIRST),
            continuation: None,
            provider_end: false,
        }
    }

    pub fn validate(&self, page: &DocumentPageHeader) -> Result<(), DocumentAdmissionError> {
        if page.key != self.key
            || page.requested.is_some_and(|token| token.key != self.key)
            || page.next.is_some_and(|token| token.key != self.key)
        {
            return Err(DocumentAdmissionError::Stale);
        }
        if self.provider_end
            || self.next_sequence != Some(page.sequence)
            || self.continuation != page.requested
            || matches!((page.requested, page.next), (Some(a), Some(b)) if a.id.get() >= b.id.get())
            || (page.next.is_some() && page.sequence.checked_next().is_none())
        {
            return Err(DocumentAdmissionError::InvalidChunk);
        }
        Ok(())
    }

    /// The caller has independently validated credit, content and authority.
    pub fn accepted(&mut self, page: &DocumentPageHeader) -> Result<(), DocumentAdmissionError> {
        self.validate(page)?;
        self.next_sequence = page.sequence.checked_next();
        self.continuation = page.next;
        self.provider_end = page.next.is_none();
        Ok(())
    }

    /// The next acquisition must use this exact consumer-issued position.
    pub fn next_page(&self) -> Option<(Sequence, Option<DocumentContinuation>)> {
        if self.provider_end {
            return None;
        }
        self.next_sequence
            .map(|sequence| (sequence, self.continuation))
    }

    /// No more pages declared by the producer. Not document completeness.
    pub fn declared_end(&self) -> bool {
        self.provider_end
    }
}
