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
use std::time::Instant;
use xa11y_macos::{ReaderAnchor, ReaderSession, ReaderTextError};

// Known fixed buffers: range UTF-16, bounded metadata UTF-16, and
// the independent revision journal's 64-byte buffer plus EOF probe.
// Conservative sum, not a claim about total stack or opaque AX/CF memory.
pub const FIXTURE_KNOWN_SCRATCH_BYTES: usize =
    4096 * std::mem::size_of::<u16>() + 128 * std::mem::size_of::<u16>() + 65;

pub struct FixtureRange<'a> {
    pub reader: &'a ReaderSession,
    pub pid: i32,
    pub anchor: ReaderAnchor,
    pub original_key: DocumentTransferKey,
    pub extent_utf16: usize,
    pub range_utf16: std::ops::Range<usize>,
    /// Independent fixture revision/cancellation witness.
    /// Must not be derived from the credit itself or from matching extent.
    /// Native root attestation is performed directly by this adapter.
    pub original_authority: &'a dyn Fn() -> bool,
    /// Lightweight privacy, original provider witness and cancellation gate
    /// at each internal native acquisition boundary. Full root attestation
    /// additionally runs before and after the native range acquisition.
    pub native_policy: &'a dyn Fn() -> bool,
}

/// Retain the exact header and acquired payload on WouldBlock. No reread
/// or advancement of the native continuation until shared acceptance.
pub struct PreparedAxPage<'a> {
    header: DocumentPageHeader,
    acquired: AcquiredDocumentBytes,
    native: FixtureRange<'a>,
    initialized: usize,
    units: usize,
    began: Instant,
}

impl<'a> PreparedAxPage<'a> {
    pub fn accept(mut self, transaction: &mut DocumentTransaction) -> AxPageAcceptance<'a> {
        // Recheck the actual original owner and revision at every retry.
        // Shared credit alone is not native revision authority.
        if !self.native.policy_current() {
            return AxPageAcceptance::Rejected(report_rejection(
                self.header,
                self.began,
                "accept-policy",
                Rejection::Stale,
            ));
        }
        let validation = self
            .acquired
            .validate()
            .and_then(|()| self.acquired.set_reply_len(self.initialized))
            .and_then(|()| {
                if self.acquired.text()?.encode_utf16().count() == self.units {
                    Ok(())
                } else {
                    Err(Rejection::InvalidChunk)
                }
            });
        match validation {
            Err(Rejection::WouldBlock) => return AxPageAcceptance::Retry(self),
            Err(error) => {
                return AxPageAcceptance::Rejected(report_rejection(
                    self.header,
                    self.began,
                    "accept-validate",
                    error,
                ))
            }
            Ok(()) => {}
        }
        if !self.native.current() {
            return AxPageAcceptance::Rejected(report_rejection(
                self.header,
                self.began,
                "accept-root",
                Rejection::Stale,
            ));
        }
        let Self {
            header,
            acquired,
            native,
            initialized,
            units,
            began,
        } = self;
        match transaction.accept_bytes(&header, 0, acquired) {
            PageAcceptance::Accepted(bytes) => AxPageAcceptance::Accepted(bytes),
            PageAcceptance::Retry(acquired) => AxPageAcceptance::Retry(Self {
                header,
                acquired,
                native,
                initialized,
                units,
                began,
            }),
            PageAcceptance::Rejected(error) => {
                AxPageAcceptance::Rejected(report_rejection(header, began, "accept-shared", error))
            }
        }
    }
}

impl FixtureRange<'_> {
    fn policy_current(&self) -> bool {
        (self.native_policy)() && (self.original_authority)()
    }

    fn current(&self) -> bool {
        if !self.policy_current() {
            return false;
        }
        let started = Instant::now();
        if let Err(stage) = self
            .reader
            .fixture_credit_root_check(self.pid, self.anchor, || self.policy_current())
        {
            eprintln!(
                "DOC-P01 native root stage={stage} elapsed_us={}",
                started.elapsed().as_micros()
            );
            return false;
        }
        self.policy_current()
    }
}

fn report_rejection(
    header: DocumentPageHeader,
    began: Instant,
    stage: &'static str,
    error: Rejection,
) -> Rejection {
    eprintln!(
        "DOC-P01 credit stage={stage} seq={} elapsed_us={} error={error:?}",
        header.sequence.get(),
        began.elapsed().as_micros()
    );
    error
}

#[allow(clippy::large_enum_variant)]
pub enum AxPageAcceptance<'a> {
    Accepted(okur_runtime::events::document_publication::RetainedDocumentBytes),
    Retry(PreparedAxPage<'a>),
    Rejected(Rejection),
}

/// Acquire one exact scalar-safe range with the pinned shared credit port.
/// A native failure or split surrogate rejects the page; the consumer must
/// explicitly reslice without changing the original transfer or offset.
/// No complete/terminal success or publication is asserted here.
pub fn acquire_fixture_range<'a>(
    transaction: &DocumentTransaction,
    header: DocumentPageHeader,
    native: FixtureRange<'a>,
) -> Result<PreparedAxPage<'a>, Rejection> {
    let began = Instant::now();
    let annotate = |stage, error| report_rejection(header, began, stage, error);
    let length = native
        .range_utf16
        .end
        .checked_sub(native.range_utf16.start)
        .filter(|n| *n > 0 && *n <= 4096)
        .ok_or(Rejection::InvalidChunk)?;
    if native.range_utf16.end > native.extent_utf16
        || header.key != native.original_key
        || !native.policy_current()
    {
        return Err(annotate("acquire-policy", Rejection::Stale));
    }
    // Worst-case UTF-8 bytes per UTF-16 unit, plus shared carrier metadata.
    // Reservation includes actual fixed caller scratch. Opaque AX/CF
    // transport allocations remain unqualified; never treat this as a
    // production bounded-native-memory claim.
    let allowance =
        DocumentPageAllowance::new(0, 16 * 1024).map_err(|_| Rejection::InvalidChunk)?;
    let credit = transaction
        .reserve_page_with_scratch(allowance, FIXTURE_KNOWN_SCRATCH_BYTES)
        .map_err(|error| annotate("reserve", error))?;
    let request = credit.request();
    if request.key != header.key
        || request.sequence != header.sequence
        || request.continuation != header.requested
        || request.scratch_bytes < FIXTURE_KNOWN_SCRATCH_BYTES
    {
        return Err(annotate("request", Rejection::Stale));
    }
    credit
        .validate()
        .map_err(|error| annotate("credit-pre", error))?;
    let mut acquired = credit
        .allocate_bytes(length * 3)
        .map_err(|error| annotate("allocate", error))?;
    let mut scratch = [0u16; 4096];
    acquired
        .validate()
        .map_err(|error| annotate("native-pre", error))?;
    let actual = native
        .reader
        .fixture_credit_text_fragment_into(
            native.pid,
            native.anchor,
            native.extent_utf16,
            native.range_utf16.clone(),
            (
                scratch.get_mut(..length).ok_or(Rejection::InvalidChunk)?,
                acquired.bytes_mut(),
            ),
            || native.policy_current(),
        )
        .map_err(|error| {
            eprintln!("DOC-P01 native range result: {error:?}");
            match error {
                ReaderTextError::Protected | ReaderTextError::PermissionDenied => {
                    Rejection::Protected
                }
                ReaderTextError::Stale
                | ReaderTextError::Unavailable
                | ReaderTextError::Missing => Rejection::Stale,
                ReaderTextError::Unsupported => Rejection::Unsupported,
                _ => Rejection::InvalidChunk,
            }
        })?;
    // If the post-return C1 fence is contended, retain the acquired
    // allocation and original coordinates. Acceptance retries finalize
    // the initialized length without reacquiring the native range.
    // Native pre/post root attestation was performed inside the same
    // reserved acquisition. Revalidate the independent witness and
    // shared credit here, then the native root at final acceptance.
    if !native.policy_current() {
        return Err(annotate("native-post-policy", Rejection::Stale));
    }
    match acquired.validate() {
        Ok(()) | Err(Rejection::WouldBlock) => {}
        Err(error) => return Err(annotate("native-post-credit", error)),
    }
    Ok(PreparedAxPage {
        header,
        acquired,
        native,
        initialized: actual,
        units: length,
        began,
    })
}
