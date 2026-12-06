//! Content-free original native target and clipboard feedback evidence.
//! This is a narrow legacy native-control witness, not C0 object authority.
//! Virtual/browser fields sharing a HWND have no proof here and remain silent.
use okur_runtime::EventSink;
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::{HGLOBAL, HWND, LPARAM, WPARAM},
    System::{
        DataExchange::{
            CloseClipboard, GetClipboardData, GetClipboardOwner, GetClipboardSequenceNumber,
            OpenClipboard,
        },
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
    },
    UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetWindowLongW,
        GetWindowThreadProcessId, SendMessageTimeoutW, GUITHREADINFO, GWL_STYLE, SMTO_ABORTIFHUNG,
    },
};

const MAX_UNITS: usize = 262_144;

fn refused(reason: &'static str) -> bool {
    tracing::debug!(reason, "clipboard feedback refused");
    false
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct NativeEditTarget {
    foreground: isize,
    focus: isize,
    process: u32,
    thread: u32,
    epoch: u64,
}

fn window(raw: isize) -> HWND {
    HWND(raw as *mut core::ffi::c_void)
}

fn window_identity(hwnd: HWND) -> Option<(u32, u32)> {
    let mut pid = 0;
    // SAFETY: read-only native structural identity query.
    let thread = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    (thread != 0 && pid != 0).then_some((pid, thread))
}

fn native_edit_class(class: &str) -> bool {
    let class = class.to_ascii_uppercase();
    matches!(
        class.as_str(),
        "EDIT" | "RICHEDIT" | "RICHEDIT20A" | "RICHEDIT20W" | "RICHEDIT50W"
    ) || [
        "WINDOWSFORMS10.EDIT.APP.",
        "WINDOWSFORMS10.RICHEDIT20A.APP.",
        "WINDOWSFORMS10.RICHEDIT20W.APP.",
        "WINDOWSFORMS10.RICHEDIT50W.APP.",
    ]
    .iter()
    .any(|prefix| class.starts_with(prefix))
}

impl NativeEditTarget {
    fn capture(events: &EventSink) -> Option<Self> {
        if events.is_closed() {
            return None;
        }
        // SAFETY: plain structural queries with initialized out-buffers.
        unsafe {
            let front = GetForegroundWindow();
            let (pid, thread) = window_identity(front)?;
            let mut info = GUITHREADINFO {
                cbSize: u32::try_from(std::mem::size_of::<GUITHREADINFO>()).ok()?,
                ..Default::default()
            };
            GetGUIThreadInfo(thread, &mut info).ok()?;
            // Unlike the legacy helper, no foreground fallback for unknown focus.
            let focus = info.hwndFocus;
            let (focus_pid, focus_thread) = window_identity(focus)?;
            if info.hwndActive != front || focus_pid != pid {
                return None;
            }
            let mut class = [0u16; 128];
            let count = usize::try_from(GetClassNameW(focus, &mut class)).ok()?;
            if count == 0 || count >= class.len().saturating_sub(1) {
                return None;
            }
            let class = String::from_utf16(class.get(..count)?).ok()?;
            let style = GetWindowLongW(focus, GWL_STYLE);
            if !native_edit_class(&class) || style == 0 || style & 0x20 != 0 {
                return None;
            }
            let target = Self {
                foreground: front.0 as isize,
                focus: focus.0 as isize,
                process: pid,
                thread: focus_thread,
                epoch: events.document_epoch().current(),
            };
            (GetForegroundWindow() == front).then_some(target)
        }
    }

    fn current(self, events: &EventSink) -> bool {
        Self::capture(events) == Some(self)
    }

    fn ordinary(self) -> bool {
        // Native Edit/RichEdit password-character query, no text or out pointer.
        // Do not interpret a failed/timeout message as an ordinary field.
        const EM_GETPASSWORDCHAR: u32 = 0x00D2;
        let mut result = 0usize;
        // SAFETY: original native edit HWND, bounded read-only message.
        let sent = unsafe {
            SendMessageTimeoutW(
                window(self.focus),
                EM_GETPASSWORDCHAR,
                WPARAM(0),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                25,
                Some(&mut result),
            )
        };
        sent.0 != 0 && result == 0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ClipboardOrigin {
    target: NativeEditTarget,
    sequence: u32,
}

impl ClipboardOrigin {
    pub(crate) fn capture(events: &EventSink) -> Option<Self> {
        let target = NativeEditTarget::capture(events)?;
        // SAFETY: content-free sequence query.
        let sequence = unsafe { GetClipboardSequenceNumber() };
        (sequence != 0 && target.current(events)).then_some(Self { target, sequence })
    }

    pub(crate) fn stamp(self) -> u64 {
        u64::from(self.sequence)
    }

    pub(crate) fn verify(self, events: &EventSink, expected: &str) -> bool {
        if expected.is_empty()
            || expected.len() > MAX_UNITS * 4
            || expected.encode_utf16().count() >= MAX_UNITS
            || !self.target.current(events)
        {
            return refused("original-target-or-bounded-expectation-unavailable");
        }
        let Some(fence) = ClipboardFence::observe(self, events) else {
            return refused("original-target-sequence-or-owner-unavailable");
        };
        // The existing single-flight clipboard worker compares bounded raw
        // UTF-16 in place, never returns or logs an unrelated clipboard value.
        let events = events.clone();
        let expected = expected.to_owned();
        super::actions::read_clipboard_once(move || Some(fence.compare(&events, &expected)))
            .unwrap_or(false)
    }
}

#[derive(Clone, Copy)]
struct ClipboardFence {
    origin: ClipboardOrigin,
    owner: isize,
    sequence: u32,
    expires: Instant,
}

impl ClipboardFence {
    fn observe(origin: ClipboardOrigin, events: &EventSink) -> Option<Self> {
        if !origin.target.current(events) {
            return None;
        }
        // SAFETY: content-free clipboard ownership and generation metadata.
        let (owner, sequence) =
            unsafe { (GetClipboardOwner().ok()?, GetClipboardSequenceNumber()) };
        if sequence <= origin.sequence || window_identity(owner)?.0 != origin.target.process {
            return None;
        }
        let fence = Self {
            origin,
            owner: owner.0 as isize,
            sequence,
            expires: Instant::now() + super::actions::CLIPBOARD_WAIT,
        };
        fence.current(events).then_some(fence)
    }

    fn current(self, events: &EventSink) -> bool {
        if Instant::now() >= self.expires || !self.origin.target.current(events) {
            return false;
        }
        // SAFETY: read-only metadata; never acquire foreign clipboard content.
        unsafe {
            GetClipboardSequenceNumber() == self.sequence
                && GetClipboardOwner().ok() == Some(window(self.owner))
                && window_identity(window(self.owner))
                    .is_some_and(|(pid, _)| pid == self.origin.target.process)
        }
    }

    fn compare(self, events: &EventSink, expected: &str) -> bool {
        if !self.current(events) || !self.origin.target.ordinary() || !self.current(events) {
            return refused("protected-unknown-or-retired-original-target");
        }
        // SAFETY: the clipboard is opened and closed on this one worker.
        // Validate exact owner, target and sequence while holding its lock,
        // then compare in-place without allocating unrelated payload.
        unsafe {
            // A competing clipboard reader can transiently hold the lock.
            // Retry only read-only lock acquisition, within the original
            // deadline and exact owner/sequence. Never retry the native key.
            let mut opened = false;
            for attempt in 0..3 {
                if !self.current(events) {
                    return refused("original-fence-retired-before-open");
                }
                if OpenClipboard(None).is_ok() {
                    opened = true;
                    break;
                }
                if attempt < 2 {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            if !opened {
                return refused("clipboard-lock-busy");
            }
            let matched = (|| -> Option<bool> {
                if !self.current(events) {
                    return None;
                }
                let data = GetClipboardData(13).ok()?;
                if !self.current(events) {
                    return None;
                }
                let block = HGLOBAL(data.0);
                let size = GlobalSize(block);
                let units = size / 2;
                if units == 0 || units > MAX_UNITS || !size.is_multiple_of(2) {
                    return None;
                }
                let ptr = GlobalLock(block).cast::<u16>();
                if ptr.is_null() {
                    return None;
                }
                let raw = std::slice::from_raw_parts(ptr, units);
                let equal = exact_units(raw, expected);
                let _ = GlobalUnlock(block);
                Some(equal && self.current(events))
            })()
            .unwrap_or(false);
            let _ = CloseClipboard();
            if matched && self.current(events) {
                true
            } else {
                refused("bounded-clipboard-content-or-final-fence-mismatch")
            }
        }
    }
}

fn exact_units(raw: &[u16], expected: &str) -> bool {
    raw.iter()
        .position(|&unit| unit == 0)
        .and_then(|end| raw.get(..end))
        .is_some_and(|text| text.iter().copied().eq(expected.encode_utf16()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_clipboard_target_does_not_accept_virtual_or_unclassified_windows() {
        for class in [
            "Edit",
            "RICHEDIT50W",
            "WindowsForms10.RichEdit50W.app.0.123",
        ] {
            assert!(native_edit_class(class));
        }
        for class in [
            "Chrome_RenderWidgetHostHWND",
            "SomeEdit",
            "WindowsForms10.Window.8.app.0",
            "",
        ] {
            assert!(!native_edit_class(class));
        }
    }

    #[test]
    fn bounded_clipboard_comparison_requires_exact_terminated_utf16() {
        let mut raw: Vec<u16> = "A😀é אב".encode_utf16().collect();
        assert!(!exact_units(&raw, "A😀é אב"));
        raw.push(0);
        raw.push(42);
        assert!(exact_units(&raw, "A😀é אב"));
        assert!(!exact_units(&raw, "A😀e\u{301} אב"));
        assert!(!exact_units(&raw, "A😀é"));
        assert!(!exact_units(&[0xd800, 0], "\u{fffd}"));
    }
}
