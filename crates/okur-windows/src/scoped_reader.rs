//! Scoped native Windows acquisition for supervised sessions.
//! Verifies exact process incarnation (PID + creation FILETIME), foreground HWND
//! ownership, and pre-acquisition password/protected checks before any content read.
//! Zero desktop-wide fallback on loss of authority.
use crate::hook::target_gate::{self, TargetAuthority};
use crate::uia_bridge::native_window_text_allowed;
use okur_core::event::{AccessibilityEvent, FocusEvent, Role, TextContext};
use okur_runtime::{
    bounded_event_channel, BoundedEventIngress, BoundedEventReceiver, IngressOutcome, LatencyRing,
    LatencySummary, SessionGate, DEFAULT_EVENT_CAPACITY,
};
use std::sync::Arc;
use std::time::Instant;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetWindowTextW, GetWindowThreadProcessId,
    GUITHREADINFO,
};

const MAX_SCOPED_TEXT_CHARS: usize = 16_384;

/// Immutable process incarnation witness (PID + kernel creation timestamp).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProcessIncarnation {
    pub pid: u32,
    pub creation_time_100ns: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScopedError {
    WrongTarget,
    StaleIncarnation,
    Protected,
    Unavailable,
}

/// Content-free snapshot of a verified scoped observation.
#[derive(Clone, Debug)]
pub struct ScopedObservation {
    pub pid: u32,
    pub hwnd_raw: isize,
    pub focus_hwnd_raw: isize,
    pub window_title: String,
    pub control_class: String,
    pub is_protected: bool,
    pub text: Option<TextContext>,
    pub read_ms: u64,
}

/// Query exact kernel process creation time for `pid`.
pub fn process_incarnation(pid: u32) -> Option<ProcessIncarnation> {
    if pid == 0 {
        return None;
    }
    // SAFETY: read-only PROCESS_QUERY_LIMITED_INFORMATION handle, closed immediately.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut created = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let ok = GetProcessTimes(handle, &mut created, &mut exit, &mut kernel, &mut user).is_ok();
        let _ = CloseHandle(handle);
        if !ok {
            return None;
        }
        let ts = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
        (ts != 0).then_some(ProcessIncarnation {
            pid,
            creation_time_100ns: ts,
        })
    }
}

fn read_window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    // SAFETY: initialized stack buffer, bounded length.
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    let Ok(n) = usize::try_from(len) else {
        return String::new();
    };
    buf.get(..n)
        .map(String::from_utf16_lossy)
        .unwrap_or_default()
}

fn read_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    // SAFETY: initialized stack buffer, bounded length.
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    let Ok(n) = usize::try_from(len) else {
        return String::new();
    };
    buf.get(..n)
        .map(String::from_utf16_lossy)
        .unwrap_or_default()
}

fn is_edit_class(class: &str) -> bool {
    let upper = class.to_ascii_uppercase();
    upper.contains("EDIT") || upper.contains("RICHEDIT") || upper.contains("SCINTILLA")
}

/// Read bounded text and caret from a verified non-protected native edit HWND
/// using EM_GETSEL + WM_GETTEXTLENGTH + WM_GETTEXT. Never called on password controls.
fn read_native_edit_text(hwnd: HWND) -> Option<TextContext> {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_GETTEXT, WM_GETTEXTLENGTH};
    const EM_GETSEL: u32 = 0x00B0;

    if !native_window_text_allowed(hwnd) {
        return None;
    }
    // SAFETY: hwnd is verified non-password and belongs to the admitted target process.
    let total_len =
        unsafe { SendMessageW(hwnd, WM_GETTEXTLENGTH, Some(WPARAM(0)), Some(LPARAM(0))).0 };
    let count = usize::try_from(total_len).ok()?;
    if count > MAX_SCOPED_TEXT_CHARS {
        return None;
    }
    let mut buf = vec![0u16; count.saturating_add(1)];
    // SAFETY: buf has capacity count + 1 UTF-16 units for NUL termination.
    let copied = unsafe {
        SendMessageW(
            hwnd,
            WM_GETTEXT,
            Some(WPARAM(buf.len())),
            Some(LPARAM(buf.as_mut_ptr() as isize)),
        )
        .0
    };
    let copied_n = usize::try_from(copied).ok()?.min(count);
    let text = String::from_utf16_lossy(buf.get(..copied_n)?);

    let mut sel_start: u32 = 0;
    let mut sel_end: u32 = 0;
    // SAFETY: EM_GETSEL writes two u32 UTF-16 indices into our stack pointers.
    unsafe {
        let _ = SendMessageW(
            hwnd,
            EM_GETSEL,
            Some(WPARAM(&mut sel_start as *mut u32 as usize)),
            Some(LPARAM(&mut sel_end as *mut u32 as isize)),
        );
    }
    let start_scalar = utf16_to_scalar(&text, sel_start as usize).unwrap_or(0);
    let end_scalar = utf16_to_scalar(&text, sel_end as usize).unwrap_or(start_scalar);
    let selection = (start_scalar != end_scalar).then_some((start_scalar, end_scalar));

    // Revalidate non-password status after reading text.
    if !native_window_text_allowed(hwnd) {
        return None;
    }
    Some(TextContext {
        text,
        caret: end_scalar,
        selection,
        font: None,
        word: None,
        misspelled: Vec::new(),
        structure: None,
        line: None,
    })
}

fn utf16_to_scalar(text: &str, target_units: usize) -> Option<usize> {
    let mut units = 0usize;
    let mut scalars = 0usize;
    for ch in text.chars() {
        if units == target_units {
            return Some(scalars);
        }
        units = units.checked_add(ch.len_utf16())?;
        if units > target_units {
            return None;
        }
        scalars += 1;
    }
    (units == target_units).then_some(scalars)
}

/// Perform one strictly scoped observation of `expected` process incarnation.
/// Updates [`target_gate`] atomically so the keyboard hook fails open whenever
/// focus is protected or outside the admitted target.
pub fn observe_scoped(
    expected: ProcessIncarnation,
    require_foreground: bool,
) -> Result<ScopedObservation, ScopedError> {
    let t0 = Instant::now();
    let current = process_incarnation(expected.pid).ok_or_else(|| {
        let _ = target_gate::set(TargetAuthority::UnrelatedFailOpen);
        ScopedError::StaleIncarnation
    })?;
    if current != expected {
        let _ = target_gate::set(TargetAuthority::UnrelatedFailOpen);
        return Err(ScopedError::StaleIncarnation);
    }

    // SAFETY: read-only foreground window query.
    let fg = unsafe { GetForegroundWindow() };
    if fg.0.is_null() {
        let _ = target_gate::set(TargetAuthority::UnrelatedFailOpen);
        return Err(ScopedError::WrongTarget);
    }
    let mut fg_pid: u32 = 0;
    // SAFETY: valid out-pointer for PID.
    let fg_tid = unsafe { GetWindowThreadProcessId(fg, Some(&mut fg_pid)) };
    if require_foreground && fg_pid != expected.pid {
        let _ = target_gate::set(TargetAuthority::UnrelatedFailOpen);
        return Err(ScopedError::WrongTarget);
    }

    let mut gui = GUITHREADINFO {
        cbSize: u32::try_from(std::mem::size_of::<GUITHREADINFO>()).unwrap_or(0),
        ..GUITHREADINFO::default()
    };
    // SAFETY: cbSize is initialized; queries GUI focus HWND for target thread.
    let focus_hwnd = if fg_tid != 0 && unsafe { GetGUIThreadInfo(fg_tid, &mut gui) }.is_ok() {
        if !gui.hwndFocus.0.is_null() {
            gui.hwndFocus
        } else {
            fg
        }
    } else {
        fg
    };

    let mut focus_pid: u32 = 0;
    // SAFETY: verify focus HWND belongs to the exact target PID.
    unsafe {
        let _ = GetWindowThreadProcessId(focus_hwnd, Some(&mut focus_pid));
    }
    if focus_pid != expected.pid {
        let _ = target_gate::set(TargetAuthority::UnrelatedFailOpen);
        return Err(ScopedError::WrongTarget);
    }

    // Pre-acquisition privacy gate BEFORE reading any text or title of protected control.
    if !native_window_text_allowed(focus_hwnd) {
        let _ = target_gate::set(TargetAuthority::ProtectedFailOpen);
        return Err(ScopedError::Protected);
    }

    let control_class = read_class_name(focus_hwnd);
    let window_title = read_window_title(fg);
    let text = if is_edit_class(&control_class) {
        read_native_edit_text(focus_hwnd)
    } else {
        None
    };

    // Final revalidation before admitting authority.
    let after = process_incarnation(expected.pid).ok_or_else(|| {
        let _ = target_gate::set(TargetAuthority::UnrelatedFailOpen);
        ScopedError::StaleIncarnation
    })?;
    if after != expected {
        let _ = target_gate::set(TargetAuthority::UnrelatedFailOpen);
        return Err(ScopedError::StaleIncarnation);
    }
    if require_foreground {
        // SAFETY: verify foreground did not change during the read.
        let fg_after = unsafe { GetForegroundWindow() };
        if fg_after != fg {
            let _ = target_gate::set(TargetAuthority::UnrelatedFailOpen);
            return Err(ScopedError::WrongTarget);
        }
    }

    let _ = target_gate::set(TargetAuthority::Admitted);
    Ok(ScopedObservation {
        pid: expected.pid,
        hwnd_raw: fg.0 as isize,
        focus_hwnd_raw: focus_hwnd.0 as isize,
        window_title,
        control_class,
        is_protected: false,
        text,
        read_ms: t0.elapsed().as_millis() as u64,
    })
}

impl ScopedObservation {
    pub fn to_focus_event(&self) -> FocusEvent {
        let role = if is_edit_class(&self.control_class) {
            Role::Edit
        } else {
            Role::Window
        };
        let mut ev = FocusEvent::new(role);
        ev.window_title = (!self.window_title.is_empty()).then(|| self.window_title.clone());
        ev.multi_line = is_edit_class(&self.control_class);
        ev.platform.window_id = Some(format!("win:{}:{}", self.pid, self.hwnd_raw));
        ev.platform.element_class = Some(self.control_class.clone());
        if self.is_protected {
            ev.password = true;
            ev.content_denied = true;
            ev.text = None;
            ev.value = None;
        } else {
            ev.text = self.text.clone();
        }
        ev
    }
}

/// Bounded scoped reader harness pairing [`SessionGate`], [`BoundedEventIngress`],
/// and latency accounting.
pub struct ScopedSessionHarness {
    pub gate: Arc<SessionGate>,
    pub ingress: BoundedEventIngress,
    pub rx: BoundedEventReceiver,
    pub latencies: LatencyRing,
    pub reads: u64,
    pub protected_refusals: u64,
    pub wrong_target_refusals: u64,
}

impl ScopedSessionHarness {
    pub fn new(session_id: u64) -> Self {
        let gate = SessionGate::new(session_id);
        let (ingress, rx) = bounded_event_channel(Arc::clone(&gate), DEFAULT_EVENT_CAPACITY);
        Self {
            gate,
            ingress,
            rx,
            latencies: LatencyRing::new(512),
            reads: 0,
            protected_refusals: 0,
            wrong_target_refusals: 0,
        }
    }

    pub fn poll_once(
        &mut self,
        expected: ProcessIncarnation,
        require_foreground: bool,
    ) -> Result<IngressOutcome, ScopedError> {
        match observe_scoped(expected, require_foreground) {
            Ok(obs) => {
                self.reads = self.reads.saturating_add(1);
                self.latencies.push(obs.read_ms);
                let gen = self.gate.generation();
                let doc = self.gate.document_epoch();
                Ok(self
                    .ingress
                    .admit(gen, doc, AccessibilityEvent::Focus(obs.to_focus_event())))
            }
            Err(ScopedError::Protected) => {
                self.protected_refusals = self.protected_refusals.saturating_add(1);
                let _ = self.gate.advance_generation();
                Err(ScopedError::Protected)
            }
            Err(err) => {
                self.wrong_target_refusals = self.wrong_target_refusals.saturating_add(1);
                let _ = self.gate.advance_generation();
                Err(err)
            }
        }
    }

    pub fn latency_summary(&self) -> LatencySummary {
        self.latencies.summary()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_to_scalar_handles_surrogates_and_combining_marks() {
        let s = "A😀e\u{0301} שלום Привет";
        assert_eq!(utf16_to_scalar(s, 0), Some(0));
        assert_eq!(utf16_to_scalar(s, 1), Some(1));
        assert_eq!(utf16_to_scalar(s, 2), None); // inside surrogate pair
        assert_eq!(utf16_to_scalar(s, 3), Some(2));
        assert_eq!(utf16_to_scalar(s, 5), Some(4));
    }

    #[test]
    fn current_process_has_nonzero_incarnation_and_pid_zero_fails() {
        assert_eq!(process_incarnation(0), None);
        let me = process_incarnation(std::process::id());
        assert!(me.is_some());
        if let Some(inc) = me {
            assert_eq!(inc.pid, std::process::id());
            assert!(inc.creation_time_100ns > 0);
        }
    }
}
