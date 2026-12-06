//! DOC-P01 fixture-only UIA text range capability experiment.
//! UIA character units are not assumed to be UTF-16 offsets. A bounded
//! GetText request does not establish revision or complete logical coverage.
use okur_core::semantic_contract::{CancellationToken, ErrorCode};
use windows::Win32::UI::Accessibility::IUIAutomationTextRange;

pub const MAX_PROBE_UTF16: usize = 4096;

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

fn validate_limit(limit: usize) -> Result<i32, ErrorCode> {
    if limit == 0 || limit > MAX_PROBE_UTF16 {
        return Err(ErrorCode::InvalidBudget);
    }
    // A sentinel unit distinguishes a full capped reply from a short range.
    i32::try_from(limit + 1).map_err(|_| ErrorCode::InvalidBudget)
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

/// Inspect a range of a caller-owned synthetic fixture. No GetText(-1),
/// lossy decoding, returned content, inferred offsets or target replacement.
/// The provider's own allocations and revision guarantees remain unqualified.
pub fn probe_fixture_text(
    range: &IUIAutomationTextRange,
    limit: usize,
    cancel: &CancellationToken,
) -> Result<TextRangeObservation, ErrorCode> {
    probe_text_with(range, limit, cancel, |_| Ok(()))
}

fn probe_text_with(
    range: &IUIAutomationTextRange,
    limit: usize,
    cancel: &CancellationToken,
    verify: impl FnOnce(&[u16]) -> Result<(), ErrorCode>,
) -> Result<TextRangeObservation, ErrorCode> {
    let requested = validate_limit(limit)?;
    check_cancel(cancel)?;
    // SAFETY: read-only query against a valid fixture-owned native range.
    // Keep the returned BSTR owned until validation; no second text copy.
    let reply = unsafe { range.GetText(requested) }.map_err(|_| ErrorCode::NativeFailure)?;
    measure_units(&reply, limit, cancel, verify)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_reply_never_truncates_or_replaces_invalid_utf16() {
        let cancel = CancellationToken::new();
        assert_eq!(validate_limit(4096), Ok(4097));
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

    /// Private native EDIT window on a separate message-pumping thread.
    #[test]
    fn native_uia_edit_bounded_range() -> Result<(), Box<dyn std::error::Error>> {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{mpsc, Arc};
        use std::time::Duration;
        use windows::core::{w, PCWSTR};
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::Accessibility::{
            IUIAutomationTextPattern, TextPatternRangeEndpoint_End, TextPatternRangeEndpoint_Start,
            TextUnit_Character, UIA_TextPatternId,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, DispatchMessageW, PeekMessageW, TranslateMessage,
            ES_MULTILINE, MSG, PM_REMOVE, WINDOW_EX_STYLE, WINDOW_STYLE, WS_POPUP,
        };
        let expected: String = (0..8193)
            .map(|i| char::from(b'a' + (i % 23) as u8))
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
        // SAFETY: own fixture, valid COM client and read-only native queries.
        let element = unsafe { uia.ElementFromHandle(HWND(window as *mut _)) }?;
        let pattern: IUIAutomationTextPattern =
            unsafe { element.GetCurrentPatternAs(UIA_TextPatternId) }?;
        let document = unsafe { pattern.DocumentRange() }?;
        let cancel = CancellationToken::new();
        assert_eq!(
            probe_fixture_text(&document, MAX_PROBE_UTF16, &cancel),
            Err(ErrorCode::Partial)
        );
        // ASCII only: character-unit positions are not generalized to Unicode.
        for (start, length) in [(0, 64), (4096, 64), (8129, 64)] {
            // SAFETY: move only a private clone of the fixture range.
            let range = unsafe { document.Clone() }?;
            unsafe {
                range.MoveEndpointByRange(
                    TextPatternRangeEndpoint_End,
                    &range,
                    TextPatternRangeEndpoint_Start,
                )?;
                assert_eq!(
                    range.MoveEndpointByUnit(
                        TextPatternRangeEndpoint_End,
                        TextUnit_Character,
                        start + length
                    )?,
                    start + length
                );
                assert_eq!(
                    range.MoveEndpointByUnit(
                        TextPatternRangeEndpoint_Start,
                        TextUnit_Character,
                        start
                    )?,
                    start
                );
            }
            let expected_units: Vec<u16> = expected
                .get(start as usize..(start + length) as usize)
                .ok_or(ErrorCode::InvalidBoundary)?
                .encode_utf16()
                .collect();
            let observed = probe_text_with(&range, length as usize, &cancel, |units| {
                if units != expected_units.as_slice() {
                    return Err(ErrorCode::Stale);
                }
                Ok(())
            })?;
            assert_eq!(observed.utf16_units, length as usize);
            assert_eq!(observed.utf8_bytes, length as usize);
        }
        let _ = cancel.cancel();
        assert_eq!(
            probe_fixture_text(&document, 64, &cancel),
            Err(ErrorCode::Cancelled)
        );
        Ok(())
    }
}
