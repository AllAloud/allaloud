//! Narrow native fixture adapter candidate for D0/W3 review.
//! Compile in the isolated W3 example against 0321f2cc and W1-MAC's
//! 19cb1662 native seam; not included in the W1 production crate graph.
//! A caller must provide a real fixture-owned, independently established
//! original document revision and cancellation guard. AX focus/extent
//! alone is NOT a revision proof. No generic app or output authority.
use okur_core::semantic_contract::{
    DocumentAdmissionError as Rejection, DocumentPageAllowance, DocumentPageHeader,
    DocumentTransferKey,
};
use okur_runtime::events::document_publication::{
    AcquiredDocumentBytes, DocumentTransaction, PageAcceptance,
};
use xa11y_macos::{ReaderAnchor, ReaderSession, ReaderTextError};

pub struct FixtureRange<'a> {
    pub reader: &'a ReaderSession,
    pub pid: i32,
    pub anchor: ReaderAnchor,
    pub original_key: DocumentTransferKey,
    pub extent_utf16: usize,
    pub range_utf16: std::ops::Range<usize>,
    /// Independent fixture revision/cancellation and native privacy guard.
    /// Must not be derived from the credit itself or from matching extent.
    pub original_authority: &'a dyn Fn() -> bool,
}

/// Retain the exact header and acquired payload on WouldBlock. No reread
/// or advancement of the native continuation until shared acceptance.
pub struct PreparedAxPage {
    header: DocumentPageHeader,
    acquired: AcquiredDocumentBytes,
}

impl PreparedAxPage {
    pub fn accept(self, transaction: &mut DocumentTransaction) -> AxPageAcceptance {
        let Self { header, acquired } = self;
        match transaction.accept_bytes(&header, 0, acquired) {
            PageAcceptance::Accepted(bytes) => AxPageAcceptance::Accepted(bytes),
            PageAcceptance::Retry(acquired) => AxPageAcceptance::Retry(Self { header, acquired }),
            PageAcceptance::Rejected(error) => AxPageAcceptance::Rejected(error),
        }
    }
}

#[allow(clippy::large_enum_variant)]
pub enum AxPageAcceptance {
    Accepted(okur_runtime::events::document_publication::RetainedDocumentBytes),
    Retry(PreparedAxPage),
    Rejected(Rejection),
}

/// Acquire one exact scalar-safe range with the pinned shared credit port.
/// A native failure or split surrogate rejects the page; the consumer must
/// explicitly reslice without changing the original transfer or offset.
/// No complete/terminal success or publication is asserted here.
pub fn acquire_fixture_range(
    transaction: &DocumentTransaction,
    header: DocumentPageHeader,
    native: FixtureRange<'_>,
) -> Result<PreparedAxPage, Rejection> {
    let length = native
        .range_utf16
        .end
        .checked_sub(native.range_utf16.start)
        .filter(|n| *n > 0 && *n <= 4096)
        .ok_or(Rejection::InvalidChunk)?;
    if native.range_utf16.end > native.extent_utf16
        || header.key != native.original_key
        || !(native.original_authority)()
        || native.reader.verified_anchor(
            native.anchor.focus_generation,
            native.anchor.window_generation,
        ) != Some(native.anchor)
    {
        return Err(Rejection::Stale);
    }
    // Worst-case UTF-8 bytes per UTF-16 unit, plus shared carrier metadata.
    // Reservation includes actual fixed caller scratch. Opaque AX/CF
    // transport allocations remain unqualified; never treat this as a
    // production bounded-native-memory claim.
    let allowance =
        DocumentPageAllowance::new(0, 16 * 1024).map_err(|_| Rejection::InvalidChunk)?;
    let credit = transaction.reserve_page_with_scratch(allowance, 8192)?;
    let request = credit.request();
    if request.key != header.key
        || request.sequence != header.sequence
        || request.continuation != header.requested
        || request.scratch_bytes < 8192
    {
        return Err(Rejection::Stale);
    }
    credit.validate()?;
    let mut acquired = credit.allocate_bytes(length * 3)?;
    let mut scratch = [0u16; 4096];
    acquired.validate()?;
    let actual = native
        .reader
        .fixture_text_fragment_into(
            native.pid,
            native.anchor.focus_generation,
            native.extent_utf16,
            native.range_utf16,
            (
                scratch.get_mut(..length).ok_or(Rejection::InvalidChunk)?,
                acquired.bytes_mut(),
            ),
            native.original_authority,
        )
        .map_err(|error| match error {
            ReaderTextError::Protected | ReaderTextError::PermissionDenied => Rejection::Protected,
            ReaderTextError::Stale => Rejection::Stale,
            ReaderTextError::Unsupported => Rejection::Unsupported,
            _ => Rejection::InvalidChunk,
        })?;
    acquired.validate()?;
    if !(native.original_authority)()
        || native.reader.verified_anchor(
            native.anchor.focus_generation,
            native.anchor.window_generation,
        ) != Some(native.anchor)
    {
        return Err(Rejection::Stale);
    }
    acquired.set_reply_len(actual)?;
    // Independent exact range extent; not a general revision/coverage proof.
    if acquired.text()?.encode_utf16().count() != length {
        return Err(Rejection::InvalidChunk);
    }
    Ok(PreparedAxPage { header, acquired })
}
