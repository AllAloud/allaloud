//! Independently sampled native context, before C1 registration.
//!
//! Native handles and runtime IDs stay local; none is a shared semantic
//! token. A sample is neither a lifecycle lease nor command authority.
//! Continuous invalidation, IME qualification and native owner integration
//! are required before this evidence can authorize any operation.

use okur_core::semantic_contract::{ErrorCode, Fact, Sensitivity};
use std::marker::PhantomData;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{
    UIA_DocumentControlTypeId, UIA_IsPasswordPropertyId, UIA_ValueIsReadOnlyPropertyId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, GA_ROOT,
    GUITHREADINFO,
};

/// Process identifier plus creation time, not PID alone.
#[derive(Clone, Copy, PartialEq, Eq)]
struct ProcessStamp {
    pid: u32,
    creation: u64,
}

fn process_stamp(pid: u32) -> Result<ProcessStamp, ErrorCode> {
    if pid == 0 {
        return Err(ErrorCode::Stale);
    }
    // SAFETY: query-only process handle, no access to process memory.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
        .map_err(|_| ErrorCode::PermissionDenied)?;
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: initialized output structures; handle is closed regardless of result.
    let result =
        unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) };
    let _ = unsafe { CloseHandle(handle) };
    result.map_err(|_| ErrorCode::NativeFailure)?;
    Ok(ProcessStamp {
        pid,
        creation: (u64::from(creation.dwHighDateTime) << 32) | u64::from(creation.dwLowDateTime),
    })
}

#[derive(PartialEq, Eq)]
struct ForegroundStamp {
    window: HWND,
    focus: HWND,
    process: ProcessStamp,
    focus_process: ProcessStamp,
    thread: u32,
    layout: usize,
    session: u32,
}

fn foreground_stamp() -> Result<ForegroundStamp, ErrorCode> {
    let desktop = crate::desktop::input_desktop().ok_or(ErrorCode::PermissionDenied)?;
    let thread_desktop = crate::desktop::thread_desktop().ok_or(ErrorCode::PermissionDenied)?;
    if !desktop.eq_ignore_ascii_case("Default")
        || !desktop.eq_ignore_ascii_case(&thread_desktop)
        || !crate::desktop::window_station()
            .is_some_and(|station| station.eq_ignore_ascii_case("WinSta0"))
    {
        return Err(ErrorCode::Protected);
    }
    let session = crate::desktop::session_id().ok_or(ErrorCode::PermissionDenied)?;
    // SAFETY: read-only native state queries, initialized GUI information.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() {
            return Err(ErrorCode::Stale);
        }
        let mut pid = 0;
        let thread = GetWindowThreadProcessId(window, Some(&mut pid));
        if thread == 0 {
            return Err(ErrorCode::Stale);
        }
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        GetGUIThreadInfo(thread, &mut info).map_err(|_| ErrorCode::Stale)?;
        // No fallback from missing focus to foreground. Do not infer focus
        // in an owned popup or unrelated top-level window.
        if info.hwndFocus.is_invalid() || GetAncestor(info.hwndFocus, GA_ROOT) != window {
            return Err(ErrorCode::Stale);
        }
        let mut focus_pid = 0;
        let focus_thread = GetWindowThreadProcessId(info.hwndFocus, Some(&mut focus_pid));
        if focus_thread == 0 {
            return Err(ErrorCode::Stale);
        }
        let layout = GetKeyboardLayout(focus_thread).0 as usize;
        if layout == 0 {
            return Err(ErrorCode::Stale);
        }
        Ok(ForegroundStamp {
            window,
            focus: info.hwndFocus,
            process: process_stamp(pid)?,
            focus_process: process_stamp(focus_pid)?,
            thread: focus_thread,
            layout,
            session,
        })
    }
}

/// Content-free acquisition evidence. Not cloneable, printable or transferable
/// to another native owner thread. A successful sample is not a permission grant.
pub struct NativeFocusObservation {
    foreground: ForegroundStamp,
    provider_process: ProcessStamp,
    root: Vec<i32>,
    focus: Vec<i32>,
    document: Option<Vec<i32>>,
    provider_read_only: Option<bool>,
    observed_at: Instant,
    pub sensitivity: Sensitivity,
    pub editable: Fact<bool>,
    _local: PhantomData<Rc<()>>,
}

impl NativeFocusObservation {
    pub fn observed_at(&self) -> Instant {
        self.observed_at
    }

    /// Equality is evidence only: a missed A-B-A transition cannot be ruled
    /// out by sampling. Native event generations must fence every dispatch.
    pub fn same_native_target(&self, other: &Self) -> bool {
        self.foreground == other.foreground
            && self.provider_process == other.provider_process
            && self.root == other.root
            && self.focus == other.focus
            && self.document == other.document
            && self.provider_read_only == other.provider_read_only
            && self.sensitivity == other.sensitivity
            && self.editable == other.editable
    }
}

fn classifications(
    password: Option<bool>,
    native_password: bool,
    read_only: Option<bool>,
) -> (Sensitivity, Fact<bool>) {
    if native_password || password == Some(true) {
        return (Sensitivity::Protected, Fact::Protected);
    }
    // Explicit UIA false is necessary but not sufficient to establish
    // Ordinary across UIA/IA2/MSAA, especially on a proxied control.
    // Preserve uncertainty until the other providers and context policy
    // independently attest it. Never issue a C1 lease from this probe alone.
    (
        Sensitivity::Unknown,
        Fact::from_legacy(read_only.map(|value| !value), Sensitivity::Unknown),
    )
}

/// Probe on a native provider worker, never on the keyboard callback.
/// No names, values, text, ranges, coordinates or input history are acquired.
/// This first slice resolves a UIA element and its root/document ancestry;
/// cross-process provider correlation, composition and permission remain gated.
pub fn observe_foreground_focus() -> Result<NativeFocusObservation, ErrorCode> {
    let started = Instant::now();
    let before = foreground_stamp()?;
    if crate::text_context::native_password_focus() {
        return Err(ErrorCode::Protected);
    }
    let _apartment = crate::com::Mta::enter().map_err(|_| ErrorCode::NativeFailure)?;
    let uia =
        crate::uia_capture::automation_within(100, 100).map_err(|_| ErrorCode::NativeFailure)?;
    // SAFETY: read-only queries on this worker's initialized COM client.
    let (provider_process, root, focus, document, provider_read_only, sensitivity, editable) = unsafe {
        let element = uia.GetFocusedElement().map_err(|_| ErrorCode::Stale)?;
        let pid = u32::try_from(
            element
                .CurrentProcessId()
                .map_err(|_| ErrorCode::NativeFailure)?,
        )
        .map_err(|_| ErrorCode::Stale)?;
        let provider_process = process_stamp(pid)?;
        if provider_process != before.process && provider_process != before.focus_process {
            // Native browser provider correlation must be independently qualified.
            return Err(ErrorCode::Unsupported);
        }
        if !element
            .CurrentHasKeyboardFocus()
            .map_err(|_| ErrorCode::Stale)?
            .as_bool()
        {
            return Err(ErrorCode::Stale);
        }
        let password = element
            .GetCurrentPropertyValueEx(UIA_IsPasswordPropertyId, true)
            .ok()
            .and_then(|value| bool::try_from(&value).ok());
        if password != Some(false) {
            return Err(ErrorCode::Protected);
        }
        let read_only = element
            .GetCurrentPropertyValueEx(UIA_ValueIsReadOnlyPropertyId, true)
            .ok()
            .and_then(|value| bool::try_from(&value).ok());
        let (sensitivity, editable) = classifications(password, false, read_only);
        let root_element = uia
            .ElementFromHandle(before.window)
            .map_err(|_| ErrorCode::Stale)?;
        let root = xa11y_windows::uia_element::runtime_id(&root_element).ok_or(ErrorCode::Stale)?;
        let focus = xa11y_windows::uia_element::runtime_id(&element).ok_or(ErrorCode::Stale)?;
        let walker = uia.RawViewWalker().map_err(|_| ErrorCode::NativeFailure)?;
        let mut node = element.clone();
        let mut document = None;
        let mut under_root = false;
        for _ in 0..40 {
            if started.elapsed() >= Duration::from_millis(100) {
                return Err(ErrorCode::Deadline);
            }
            if document.is_none()
                && node.CurrentControlType().map_err(|_| ErrorCode::Stale)?
                    == UIA_DocumentControlTypeId
            {
                document =
                    Some(xa11y_windows::uia_element::runtime_id(&node).ok_or(ErrorCode::Stale)?);
            }
            if uia
                .CompareElements(&node, &root_element)
                .map_err(|_| ErrorCode::Stale)?
                .as_bool()
            {
                under_root = true;
                break;
            }
            node = walker
                .GetParentElement(&node)
                .map_err(|_| ErrorCode::Stale)?;
        }
        if !under_root {
            return Err(ErrorCode::Stale);
        }
        let current = uia.GetFocusedElement().map_err(|_| ErrorCode::Stale)?;
        if !uia
            .CompareElements(&element, &current)
            .map_err(|_| ErrorCode::Stale)?
            .as_bool()
            || xa11y_windows::uia_element::runtime_id(&current).as_ref() != Some(&focus)
            || process_stamp(pid)? != provider_process
            || current
                .CurrentProcessId()
                .ok()
                .and_then(|value| u32::try_from(value).ok())
                != Some(pid)
            || !current
                .CurrentHasKeyboardFocus()
                .map_err(|_| ErrorCode::Stale)?
                .as_bool()
            || current
                .GetCurrentPropertyValueEx(UIA_ValueIsReadOnlyPropertyId, true)
                .ok()
                .and_then(|value| bool::try_from(&value).ok())
                != read_only
            || current
                .GetCurrentPropertyValueEx(UIA_IsPasswordPropertyId, true)
                .ok()
                .and_then(|value| bool::try_from(&value).ok())
                != Some(false)
        {
            return Err(ErrorCode::Stale);
        }
        (
            provider_process,
            root,
            focus,
            document,
            read_only,
            sensitivity,
            editable,
        )
    };
    let after = foreground_stamp()?;
    if before != after || crate::text_context::native_password_focus() {
        return Err(ErrorCode::Stale);
    }
    if started.elapsed() >= Duration::from_millis(100) {
        return Err(ErrorCode::Deadline);
    }
    Ok(NativeFocusObservation {
        foreground: before,
        provider_process,
        root,
        focus,
        document,
        provider_read_only,
        observed_at: Instant::now(),
        sensitivity,
        editable,
        _local: PhantomData,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_or_conflicting_protection_never_establishes_ordinary_authority() {
        for read_only in [None, Some(true), Some(false)] {
            assert_eq!(
                classifications(None, false, read_only),
                (Sensitivity::Unknown, Fact::Unknown)
            );
            assert_eq!(
                classifications(Some(false), false, read_only),
                (Sensitivity::Unknown, Fact::Unknown)
            );
            assert_eq!(
                classifications(Some(false), true, read_only),
                (Sensitivity::Protected, Fact::Protected)
            );
            assert_eq!(
                classifications(Some(true), false, read_only),
                (Sensitivity::Protected, Fact::Protected)
            );
        }
    }
}
