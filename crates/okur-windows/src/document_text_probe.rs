//! DOC-P01 fixture-only UIA text range capability experiment.
//! UIA character units are not assumed to be UTF-16 offsets. A bounded
//! GetText request does not establish revision or complete logical coverage.
use okur_core::semantic_contract::{CancellationToken, ErrorCode};
use xa11y_windows::uia_document_range::{FixtureTextRange, RangeError, FIXTURE_RANGE_LIMIT};

pub const MAX_PROBE_UTF16: usize = FIXTURE_RANGE_LIMIT;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TextRangeObservation {
    pub utf16_units: usize,
    pub utf8_bytes: usize,
    pub unicode_scalars: usize,
}

fn check_cancel(cancel: &CancellationToken) -> Result<(), ErrorCode> {
    if cancel.is_cancelled() {
        Err(ErrorCode::Cancelled)
    } else {
        Ok(())
    }
}

fn validate_limit(limit: usize) -> Result<(), ErrorCode> {
    if limit == 0 || limit > MAX_PROBE_UTF16 {
        return Err(ErrorCode::InvalidBudget);
    }
    Ok(())
}

fn range_error(error: RangeError) -> ErrorCode {
    match error {
        RangeError::InvalidBudget => ErrorCode::InvalidBudget,
        RangeError::InvalidBoundary => ErrorCode::InvalidBoundary,
        RangeError::Partial => ErrorCode::Partial,
        RangeError::NativeFailure => ErrorCode::NativeFailure,
    }
}

fn measure_units(
    units: &[u16],
    limit: usize,
    cancel: &CancellationToken,
    verify: impl FnOnce(&[u16]) -> Result<(), ErrorCode>,
) -> Result<TextRangeObservation, ErrorCode> {
    check_cancel(cancel)?;
    if units.len() > limit {
        return Err(ErrorCode::Partial);
    }
    let mut scalars = 0usize;
    let mut utf8_bytes = 0usize;
    for scalar in char::decode_utf16(units.iter().copied()) {
        let scalar = scalar.map_err(|_| ErrorCode::InvalidBoundary)?;
        scalars += 1;
        utf8_bytes += scalar.len_utf8();
    }
    verify(units)?;
    check_cancel(cancel)?;
    Ok(TextRangeObservation {
        utf16_units: units.len(),
        utf8_bytes,
        unicode_scalars: scalars,
    })
}

/// Convert an already bounded, fixture-owned UTF-16 reply directly into
/// caller-reserved UTF-8 storage. Preflight the complete reply before
/// writing, so invalid Unicode or insufficient storage never publishes a
/// prefix. No allocation, normalization, or inferred native coordinates.
/// The caller still needs the original C1 ticket and shared credit before
/// this helper can be used in a production acquisition path.
pub fn decode_fixture_utf8(
    units: &[u16],
    output: &mut [u8],
    cancel: &CancellationToken,
) -> Result<TextRangeObservation, ErrorCode> {
    let stats = measure_units(units, MAX_PROBE_UTF16, cancel, |_| Ok(()))?;
    let destination = output
        .get_mut(..stats.utf8_bytes)
        .ok_or(ErrorCode::InvalidBudget)?;
    let mut at = 0usize;
    for scalar in char::decode_utf16(units.iter().copied()) {
        if let Err(error) = check_cancel(cancel) {
            destination.fill(0);
            return Err(error);
        }
        let Ok(scalar) = scalar else {
            destination.fill(0);
            return Err(ErrorCode::InvalidBoundary);
        };
        let end = at + scalar.len_utf8();
        let Some(span) = destination.get_mut(at..end) else {
            destination.fill(0);
            return Err(ErrorCode::InvalidBoundary);
        };
        let _ = scalar.encode_utf8(span);
        at = end;
    }
    if let Err(error) = check_cancel(cancel) {
        destination.fill(0);
        return Err(error);
    }
    Ok(stats)
}

/// Inspect a range of a caller-owned synthetic fixture. No GetText(-1),
/// lossy decoding, returned content, inferred offsets or target replacement.
/// The provider's own allocations and revision guarantees remain unqualified.
pub fn probe_fixture_text(
    range: &FixtureTextRange,
    limit: usize,
    cancel: &CancellationToken,
) -> Result<TextRangeObservation, ErrorCode> {
    probe_text_with(range, limit, cancel, |_| Ok(()))
}

fn probe_text_with(
    range: &FixtureTextRange,
    limit: usize,
    cancel: &CancellationToken,
    verify: impl FnOnce(&[u16]) -> Result<(), ErrorCode>,
) -> Result<TextRangeObservation, ErrorCode> {
    validate_limit(limit)?;
    check_cancel(cancel)?;
    // Native range requests live in xa11y, not the reader layer.
    let reply = range.read_fixture(limit).map_err(range_error)?;
    measure_units(&reply, limit, cancel, verify)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_reply_never_truncates_or_replaces_invalid_utf16() {
        let cancel = CancellationToken::new();
        assert_eq!(validate_limit(4096), Ok(()));
        assert_eq!(validate_limit(4097), Err(ErrorCode::InvalidBudget));
        assert_eq!(validate_limit(0), Err(ErrorCode::InvalidBudget));
        let units: Vec<u16> = "Aé😀e\u{301}".encode_utf16().collect();
        assert_eq!(
            measure_units(&units, 6, &cancel, |_| Ok(())),
            Ok(TextRangeObservation {
                utf16_units: 6,
                utf8_bytes: 10,
                unicode_scalars: 5
            })
        );
        assert_eq!(
            measure_units(&units, 5, &cancel, |_| Ok(())),
            Err(ErrorCode::Partial)
        );
        assert_eq!(
            measure_units(&[0xD83D], 1, &cancel, |_| Ok(())),
            Err(ErrorCode::InvalidBoundary)
        );
        assert_eq!(
            measure_units(&[0xDE00], 1, &cancel, |_| Ok(())),
            Err(ErrorCode::InvalidBoundary)
        );
        assert_eq!(
            measure_units(&units, 6, &cancel, |_| {
                let _ = cancel.cancel();
                Ok(())
            }),
            Err(ErrorCode::Cancelled)
        );
    }

    #[test]
    fn utf8_conversion_uses_only_reserved_storage() {
        let cancel = CancellationToken::new();
        let units: Vec<u16> = "Aé😀e\u{301}".encode_utf16().collect();
        let mut output = [0xCC; 20];
        let stats = decode_fixture_utf8(&units, &mut output, &cancel);
        assert_eq!(
            stats,
            Ok(TextRangeObservation {
                utf16_units: 6,
                utf8_bytes: 10,
                unicode_scalars: 5
            })
        );
        assert_eq!(output.get(..10), Some("Aé😀e\u{301}".as_bytes()));
        assert!(output
            .get(10..)
            .is_some_and(|tail| tail.iter().all(|byte| *byte == 0xCC)));

        let mut too_small = [0xCC; 9];
        assert_eq!(
            decode_fixture_utf8(&units, &mut too_small, &cancel),
            Err(ErrorCode::InvalidBudget)
        );
        assert_eq!(too_small, [0xCC; 9]);
        let mut invalid = [0xCC; 12];
        assert_eq!(
            decode_fixture_utf8(&[0x41, 0xD83D], &mut invalid, &cancel),
            Err(ErrorCode::InvalidBoundary)
        );
        assert_eq!(invalid, [0xCC; 12]);
        let _ = cancel.cancel();
        assert_eq!(
            decode_fixture_utf8(&units, &mut output, &cancel),
            Err(ErrorCode::Cancelled)
        );
    }

    /// Private native EDIT window on a separate message-pumping thread.
    #[test]
    fn native_uia_edit_bounded_range() -> Result<(), Box<dyn std::error::Error>> {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{mpsc, Arc};
        use std::time::Duration;
        use windows::core::{w, PCWSTR};
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, DispatchMessageW, PeekMessageW, TranslateMessage,
            ES_MULTILINE, MSG, PM_REMOVE, WINDOW_EX_STYLE, WINDOW_STYLE, WS_POPUP,
        };
        let expected: String = (0..2049)
            .flat_map(|i| [char::from(b'a' + (i % 23) as u8), 'é', '😀', 'e', '\u{301}'])
            .collect();
        let wide: Vec<u16> = expected.encode_utf16().chain(std::iter::once(0)).collect();
        let stop = Arc::new(AtomicBool::new(false));
        let native_stop = stop.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        let worker = std::thread::spawn(move || {
            // SAFETY: standard control, hidden private window on its owner thread.
            let window = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("EDIT"),
                    PCWSTR(wide.as_ptr()),
                    WS_POPUP | WINDOW_STYLE(ES_MULTILINE as u32),
                    0,
                    0,
                    200,
                    200,
                    None,
                    None,
                    None,
                    None,
                )
            };
            let Ok(window) = window else {
                let _ = tx.send(None);
                return;
            };
            if tx.send(Some(window.0 as usize)).is_ok() {
                let mut message = MSG::default();
                while !native_stop.load(Ordering::Acquire) {
                    // SAFETY: pump this thread's own queue.
                    unsafe {
                        for _ in 0..64 {
                            if !PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                                break;
                            }
                            let _ = TranslateMessage(&message);
                            DispatchMessageW(&message);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            // SAFETY: this thread owns the fixture window.
            let _ = unsafe { DestroyWindow(window) };
        });
        struct Fixture(Arc<AtomicBool>, Option<std::thread::JoinHandle<()>>);
        impl Drop for Fixture {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Release);
                if let Some(worker) = self.1.take() {
                    let deadline = std::time::Instant::now() + Duration::from_secs(2);
                    while !worker.is_finished() && std::time::Instant::now() < deadline {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    if worker.is_finished() {
                        let _ = worker.join();
                    }
                }
            }
        }
        let _fixture = Fixture(stop, Some(worker));
        let window = rx
            .recv_timeout(Duration::from_secs(5))?
            .ok_or(ErrorCode::NativeFailure)?;
        let _apartment = crate::com::Mta::enter()?;
        let uia = crate::uia_capture::automation_within(1000, 1000)?;
        let document = FixtureTextRange::open(&uia, HWND(window as *mut _)).map_err(range_error)?;
        let cancel = CancellationToken::new();
        assert_eq!(
            probe_fixture_text(&document, MAX_PROBE_UTF16, &cancel),
            Err(ErrorCode::Partial)
        );

        // Native endpoints, not an invented numeric offset. Independently
        // compare every UTF-16 unit with the fixture's original oracle.
        // A logical field spans many reads, no reconstructed reader copy.
        let expected_units: Vec<u16> = expected.encode_utf16().collect();
        let mut remainder = document;
        let mut covered = 0usize;
        let mut covered_utf8 = 0usize;
        let mut largest_reply = 0usize;
        let mut reslices = 0usize;
        let mut pages = 0usize;
        let clock = std::time::Instant::now();
        while !remainder.is_empty().map_err(range_error)? {
            check_cancel(&cancel)?;
            let mut requested_units = 1024;
            let (observed, next) = loop {
                check_cancel(&cancel)?;
                let (prefix, next) = remainder
                    .split_prefix(requested_units)
                    .map_err(range_error)?;
                check_cancel(&cancel)?;
                let result = probe_text_with(&prefix, 4096, &cancel, |units| {
                    let end = covered
                        .checked_add(units.len())
                        .ok_or(ErrorCode::InvalidBoundary)?;
                    if units.is_empty() || expected_units.get(covered..end) != Some(units) {
                        return Err(ErrorCode::Stale);
                    }
                    let mut scratch = [0u8; MAX_PROBE_UTF16 * 3];
                    let decoded = decode_fixture_utf8(units, &mut scratch, &cancel)?;
                    let utf8_end = covered_utf8
                        .checked_add(decoded.utf8_bytes)
                        .ok_or(ErrorCode::InvalidBoundary)?;
                    if expected.as_bytes().get(covered_utf8..utf8_end)
                        != scratch.get(..decoded.utf8_bytes)
                    {
                        return Err(ErrorCode::Stale);
                    }
                    Ok(())
                });
                match result {
                    Ok(observed) => break (observed, next),
                    // No native successor was committed. Reslice at the
                    // original endpoint, never discard a surrogate or suffix.
                    Err(ErrorCode::InvalidBoundary | ErrorCode::Partial) if requested_units > 1 => {
                        requested_units /= 2;
                        reslices += 1;
                    }
                    Err(error) => return Err(error.into()),
                }
            };
            covered = covered
                .checked_add(observed.utf16_units)
                .ok_or(ErrorCode::InvalidBoundary)?;
            covered_utf8 = covered_utf8
                .checked_add(observed.utf8_bytes)
                .ok_or(ErrorCode::InvalidBoundary)?;
            largest_reply = largest_reply.max(observed.utf16_units);
            pages += 1;
            // Strict bound derived from fixture's extent, not production limit.
            assert!(pages <= expected_units.len());
            remainder = next;
        }
        assert_eq!(covered, expected_units.len());
        assert_eq!(covered_utf8, expected.len());
        assert!(largest_reply <= MAX_PROBE_UTF16);
        assert!(pages > 1);
        println!(
            "DOC-P01 UIA fixture full coverage: units={covered} utf8_bytes={covered_utf8} pages={pages} largest_reply_units={largest_reply} reslices={reslices} elapsed_us={}",
            clock.elapsed().as_micros()
        );
        let _ = cancel.cancel();
        assert_eq!(
            probe_fixture_text(&remainder, 64, &cancel),
            Err(ErrorCode::Cancelled)
        );
        Ok(())
    }
}
