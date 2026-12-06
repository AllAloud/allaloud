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
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, GA_ROOT,
    GUITHREADINFO,
};
use xa11y_windows::uia_focus_observation::{FocusMetadataClient, FocusMetadataError, MsaaEvidence};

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
pub struct NativeObservationLifetime(Arc<ObservationRegistration>);

struct ObservationRegistration {
    receipt: AtomicU64,
    stop: Arc<AtomicBool>,
    health: okur_runtime::EventSink,
}

const UNREADY: u64 = 0;
const RETIRED: u64 = u64::MAX;

impl NativeObservationLifetime {
    pub(crate) fn new(stop: Arc<AtomicBool>, health: okur_runtime::EventSink) -> Self {
        Self(Arc::new(ObservationRegistration {
            receipt: AtomicU64::new(UNREADY),
            stop,
            health,
        }))
    }

    // The callback's fault signal and the listener's stop flag already own
    // retirement. Observe them independently of its potentially stalled
    // message pump, including failures in other registered UIA queues.
    fn open(&self) -> bool {
        !self.0.stop.load(Ordering::Acquire) && !self.0.health.is_closed()
    }

    fn current_receipt(&self) -> u64 {
        if !self.open() {
            self.retire();
            return RETIRED;
        }
        let value = self.0.receipt.load(Ordering::Acquire);
        if !self.open() {
            self.retire();
            RETIRED
        } else {
            value
        }
    }

    /// Only the native registration owner may mark the receipt path ready.
    /// A late startup completion cannot reopen a stopped registration.
    pub(crate) fn mark_ready(&self) -> bool {
        if !self.open() {
            self.retire();
            return false;
        }
        self.0
            .receipt
            .compare_exchange(UNREADY, 1, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
            && self.current_receipt() != RETIRED
    }

    /// Observe a native transition before filtering/coalescing content.
    /// Saturation is retirement, never counter reuse.
    pub(crate) fn transition(&self) {
        let _ = self
            .0
            .receipt
            .try_update(Ordering::AcqRel, Ordering::Acquire, |value| {
                if value == UNREADY || value == RETIRED {
                    None
                } else {
                    value.checked_add(1)
                }
            });
    }

    pub(crate) fn retire(&self) {
        self.0.receipt.store(RETIRED, Ordering::Release);
    }

    fn ticket(&self) -> Result<NativeObservationTicket, ErrorCode> {
        let receipt = self.current_receipt();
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
        match self.lifetime.current_receipt() {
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

fn provider_error(error: FocusMetadataError) -> ErrorCode {
    match error {
        FocusMetadataError::Stale => ErrorCode::Stale,
        FocusMetadataError::Protected => ErrorCode::Protected,
        FocusMetadataError::PermissionDenied => ErrorCode::PermissionDenied,
        FocusMetadataError::Deadline => ErrorCode::Deadline,
        FocusMetadataError::NativeFailure => ErrorCode::NativeFailure,
        FocusMetadataError::Unsupported => ErrorCode::Unsupported,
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
    provider: FocusMetadataClient,
    _apartment: crate::com::Mta,
    _local: PhantomData<Rc<()>>,
}

impl NativeFocusSampler {
    pub fn new() -> Result<Self, ErrorCode> {
        let apartment = crate::com::Mta::enter().map_err(|_| ErrorCode::NativeFailure)?;
        let provider = FocusMetadataClient::new(100, 100).map_err(provider_error)?;
        Ok(Self {
            provider,
            _apartment: apartment,
            _local: PhantomData,
        })
    }

    pub fn sample(&self) -> Result<NativeFocusObservation, ErrorCode> {
        sample_foreground_focus(&self.provider, Instant::now())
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
    sample_foreground_focus(&sampler.provider, started)
}

fn sample_foreground_focus(
    provider: &FocusMetadataClient,
    started: Instant,
) -> Result<NativeFocusObservation, ErrorCode> {
    within_sample(started)?;
    let before = foreground_stamp()?;
    if crate::text_context::native_password_focus() {
        return Err(ErrorCode::Protected);
    }
    within_sample(started)?;
    let mut provider_process = None;
    let metadata = provider
        .observe(before.window, before.focus, started, SAMPLE_LIMIT, |pid| {
            let observed = process_stamp(pid).map_err(|error| match error {
                ErrorCode::PermissionDenied => FocusMetadataError::PermissionDenied,
                ErrorCode::Stale => FocusMetadataError::Stale,
                _ => FocusMetadataError::NativeFailure,
            })?;
            if observed.session != before.session {
                return Err(FocusMetadataError::PermissionDenied);
            }
            if observed != before.process && observed != before.focus_process {
                // Cross-process provider correlation still requires qualification.
                return Err(FocusMetadataError::Unsupported);
            }
            if provider_process.is_some_and(|original| original != observed) {
                return Err(FocusMetadataError::Stale);
            }
            provider_process = Some(observed);
            Ok(())
        })
        .map_err(provider_error)?;
    let provider_process = provider_process.ok_or(ErrorCode::Stale)?;
    let (sensitivity, editable) = classifications(Some(false), false, metadata.read_only);
    let after = foreground_stamp()?;
    if before != after || crate::text_context::native_password_focus() {
        return Err(ErrorCode::Stale);
    }
    within_sample(started)?;
    Ok(NativeFocusObservation {
        foreground: before,
        provider_process,
        root: metadata.root,
        focus: metadata.focus,
        document: metadata.document,
        provider_read_only: metadata.read_only,
        control_type: metadata.control_type,
        msaa: metadata.msaa,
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
    fn observation_ticket_retires_before_faulted_owner_can_pump() -> Result<(), ErrorCode> {
        let (sink, _receiver) = okur_runtime::EventSink::bounded(4, || {});
        let stop = Arc::new(AtomicBool::new(false));
        let registration = NativeObservationLifetime::new(stop.clone(), sink.clone());
        assert!(registration.mark_ready());
        let original = registration.ticket()?;
        // A foreign callback reports a fault without the event-owner loop.
        std::thread::spawn(move || sink.fault("synthetic callback failure"))
            .join()
            .map_err(|_| ErrorCode::Fault)?;
        assert_eq!(original.validate(), Err(ErrorCode::ProviderLost));
        assert!(!registration.mark_ready());
        let (sink, _receiver) = okur_runtime::EventSink::bounded(4, || {});
        let next = NativeObservationLifetime::new(stop.clone(), sink);
        assert!(next.mark_ready());
        let ticket = next.ticket()?;
        stop.store(true, Ordering::Release);
        assert_eq!(ticket.validate(), Err(ErrorCode::ProviderLost));
        assert!(!next.mark_ready());
        Ok(())
    }

    #[test]
    fn original_receipt_ticket_cannot_be_renewed_by_matching_samples_or_restart(
    ) -> Result<(), ErrorCode> {
        let (sink, _receiver) = okur_runtime::EventSink::bounded(4, || {});
        let registration = NativeObservationLifetime::new(Arc::new(AtomicBool::new(false)), sink);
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
        let (sink, _replacement_receiver) = okur_runtime::EventSink::bounded(4, || {});
        let replacement = NativeObservationLifetime::new(Arc::new(AtomicBool::new(false)), sink);
        assert!(replacement.mark_ready());
        assert_eq!(replacement.ticket()?.validate(), Ok(()));
        assert_eq!(original.validate(), Err(ErrorCode::ProviderLost));
        Ok(())
    }

    #[test]
    fn receipt_saturation_and_retirement_during_registration_are_terminal() -> Result<(), ErrorCode>
    {
        let (sink, _receiver) = okur_runtime::EventSink::bounded(4, || {});
        let registration = NativeObservationLifetime::new(Arc::new(AtomicBool::new(false)), sink);
        registration.retire();
        assert!(!registration.mark_ready());
        let (sink, _saturation_receiver) = okur_runtime::EventSink::bounded(4, || {});
        let registration = NativeObservationLifetime::new(Arc::new(AtomicBool::new(false)), sink);
        registration.0.receipt.store(RETIRED - 1, Ordering::Release);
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
