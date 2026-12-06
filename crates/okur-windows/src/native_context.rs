//! Independently sampled native context, before C1 registration.
//!
//! Native handles and runtime IDs stay local; none is a shared semantic
//! token. A sample is neither a lifecycle lease nor command authority.
//! Continuous invalidation, IME qualification and native owner integration
//! are required before this evidence can authorize any operation.

use okur_core::semantic_contract::{ErrorCode, Fact, Sensitivity};
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    AccessibleObjectFromWindow, IAccessible, IUIAutomation, IUIAutomationElement,
    UIA_DocumentControlTypeId, UIA_IsPasswordPropertyId, UIA_ValueIsReadOnlyPropertyId,
    WindowFromAccessibleObject,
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
    session: u32,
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
    let mut session = 0;
    // SAFETY: independent native session lookup with initialized output.
    unsafe { ProcessIdToSessionId(pid, &mut session) }.map_err(|_| ErrorCode::PermissionDenied)?;
    Ok(ProcessStamp {
        pid,
        creation: (u64::from(creation.dwHighDateTime) << 32) | u64::from(creation.dwLowDateTime),
        session,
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
        let process = process_stamp(pid)?;
        let focus_process = process_stamp(focus_pid)?;
        if process.session != session || focus_process.session != session {
            return Err(ErrorCode::PermissionDenied);
        }
        Ok(ForegroundStamp {
            window,
            focus: info.hwndFocus,
            process,
            focus_process,
            thread: focus_thread,
            layout,
            session,
        })
    }
}

/// Content-free receipt watermark of one native registration. This does
/// not replace the shared C1 generation, source registry or dispatch permit:
/// a current ticket means only that this particular observer has not seen
/// a contradictory receipt. Missed/delayed OS callbacks are still possible.
#[derive(Clone)]
pub struct NativeObservationLifetime(Arc<AtomicU64>);

const UNREADY: u64 = 0;
const RETIRED: u64 = u64::MAX;

impl NativeObservationLifetime {
    pub(crate) fn new() -> Self {
        Self(Arc::new(AtomicU64::new(UNREADY)))
    }

    /// Only the native registration owner may mark the receipt path ready.
    /// A late startup completion cannot reopen a stopped registration.
    pub(crate) fn mark_ready(&self) -> bool {
        self.0
            .compare_exchange(UNREADY, 1, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    /// Observe a native transition before filtering/coalescing content.
    /// Saturation is retirement, never counter reuse.
    pub(crate) fn transition(&self) {
        let _ = self
            .0
            .try_update(Ordering::AcqRel, Ordering::Acquire, |value| {
                if value == UNREADY || value == RETIRED {
                    None
                } else {
                    value.checked_add(1)
                }
            });
    }

    pub(crate) fn retire(&self) {
        self.0.store(RETIRED, Ordering::Release);
    }

    fn ticket(&self) -> Result<NativeObservationTicket, ErrorCode> {
        let receipt = self.0.load(Ordering::Acquire);
        if receipt == UNREADY || receipt == RETIRED {
            return Err(ErrorCode::ProviderLost);
        }
        Ok(NativeObservationTicket {
            lifetime: self.clone(),
            receipt,
        })
    }
}

struct NativeObservationTicket {
    lifetime: NativeObservationLifetime,
    receipt: u64,
}

impl NativeObservationTicket {
    fn validate(&self) -> Result<(), ErrorCode> {
        match self.lifetime.0.load(Ordering::Acquire) {
            RETIRED | UNREADY => Err(ErrorCode::ProviderLost),
            current if current == self.receipt => Ok(()),
            _ => Err(ErrorCode::Stale),
        }
    }
}

/// An original native sample plus its non-renewable receipt watermark.
/// Neither equality nor a current watermark grants ordinary sensitivity,
/// a live C1 lease, output authority, or action capability.
pub struct OriginalNativeFocus {
    observation: NativeFocusObservation,
    ticket: NativeObservationTicket,
}

impl OriginalNativeFocus {
    pub fn observation(&self) -> &NativeFocusObservation {
        &self.observation
    }

    pub fn validate_receipts(&self) -> Result<(), ErrorCode> {
        self.ticket.validate()
    }
}

const SAMPLE_LIMIT: Duration = Duration::from_millis(100);

fn within_sample(started: Instant) -> Result<(), ErrorCode> {
    if started.elapsed() >= SAMPLE_LIMIT {
        Err(ErrorCode::Deadline)
    } else {
        Ok(())
    }
}

/// Exact HWND client-object evidence. UIA and MSAA may share a provider
/// proxy; even agreement does not establish independent C1 authority.
#[derive(Clone, Copy, PartialEq, Eq)]
struct MsaaEvidence {
    role: i32,
    state: u32,
}

fn exact_msaa_evidence(
    uia: &IUIAutomation,
    element: &IUIAutomationElement,
    focus: HWND,
    started: Instant,
) -> Result<Option<MsaaEvidence>, ErrorCode> {
    use xa11y_windows::ia2::msaa_states as states;
    within_sample(started)?;
    // Only a native object independently corroborated by the exact
    // focused HWND, not a guessed descendant or a window's arbitrary child.
    // SAFETY: read-only queries on valid native/UIA references.
    unsafe {
        if element.CurrentNativeWindowHandle().ok() != Some(focus) {
            return Ok(None);
        }
        within_sample(started)?;
        let Ok(own) = uia.ElementFromHandle(focus) else {
            return Ok(None);
        };
        within_sample(started)?;
        if !uia
            .CompareElements(element, &own)
            .is_ok_and(|same| same.as_bool())
        {
            return Ok(None);
        }
        within_sample(started)?;
        const OBJID_CLIENT: u32 = 0xffff_fffc;
        let mut raw = std::ptr::null_mut();
        if AccessibleObjectFromWindow(focus, OBJID_CLIENT, &IAccessible::IID, &mut raw).is_err()
            || raw.is_null()
        {
            return Ok(None);
        }
        let acc = IAccessible::from_raw(raw);
        within_sample(started)?;
        let mut hwnd = HWND::default();
        if WindowFromAccessibleObject(&acc, Some(&mut hwnd)).is_err() || hwnd != focus {
            return Ok(None);
        }
        within_sample(started)?;
        let child = VARIANT::from(0i32);
        let Some(state) = acc
            .get_accState(&child)
            .ok()
            .and_then(|state| i32::try_from(&state).ok())
        else {
            return Ok(None);
        };
        let state = state as u32;
        if state & states::STATE_SYSTEM_PROTECTED != 0 {
            return Err(ErrorCode::Protected);
        }
        within_sample(started)?;
        if state & states::STATE_SYSTEM_FOCUSED == 0
            || state & states::STATE_SYSTEM_UNAVAILABLE != 0
        {
            return Ok(None);
        }
        let Some(role) = acc
            .get_accRole(&child)
            .ok()
            .and_then(|role| i32::try_from(&role).ok())
        else {
            return Ok(None);
        };
        within_sample(started)?;
        if role <= 0 {
            return Ok(None);
        }
        // Transient selection/toggle state is not native identity.
        let mask = states::STATE_SYSTEM_FOCUSED
            | states::STATE_SYSTEM_PROTECTED
            | states::STATE_SYSTEM_READONLY
            | states::STATE_SYSTEM_UNAVAILABLE
            | states::STATE_SYSTEM_FOCUSABLE;
        Ok(Some(MsaaEvidence {
            role,
            state: state & mask,
        }))
    }
}

fn root_and_document(
    uia: &IUIAutomation,
    focus: &IUIAutomationElement,
    root: &IUIAutomationElement,
    started: Instant,
) -> Result<Option<Vec<i32>>, ErrorCode> {
    within_sample(started)?;
    // SAFETY: metadata-only walk over native references, no content reads.
    unsafe {
        let walker = uia.RawViewWalker().map_err(|_| ErrorCode::NativeFailure)?;
        let mut node = focus.clone();
        let mut document = None;
        for _ in 0..40 {
            within_sample(started)?;
            if document.is_none()
                && node.CurrentControlType().map_err(|_| ErrorCode::Stale)?
                    == UIA_DocumentControlTypeId
            {
                within_sample(started)?;
                document =
                    Some(xa11y_windows::uia_element::runtime_id(&node).ok_or(ErrorCode::Stale)?);
            }
            within_sample(started)?;
            if uia
                .CompareElements(&node, root)
                .map_err(|_| ErrorCode::Stale)?
                .as_bool()
            {
                within_sample(started)?;
                return Ok(document);
            }
            within_sample(started)?;
            node = walker
                .GetParentElement(&node)
                .map_err(|_| ErrorCode::Stale)?;
        }
    }
    Err(ErrorCode::Stale)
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
    control_type: i32,
    msaa: Option<MsaaEvidence>,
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
            && self.control_type == other.control_type
            && self.msaa == other.msaa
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

/// Native provider worker-local UIA client. The COM reference is released
/// before the apartment. No Send/Sync, no keyboard-thread calls, no native
/// source registration or C1 permission from construction alone.
pub struct NativeFocusSampler {
    uia: IUIAutomation,
    _apartment: crate::com::Mta,
    _local: PhantomData<Rc<()>>,
}

impl NativeFocusSampler {
    pub fn new() -> Result<Self, ErrorCode> {
        let apartment = crate::com::Mta::enter().map_err(|_| ErrorCode::NativeFailure)?;
        let uia = crate::uia_capture::automation_within(100, 100)
            .map_err(|_| ErrorCode::NativeFailure)?;
        Ok(Self {
            uia,
            _apartment: apartment,
            _local: PhantomData,
        })
    }

    pub fn sample(&self) -> Result<NativeFocusObservation, ErrorCode> {
        sample_foreground_focus(&self.uia, Instant::now())
    }

    /// Capture the original receipt ticket BEFORE the provider call.
    /// Post-acquisition validation rejects a transition during any native
    /// call, even if all sampled identities subsequently match.
    pub fn sample_original(
        &self,
        lifetime: &NativeObservationLifetime,
    ) -> Result<OriginalNativeFocus, ErrorCode> {
        let ticket = lifetime.ticket()?;
        let observation = self.sample()?;
        ticket.validate()?;
        Ok(OriginalNativeFocus {
            observation,
            ticket,
        })
    }

    /// Never replace the original ticket by a later successful sample.
    pub fn revalidate_pinned(
        &self,
        original: &OriginalNativeFocus,
    ) -> Result<NativeFocusObservation, ErrorCode> {
        original.ticket.validate()?;
        let observed = self.revalidate_original(&original.observation)?;
        original.ticket.validate()?;
        Ok(observed)
    }

    /// Reacquire from the actual provider, never from a request's target
    /// fields. This only compares observations; original C1 generation,
    /// revision journal and registered owner must still independently
    /// authorize any subsequent dispatch.
    pub fn revalidate_original(
        &self,
        original: &NativeFocusObservation,
    ) -> Result<NativeFocusObservation, ErrorCode> {
        let observed = self.sample()?;
        if !original.same_native_target(&observed) {
            return Err(ErrorCode::Stale);
        }
        Ok(observed)
    }
}

/// Probe on a native provider worker, never on the keyboard callback.
/// No names, values, text, ranges, coordinates or input history are acquired.
/// This first slice resolves a UIA element and its root/document ancestry;
/// cross-process provider correlation, composition and permission remain gated.
pub fn observe_foreground_focus() -> Result<NativeFocusObservation, ErrorCode> {
    let started = Instant::now();
    let sampler = NativeFocusSampler::new()?;
    // The compatibility entry point retains the original acceptance
    // deadline, including client creation. Reusing an owner-local client
    // must not renew any previously acquired authority.
    sample_foreground_focus(&sampler.uia, started)
}

fn sample_foreground_focus(
    uia: &IUIAutomation,
    started: Instant,
) -> Result<NativeFocusObservation, ErrorCode> {
    within_sample(started)?;
    let before = foreground_stamp()?;
    if crate::text_context::native_password_focus() {
        return Err(ErrorCode::Protected);
    }
    within_sample(started)?;
    // SAFETY: read-only queries on this worker's initialized COM client.
    let (
        provider_process,
        root,
        focus,
        document,
        provider_read_only,
        control_type,
        msaa,
        sensitivity,
        editable,
    ) = unsafe {
        let element = uia.GetFocusedElement().map_err(|_| ErrorCode::Stale)?;
        let pid = u32::try_from(
            element
                .CurrentProcessId()
                .map_err(|_| ErrorCode::NativeFailure)?,
        )
        .map_err(|_| ErrorCode::Stale)?;
        let provider_process = process_stamp(pid)?;
        if provider_process.session != before.session {
            return Err(ErrorCode::PermissionDenied);
        }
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
        let control_type = element
            .CurrentControlType()
            .map_err(|_| ErrorCode::Stale)?
            .0;
        let document = root_and_document(uia, &element, &root_element, started)?;
        let msaa = exact_msaa_evidence(uia, &element, before.focus, started)?;
        within_sample(started)?;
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
        within_sample(started)?;
        // A stable focused runtime ID does not prove its enclosing document
        // or root stayed the same. Independently read the ancestry again.
        let after_root = uia
            .ElementFromHandle(before.window)
            .map_err(|_| ErrorCode::Stale)?;
        if !uia
            .CompareElements(&root_element, &after_root)
            .map_err(|_| ErrorCode::Stale)?
            .as_bool()
            || xa11y_windows::uia_element::runtime_id(&after_root).as_ref() != Some(&root)
            || root_and_document(uia, &current, &after_root, started)? != document
            || current
                .CurrentControlType()
                .map_err(|_| ErrorCode::Stale)?
                .0
                != control_type
            || exact_msaa_evidence(uia, &current, before.focus, started)? != msaa
        {
            return Err(ErrorCode::Stale);
        }
        (
            provider_process,
            root,
            focus,
            document,
            read_only,
            control_type,
            msaa,
            sensitivity,
            editable,
        )
    };
    let after = foreground_stamp()?;
    if before != after || crate::text_context::native_password_focus() {
        return Err(ErrorCode::Stale);
    }
    within_sample(started)?;
    Ok(NativeFocusObservation {
        foreground: before,
        provider_process,
        root,
        focus,
        document,
        provider_read_only,
        control_type,
        msaa,
        observed_at: Instant::now(),
        sensitivity,
        editable,
        _local: PhantomData,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_fixture() -> NativeFocusObservation {
        let process = ProcessStamp {
            pid: 1,
            creation: 1,
            session: 2,
        };
        NativeFocusObservation {
            foreground: ForegroundStamp {
                window: HWND::default(),
                focus: HWND::default(),
                process,
                focus_process: process,
                thread: 1,
                layout: 1,
                session: 2,
            },
            provider_process: process,
            root: vec![1],
            focus: vec![2],
            document: Some(vec![3]),
            provider_read_only: Some(false),
            control_type: 50004,
            msaa: Some(MsaaEvidence {
                role: 0x2a,
                state: 0x4,
            }),
            observed_at: Instant::now(),
            sensitivity: Sensitivity::Unknown,
            editable: Fact::Unknown,
            _local: PhantomData,
        }
    }

    #[test]
    fn original_receipt_ticket_cannot_be_renewed_by_matching_samples_or_restart(
    ) -> Result<(), ErrorCode> {
        let registration = NativeObservationLifetime::new();
        assert!(matches!(
            registration.ticket(),
            Err(ErrorCode::ProviderLost)
        ));
        assert!(registration.mark_ready());
        let original = registration.ticket()?;
        assert_eq!(original.validate(), Ok(()));
        registration.transition();
        registration.transition(); // A-B-A still invalidates the original
        assert_eq!(original.validate(), Err(ErrorCode::Stale));
        assert_eq!(registration.ticket()?.validate(), Ok(()));
        registration.retire();
        assert!(!registration.mark_ready());
        registration.transition();
        assert_eq!(original.validate(), Err(ErrorCode::ProviderLost));
        assert!(matches!(
            registration.ticket(),
            Err(ErrorCode::ProviderLost)
        ));
        let replacement = NativeObservationLifetime::new();
        assert!(replacement.mark_ready());
        assert_eq!(replacement.ticket()?.validate(), Ok(()));
        assert_eq!(original.validate(), Err(ErrorCode::ProviderLost));
        Ok(())
    }

    #[test]
    fn receipt_saturation_and_retirement_during_registration_are_terminal() -> Result<(), ErrorCode>
    {
        let registration = NativeObservationLifetime::new();
        registration.retire();
        assert!(!registration.mark_ready());
        let registration = NativeObservationLifetime(Arc::new(AtomicU64::new(RETIRED - 1)));
        let original = registration.ticket()?;
        registration.transition();
        assert_eq!(original.validate(), Err(ErrorCode::ProviderLost));
        assert!(matches!(
            registration.ticket(),
            Err(ErrorCode::ProviderLost)
        ));
        Ok(())
    }

    #[test]
    fn original_native_observation_rejects_session_document_and_role_changes() {
        let original = sample_fixture();
        assert!(original.same_native_target(&sample_fixture()));
        let mut changed = sample_fixture();
        changed.provider_process.session += 1;
        assert!(!original.same_native_target(&changed));
        let mut changed = sample_fixture();
        changed.document = Some(vec![4]);
        assert!(!original.same_native_target(&changed));
        let mut changed = sample_fixture();
        changed.root = vec![4];
        assert!(!original.same_native_target(&changed));
        let mut changed = sample_fixture();
        changed.control_type = 50003;
        assert!(!original.same_native_target(&changed));
        let mut changed = sample_fixture();
        changed.msaa = None;
        assert!(!original.same_native_target(&changed));
        let mut changed = sample_fixture();
        changed.sensitivity = Sensitivity::Protected;
        assert!(!original.same_native_target(&changed));
    }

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
