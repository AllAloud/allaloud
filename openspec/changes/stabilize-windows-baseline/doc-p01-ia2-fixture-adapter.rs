//! Review source for the D0-pinned DOC-P01 fixture interface (0321f2cc).
//! Place in okur-windows/examples/doc_p01_ia2_fixture_adapter.rs on the
//! D0-reviewed isolated integration revision, with the Windows seam.
//! Not part of the unmerged Windows baseline build. No production authority.
//! Caller owns the synthetic native object, original registered fixture
//! context, transaction, independent mutation journal and expected contents.
//! No synthetic C1 identity is minted here, no queue or credit ledger.

use okur_core::semantic_contract::{
    CancellationToken, ContinuationId, DocumentAdmissionError as Reject, DocumentContinuation,
    DocumentPageHeader, DocumentTransferKey, Sequence,
};
use okur_runtime::events::document_publication::{
    AcquiredDocumentBytes, DocumentCredit, DocumentTransaction, PageAcceptance,
    RetainedDocumentBytes,
};
use okur_windows::document_text_probe::decode_fixture_utf8;
use xa11y_windows::ia2::{FixtureIa2Node, Ia2RangeError};

const MAX_UNITS: usize = 4096;
const UTF8_STORAGE: usize = MAX_UNITS * 3;
// Fixture charge floor for returned BSTR storage. It is NOT a bound on
// opaque COM/provider allocations; those remain a production blocker.
pub const FIXTURE_SCRATCH_FLOOR: usize = MAX_UNITS * 2 + 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixtureError {
    Shared(Reject),
    Native(Ia2RangeError),
    Oracle,
    Cancelled,
}
impl From<Reject> for FixtureError {
    fn from(error: Reject) -> Self {
        Self::Shared(error)
    }
}
impl From<Ia2RangeError> for FixtureError {
    fn from(error: Ia2RangeError) -> Self {
        Self::Native(error)
    }
}

// One owner-local continuation, with no independent authority registry.
// The shared transaction owns actual sequence/admission/terminal state.
pub struct FixtureCursor<'a> {
    node: &'a FixtureIa2Node,
    expected: &'a [u16],
    cancel: &'a CancellationToken,
    current: &'a dyn Fn() -> bool,
    key: DocumentTransferKey,
    sequence: Sequence,
    continuation: Option<DocumentContinuation>,
    offset: usize,
    utf8_offset: usize,
    end: bool,
}

impl<'a> FixtureCursor<'a> {
    pub fn new(
        key: DocumentTransferKey,
        node: &'a FixtureIa2Node,
        expected: &'a [u16],
        cancel: &'a CancellationToken,
        current: &'a dyn Fn() -> bool,
    ) -> Self {
        Self {
            node,
            expected,
            cancel,
            current,
            key,
            sequence: Sequence::FIRST,
            continuation: None,
            offset: 0,
            utf8_offset: 0,
            end: false,
        }
    }

    pub fn coverage(&self) -> (usize, usize) {
        (self.offset, self.utf8_offset)
    }

    pub fn declared_end(&self) -> bool {
        self.end
    }
}

pub struct PendingFixturePage<'a> {
    original_node: &'a FixtureIa2Node,
    original_expected: &'a [u16],
    original_cancel: &'a CancellationToken,
    original_current: &'a dyn Fn() -> bool,
    header: DocumentPageHeader,
    original_offset: usize,
    original_utf8: usize,
    next_offset: usize,
    next_utf8: usize,
    acquired: AcquiredDocumentBytes,
}

fn check_live(cancel: &CancellationToken, current: &impl Fn() -> bool) -> Result<(), FixtureError> {
    if cancel.is_cancelled() {
        return Err(FixtureError::Cancelled);
    }
    if !current() {
        return Err(FixtureError::Shared(Reject::Stale));
    }
    Ok(())
}

/// The fixture oracle is independently generated and revision-pinned.
/// No arbitrary application content or clipboard is accessed.
/// Original native position survives any rejected fragment.
pub fn acquire_fixture_page<'a>(
    cursor: &FixtureCursor<'a>,
    credit: DocumentCredit,
) -> Result<PendingFixturePage<'a>, FixtureError> {
    let (node, expected, cancel, current) =
        (cursor.node, cursor.expected, cursor.cancel, cursor.current);
    let request = credit.request();
    if cursor.end
        || request.key != cursor.key
        || request.sequence != cursor.sequence
        || request.continuation != cursor.continuation
    {
        return Err(Reject::Stale.into());
    }
    if request.scratch_bytes < FIXTURE_SCRATCH_FLOOR || request.allowance.nodes() < 1 {
        return Err(Reject::InvalidChunk.into());
    }
    check_live(cancel, current)?;
    credit.validate()?;
    // Reserve output before any content acquisition. No growable temporary.
    let mut acquired = credit.allocate_bytes(UTF8_STORAGE)?;
    acquired.validate()?;
    let extent = usize::try_from(
        node.text_extent(|| !cancel.is_cancelled() && current() && acquired.validate().is_ok())?,
    )
    .map_err(|_| FixtureError::Oracle)?;
    if extent != expected.len() || cursor.offset > extent {
        return Err(FixtureError::Oracle);
    }
    let remaining = extent - cursor.offset;
    let mut count = remaining.min(MAX_UNITS);
    let (next_offset, stats) = loop {
        check_live(cancel, current)?;
        acquired.validate()?;
        let end = cursor
            .offset
            .checked_add(count)
            .ok_or(FixtureError::Oracle)?;
        let start_native = i32::try_from(cursor.offset).map_err(|_| FixtureError::Oracle)?;
        let end_native = i32::try_from(end).map_err(|_| FixtureError::Oracle)?;
        match node.read_utf16_range(start_native, end_native, || {
            !cancel.is_cancelled() && current() && acquired.validate().is_ok()
        }) {
            Ok(reply) => {
                check_live(cancel, current)?;
                acquired.validate()?;
                if expected.get(cursor.offset..end) != Some(&*reply) {
                    return Err(FixtureError::Oracle);
                }
                let stats = decode_fixture_utf8(&reply, acquired.bytes_mut(), cancel)
                    .map_err(|_| FixtureError::Oracle)?;
                break (end, stats);
            }
            // Fixture-only retry from the exact original offset after a
            // rejected surrogate boundary. No successor has been committed.
            Err(Ia2RangeError::InvalidBoundary) if count > 1 => count /= 2,
            Err(error) => return Err(error.into()),
        }
    };
    check_live(cancel, current)?;
    acquired.validate()?;
    acquired.set_reply_len(stats.utf8_bytes)?;
    let next_utf8 = cursor
        .utf8_offset
        .checked_add(stats.utf8_bytes)
        .ok_or(FixtureError::Oracle)?;
    let next = if next_offset == extent {
        None
    } else {
        let id = match cursor.continuation {
            Some(token) => token.id.checked_next().ok_or(Reject::InvalidChunk)?,
            None => ContinuationId::FIRST,
        };
        Some(DocumentContinuation {
            key: cursor.key,
            id,
            // Explicit IA2 numeric range, not a fabricated opaque token.
            native_range: None,
        })
    };
    Ok(PendingFixturePage {
        original_node: node,
        original_expected: expected,
        original_cancel: cancel,
        original_current: current,
        header: DocumentPageHeader {
            key: cursor.key,
            sequence: cursor.sequence,
            requested: cursor.continuation,
            next,
        },
        original_offset: cursor.offset,
        original_utf8: cursor.utf8_offset,
        next_offset,
        next_utf8,
        acquired,
    })
}

#[allow(clippy::large_enum_variant)]
pub enum FixtureAcceptance<'a> {
    Accepted(RetainedDocumentBytes),
    Retry(PendingFixturePage<'a>),
    Rejected(FixtureError),
}

/// No provider read on retry. Commit the native cursor only when the
/// shared consumer accepts this exact original page. End here is merely
/// a declared field extent, never Complete or a usable document install.
pub fn accept_fixture_page<'a>(
    transaction: &mut DocumentTransaction,
    cursor: &mut FixtureCursor<'a>,
    pending: PendingFixturePage<'a>,
) -> FixtureAcceptance<'a> {
    if let Err(error) = check_live(cursor.cancel, cursor.current) {
        return FixtureAcceptance::Rejected(error);
    }
    if cursor.end
        || !std::ptr::eq(cursor.node, pending.original_node)
        || !std::ptr::eq(cursor.expected, pending.original_expected)
        || !std::ptr::eq(cursor.cancel, pending.original_cancel)
        || !std::ptr::eq(cursor.current, pending.original_current)
        || cursor.key != pending.header.key
        || cursor.sequence != pending.header.sequence
        || cursor.continuation != pending.header.requested
        || cursor.offset != pending.original_offset
        || cursor.utf8_offset != pending.original_utf8
    {
        return FixtureAcceptance::Rejected(Reject::Stale.into());
    }
    let next_sequence = if pending.header.next.is_some() {
        let Some(sequence) = cursor.sequence.checked_next() else {
            return FixtureAcceptance::Rejected(Reject::InvalidChunk.into());
        };
        sequence
    } else {
        cursor.sequence
    };
    let PendingFixturePage {
        original_node,
        original_expected,
        original_cancel,
        original_current,
        header,
        original_offset,
        original_utf8,
        next_offset,
        next_utf8,
        acquired,
    } = pending;
    match transaction.accept_bytes(&header, 1, acquired) {
        PageAcceptance::Accepted(bytes) => {
            cursor.offset = next_offset;
            cursor.utf8_offset = next_utf8;
            cursor.continuation = header.next;
            cursor.sequence = next_sequence;
            cursor.end = header.next.is_none();
            FixtureAcceptance::Accepted(bytes)
        }
        PageAcceptance::Retry(acquired) => FixtureAcceptance::Retry(PendingFixturePage {
            original_node,
            original_expected,
            original_cancel,
            original_current,
            header,
            original_offset,
            original_utf8,
            next_offset,
            next_utf8,
            acquired,
        }),
        PageAcceptance::Rejected(reason) => FixtureAcceptance::Rejected(reason.into()),
    }
}

// The W3/D0 fixture harness supplies the actual registered bounded sink.
// Do not create a fake unbounded EventSink merely to make a demo pass.
fn main() {}
