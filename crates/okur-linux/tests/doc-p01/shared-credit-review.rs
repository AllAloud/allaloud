// Isolated DOC-P01 Linux fixture adapter against exact W3 pin 62065fc8.
// Included only in the review branch's runtime test module so its existing
// bounded fixture constructor is available. No live provider activation.
use super::*;
use okur_core::semantic_contract::{
    CancellationToken, ContinuationId, DocumentFragmentCoverage, DocumentTextField,
    DocumentTextFragment, FragmentCoordinate, OffsetUnit, Sequence,
};
use std::ops::Range;

const EXTENT: u64 = 600_000;
const UNITS: u64 = 1024;
const OUTPUT: usize = 4096;
// Isolated fixture allowance, not a bound on unqualified native allocations.
const SCRATCH: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Witness<'a> {
    bus: &'a str,
    sender: &'a str,
    revision: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FixtureError {
    Shared(Rejection),
    Oracle,
    Cancelled,
}
impl From<Rejection> for FixtureError {
    fn from(error: Rejection) -> Self {
        Self::Shared(error)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Receipt<'a> {
    witness: Witness<'a>,
    start: u64,
    end: u64,
    initialized: usize,
}

// Test-only source contract. The source must independently attest the
// fixture's original revision and release all transient backing storage
// before returning. It cannot supply or refresh shared credit authority.
trait FixtureSource {
    // Review-only hook: bind a persistent reader to the exact original
    // noncloneable credit before converting its scratch. Historical
    // sources retain their scoped acquisition behavior.
    fn prepare_credit(&self, _credit: &mut DocumentCredit) -> Result<(), FixtureError> {
        Ok(())
    }
    fn abort_acquisition(&self) {}
    fn current(&self) -> Witness<'_>;
    fn read(
        &self,
        original: Witness<'_>,
        range: Range<u64>,
        output: &mut [u8],
        pool: DocumentScratchPool,
        current: &dyn Fn() -> bool,
    ) -> Result<Receipt<'_>, FixtureError>;
}

struct Cursor<'a> {
    source: &'a dyn FixtureSource,
    witness: Witness<'a>,
    cancel: &'a CancellationToken,
    key: DocumentTransferKey,
    sequence: Sequence,
    continuation: Option<DocumentContinuation>,
    offset: u64,
    utf8: u64,
    end: bool,
}
impl<'a> Cursor<'a> {
    fn new(
        source: &'a dyn FixtureSource,
        cancel: &'a CancellationToken,
        key: DocumentTransferKey,
    ) -> Self {
        Self {
            source,
            witness: source.current(),
            cancel,
            key,
            sequence: Sequence::FIRST,
            continuation: None,
            offset: 0,
            utf8: 0,
            end: false,
        }
    }
    fn live(&self) -> Result<(), FixtureError> {
        if self.cancel.is_cancelled() {
            return Err(FixtureError::Cancelled);
        }
        if self.source.current() != self.witness {
            return Err(Rejection::Stale.into());
        }
        Ok(())
    }
}

struct Pending<'a> {
    source: &'a dyn FixtureSource,
    witness: Witness<'a>,
    cancel: &'a CancellationToken,
    header: DocumentPageHeader,
    offset: u64,
    utf8: u64,
    next_offset: u64,
    next_utf8: u64,
    acquired: AcquiredDocumentBytes,
}

fn fixture_char(offset: u64, revision: u64) -> char {
    match offset % 4 {
        0 => '\u{05d0}',
        1 => '\u{1f642}',
        2 if revision & 1 == 1 => 'a',
        2 => 'b',
        _ => '\u{0301}',
    }
}

fn acquire<'a>(cursor: &Cursor<'a>, credit: DocumentCredit) -> Result<Pending<'a>, FixtureError> {
    let result = acquire_inner(cursor, credit);
    if result.is_err() {
        cursor.source.abort_acquisition();
    }
    result
}
fn acquire_inner<'a>(
    cursor: &Cursor<'a>,
    mut credit: DocumentCredit,
) -> Result<Pending<'a>, FixtureError> {
    let request = credit.request();
    if cursor.end
        || request.key != cursor.key
        || request.sequence != cursor.sequence
        || request.continuation != cursor.continuation
    {
        return Err(Rejection::Stale.into());
    }
    if request.scratch_bytes < SCRATCH || request.allowance.nodes() < 1 {
        return Err(Rejection::InvalidChunk.into());
    }
    cursor.live()?;
    credit.validate()?;
    let end = cursor
        .offset
        .checked_add(UNITS)
        .ok_or(FixtureError::Oracle)?
        .min(EXTENT);
    cursor.source.prepare_credit(&mut credit)?;
    let pool = credit.scratch_pool()?;
    let mut acquired = credit.allocate_bytes(OUTPUT)?;
    acquired.validate()?;
    // The callback can only fill the already charged destination. This
    // test interface does not make an opaque provider allocation bounded.
    let receipt = cursor.source.read(
        cursor.witness,
        cursor.offset..end,
        acquired.bytes_mut(),
        pool,
        &|| cursor.live().is_ok(),
    )?;
    cursor.live()?;
    acquired.validate()?;
    if receipt.witness != cursor.witness || receipt.start != cursor.offset || receipt.end != end {
        return Err(FixtureError::Oracle);
    }
    acquired.set_reply_len(receipt.initialized)?;
    let text = acquired.text()?;
    let mut offset = cursor.offset;
    for character in text.chars() {
        if offset >= end || character != fixture_char(offset, cursor.witness.revision) {
            return Err(FixtureError::Oracle);
        }
        offset = offset.checked_add(1).ok_or(FixtureError::Oracle)?;
    }
    if offset != end {
        return Err(FixtureError::Oracle);
    }
    let next_utf8 = cursor
        .utf8
        .checked_add(u64::try_from(text.len()).map_err(|_| FixtureError::Oracle)?)
        .ok_or(FixtureError::Oracle)?;
    let next = if end == EXTENT {
        None
    } else {
        let id = match cursor.continuation {
            Some(previous) => previous.id.checked_next().ok_or(Rejection::InvalidChunk)?,
            None => ContinuationId::FIRST,
        };
        Some(DocumentContinuation {
            key: cursor.key,
            id,
            native_range: None,
        })
    };
    Ok(Pending {
        source: cursor.source,
        witness: cursor.witness,
        cancel: cursor.cancel,
        header: DocumentPageHeader {
            key: cursor.key,
            sequence: request.sequence,
            requested: request.continuation,
            next,
        },
        offset: cursor.offset,
        utf8: cursor.utf8,
        next_offset: end,
        next_utf8,
        acquired,
    })
}

#[allow(clippy::large_enum_variant)]
enum Acceptance<'a> {
    Accepted(RetainedDocumentBytes),
    Retry(Pending<'a>),
    Rejected(FixtureError),
}
fn accept<'a>(
    transaction: &mut DocumentTransaction,
    cursor: &mut Cursor<'a>,
    pending: Pending<'a>,
) -> Acceptance<'a> {
    if let Err(error) = cursor.live() {
        return Acceptance::Rejected(error);
    }
    if cursor.end
        || !std::ptr::eq(cursor.source, pending.source)
        || !std::ptr::eq(cursor.cancel, pending.cancel)
        || cursor.witness != pending.witness
        || cursor.key != pending.header.key
        || cursor.sequence != pending.header.sequence
        || cursor.continuation != pending.header.requested
        || cursor.offset != pending.offset
        || cursor.utf8 != pending.utf8
    {
        return Acceptance::Rejected(Rejection::Stale.into());
    }
    let next_sequence = if pending.header.next.is_some() {
        let Some(sequence) = cursor.sequence.checked_next() else {
            return Acceptance::Rejected(Rejection::InvalidChunk.into());
        };
        sequence
    } else {
        cursor.sequence
    };
    let Pending {
        source,
        witness,
        cancel,
        header,
        offset,
        utf8,
        next_offset,
        next_utf8,
        acquired,
    } = pending;
    match transaction.accept_bytes(&header, 1, acquired) {
        PageAcceptance::Accepted(retained) => {
            cursor.offset = next_offset;
            cursor.utf8 = next_utf8;
            cursor.continuation = header.next;
            cursor.sequence = next_sequence;
            cursor.end = header.next.is_none();
            Acceptance::Accepted(retained)
        }
        PageAcceptance::Retry(acquired) => Acceptance::Retry(Pending {
            source,
            witness,
            cancel,
            header,
            offset,
            utf8,
            next_offset,
            next_utf8,
            acquired,
        }),
        PageAcceptance::Rejected(error) => Acceptance::Rejected(error.into()),
    }
}

// Controlled synthetic oracle, not an actual AT-SPI call. The independent
// native D-Bus transport probes in okur-linux qualify the lower layer.
struct Source<'a> {
    revision: std::cell::Cell<u64>,
    incarnation: std::cell::Cell<bool>,
    calls: std::cell::Cell<u64>,
    cancel_after: Option<&'a CancellationToken>,
}
impl FixtureSource for Source<'_> {
    fn current(&self) -> Witness<'_> {
        Witness {
            bus: "isolated-fixture-bus",
            sender: if self.incarnation.get() {
                ":fixture.2"
            } else {
                ":fixture.1"
            },
            revision: self.revision.get(),
        }
    }
    fn read(
        &self,
        original: Witness<'_>,
        range: Range<u64>,
        output: &mut [u8],
        _pool: DocumentScratchPool,
        current: &dyn Fn() -> bool,
    ) -> Result<Receipt<'_>, FixtureError> {
        if !current() || original != self.current() {
            return Err(Rejection::Stale.into());
        }
        self.calls.set(self.calls.get() + 1);
        let start = range.start;
        let end = range.end;
        let mut initialized = 0usize;
        for offset in range {
            // Independent fixture generator, same pattern as GIO peer.
            let value = match offset % 4 {
                0 => "א",
                1 => "🙂",
                2 if original.revision & 1 == 1 => "a",
                2 => "b",
                _ => "\u{0301}",
            };
            let next = initialized
                .checked_add(value.len())
                .ok_or(FixtureError::Oracle)?;
            output
                .get_mut(initialized..next)
                .ok_or(FixtureError::Oracle)?
                .copy_from_slice(value.as_bytes());
            initialized = next;
        }
        if let Some(cancel) = self.cancel_after {
            let _ = cancel.cancel();
        }
        Ok(Receipt {
            witness: self.current(),
            start,
            end,
            initialized,
        })
    }
}
fn allowance() -> Result<DocumentPageAllowance, ErrorCode> {
    DocumentPageAllowance::new(1, 8192)
}
fn reserve(t: &DocumentTransaction) -> Result<DocumentCredit, ErrorCode> {
    t.reserve_page_with_scratch(allowance()?, SCRATCH)
        .map_err(|_| ErrorCode::Fault)
}

#[test]
fn linux_fixture_shared_credit_full_unicode_and_retry() -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let (mut transaction, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let source = Source {
        revision: std::cell::Cell::new(1),
        incarnation: std::cell::Cell::new(false),
        calls: std::cell::Cell::new(0),
        cancel_after: None,
    };
    let cancel = CancellationToken::new();
    let mut cursor = Cursor::new(&source, &cancel, key);
    let mut coverage = DocumentFragmentCoverage::new(
        key,
        key.root.object,
        DocumentTextField::Text,
        FragmentCoordinate::Numeric {
            unit: OffsetUnit::UnicodeScalar,
            start: 0,
            end: 0,
        },
    )?;
    while !cursor.end {
        sink.publish_live_contexts(generation, &[context])?;
        let start = cursor.offset;
        let utf8 = cursor.utf8;
        let pending = acquire(&cursor, reserve(&transaction)?).map_err(|_| ErrorCode::Fault)?;
        // An actual held shared live-state lock forces Retry, not reacquisition.
        let lock = sink.live.write().map_err(|_| ErrorCode::Fault)?;
        let pending = match accept(&mut transaction, &mut cursor, pending) {
            Acceptance::Retry(pending) => pending,
            _ => return Err(ErrorCode::Fault),
        };
        assert_eq!(cursor.offset, start);
        drop(lock);
        let retained = match accept(&mut transaction, &mut cursor, pending) {
            Acceptance::Accepted(retained) => retained,
            _ => return Err(ErrorCode::Fault),
        };
        coverage.accept(
            &DocumentTextFragment {
                key,
                object: key.root.object,
                field: DocumentTextField::Text,
                utf8_start: utf8,
                coordinate: FragmentCoordinate::Numeric {
                    unit: OffsetUnit::UnicodeScalar,
                    start,
                    end: cursor.offset,
                },
                text: std::str::from_utf8(retained.bytes()).map_err(|_| ErrorCode::Fault)?,
                last: cursor.end,
            },
            false,
        )?;
        drop(retained);
    }
    assert_eq!(cursor.offset, EXTENT);
    assert_eq!(cursor.utf8, 1_350_000);
    assert_eq!(source.calls.get(), EXTENT.div_ceil(UNITS));
    assert!(coverage.is_complete());
    assert!(transaction.declared_end());
    assert!(!transaction.terminate(DocumentTerminal::Complete));
    drop(transaction);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[test]
fn linux_fixture_post_return_cancel_and_revision_rejection() -> Result<(), ErrorCode> {
    let (sink, _rx, context, generation) = fixture()?;
    let (mut transaction, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let cancelled = CancellationToken::new();
    let source = Source {
        revision: std::cell::Cell::new(1),
        incarnation: std::cell::Cell::new(false),
        calls: std::cell::Cell::new(0),
        cancel_after: Some(&cancelled),
    };
    let cursor = Cursor::new(&source, &cancelled, key);
    assert!(matches!(
        acquire(&cursor, reserve(&transaction)?),
        Err(FixtureError::Cancelled)
    ));
    assert_eq!(cursor.offset, 0);
    assert_eq!(source.calls.get(), 1);
    assert!(transaction.terminate(DocumentTerminal::Cancelled));
    drop(transaction);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    // Independent fixture registration for the next case, not reauthorization.
    let (sink, _rx, context, generation) = fixture()?;
    let (mut transaction, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let cancel = CancellationToken::new();
    let source = Source {
        revision: std::cell::Cell::new(1),
        incarnation: std::cell::Cell::new(false),
        calls: std::cell::Cell::new(0),
        cancel_after: None,
    };
    let mut cursor = Cursor::new(&source, &cancel, key);
    let pending = acquire(&cursor, reserve(&transaction)?).map_err(|_| ErrorCode::Fault)?;
    source.revision.set(2);
    assert!(matches!(
        accept(&mut transaction, &mut cursor, pending),
        Acceptance::Rejected(FixtureError::Shared(Rejection::Stale))
    ));
    assert_eq!(cursor.offset, 0);
    assert_eq!(source.calls.get(), 1);
    assert!(transaction.terminate(DocumentTerminal::Cancelled));
    drop(transaction);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}

#[test]
fn linux_fixture_original_provider_incarnation_and_shared_terminal() -> Result<(), ErrorCode> {
    // Replacement provider, identical path/extent/revision, different native owner.
    let (sink, _rx, context, generation) = fixture()?;
    let (mut transaction, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let cancel = CancellationToken::new();
    let source = Source {
        revision: std::cell::Cell::new(1),
        incarnation: std::cell::Cell::new(false),
        calls: std::cell::Cell::new(0),
        cancel_after: None,
    };
    let mut cursor = Cursor::new(&source, &cancel, key);
    let pending = acquire(&cursor, reserve(&transaction)?).map_err(|_| ErrorCode::Fault)?;
    source.incarnation.set(true);
    assert!(matches!(
        accept(&mut transaction, &mut cursor, pending),
        Acceptance::Rejected(FixtureError::Shared(Rejection::Stale))
    ));
    assert_eq!(cursor.offset, 0);
    assert_eq!(source.calls.get(), 1);
    assert!(transaction.terminate(DocumentTerminal::Superseded));
    drop(transaction);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);

    // Independent registration. A completed native result must still be
    // discarded when the shared transfer has terminally cancelled.
    let (sink, _rx, context, generation) = fixture()?;
    let (mut transaction, key) = begin(&sink, context, generation, SourceId::FIRST)?;
    let cancel = CancellationToken::new();
    let mut cursor = Cursor::new(&source, &cancel, key);
    let pending = acquire(&cursor, reserve(&transaction)?).map_err(|_| ErrorCode::Fault)?;
    assert!(transaction.terminate(DocumentTerminal::Cancelled));
    assert!(matches!(
        accept(&mut transaction, &mut cursor, pending),
        Acceptance::Rejected(FixtureError::Shared(Rejection::Stale))
    ));
    assert_eq!(cursor.offset, 0);
    assert_eq!(source.calls.get(), 2);
    drop(transaction);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    Ok(())
}
