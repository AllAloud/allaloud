//! Narrow native fixture adapter candidate for D0/W3 review.
//! Compile in the isolated W3 example against 0321f2cc and W1-MAC's
//! 19cb1662 native seam; not included in the W1 production crate graph.
//! A caller must provide a real fixture-owned, independently established
//! original document revision and cancellation guard. AX focus/extent
//! alone is NOT a revision proof. No generic app or output authority.

// Review-only example, with no fabricated revision or native authority.
#[cfg(target_os = "macos")]
pub mod native {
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
    pub struct PreparedAxPage<'a> {
        header: DocumentPageHeader,
        acquired: AcquiredDocumentBytes,
        native: FixtureRange<'a>,
        initialized: usize,
        units: usize,
    }

    impl<'a> PreparedAxPage<'a> {
        pub fn accept(mut self, transaction: &mut DocumentTransaction) -> AxPageAcceptance<'a> {
            // Recheck the actual original owner and revision at every retry.
            // Shared credit alone is not native revision authority.
            if !self.native.current() {
                return AxPageAcceptance::Rejected(Rejection::Stale);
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
                Err(error) => return AxPageAcceptance::Rejected(error),
                Ok(()) => {}
            }
            if !self.native.current() {
                return AxPageAcceptance::Rejected(Rejection::Stale);
            }
            let Self {
                header,
                acquired,
                native,
                initialized,
                units,
            } = self;
            match transaction.accept_bytes(&header, 0, acquired) {
                PageAcceptance::Accepted(bytes) => AxPageAcceptance::Accepted(bytes),
                PageAcceptance::Retry(acquired) => AxPageAcceptance::Retry(Self {
                    header,
                    acquired,
                    native,
                    initialized,
                    units,
                }),
                PageAcceptance::Rejected(error) => AxPageAcceptance::Rejected(error),
            }
        }
    }

    impl FixtureRange<'_> {
        fn current(&self) -> bool {
            (self.original_authority)()
                && self
                    .reader
                    .verified_anchor(self.anchor.focus_generation, self.anchor.window_generation)
                    == Some(self.anchor)
                && (self.original_authority)()
        }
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
                native.range_utf16.clone(),
                (
                    scratch.get_mut(..length).ok_or(Rejection::InvalidChunk)?,
                    acquired.bytes_mut(),
                ),
                native.original_authority,
            )
            .map_err(|error| match error {
                ReaderTextError::Protected | ReaderTextError::PermissionDenied => {
                    Rejection::Protected
                }
                ReaderTextError::Stale => Rejection::Stale,
                ReaderTextError::Unsupported => Rejection::Unsupported,
                _ => Rejection::InvalidChunk,
            })?;
        // If the post-return C1 fence is contended, retain the acquired
        // allocation and original coordinates. Acceptance retries finalize
        // the initialized length without reacquiring the native range.
        if !native.current() {
            return Err(Rejection::Stale);
        }
        match acquired.validate() {
            Ok(()) | Err(Rejection::WouldBlock) => {}
            Err(error) => return Err(error),
        }
        Ok(PreparedAxPage {
            header,
            acquired,
            native,
            initialized: actual,
            units: length,
        })
    }
}

fn main() {}
