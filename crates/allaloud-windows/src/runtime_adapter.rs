//! Real Windows platform adapters wiring `allaloud-windows` live foreground
//! discovery, truly zero-value kernel-PID-scoped WinEvent metadata-only
//! subscriptions, `target_gate` fail-open input safety, and real OneCore/SAPI 5
//! native speech sinks directly to `allaloud_runtime::native_reader::NativeReaderRuntime`
//! and `DailySessionLifecycle`.
//!
//! Privacy & ADR 001 discipline:
//! - Published crates.io `xa11y 0.17.2` remains our normal foundation for
//!   read-only non-sensitive queries and capability inspection.
//! - However, audit of `xa11y-windows-0.17.2/src/uia.rs:9955,10281` proved that
//!   even `App::subscribe_with(["window_opened", "window_closed"])` registers
//!   on the desktop root with `BATCH_PROPERTIES` (which includes
//!   `UIA_ValueValuePropertyId`, `Name`, `FullDescription`, `HelpText`) and
//!   calls `snapshot_or_log(el)` inside the callback BEFORE returning.
//! - Therefore, production runtime event invalidation uses
//!   [`WindowsWinEventMetadataSubscriptions`], a strictly zero-value,
//!   zero-COM, kernel-PID-scoped `SetWinEventHook` subscription that reads
//!   ZERO target properties inside the callback.
//! - Zero new `cfg(windows)` sites (gated once at crate root).
//! - Zero new `IUIAutomation` call sites outside `uia_bridge`.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use allaloud_core::settings::multilingual::Provider;
use allaloud_runtime::lifecycle::{
    AppIdentity, ForegroundDiscoveryPort, InputSafetyPort, LifecycleFailure, PerAppSubscriptionPort,
};
use allaloud_runtime::speech::multilingual::{
    NativeCallback, NativeCallbackKind, NativeSpeechSink, OwnedCatalogVoice, RecordedSpeech,
    SinkError, VerifiedTuning,
};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, PeekMessageW, PostThreadMessageW,
    MSG, PM_NOREMOVE, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_QUIT,
};

use crate::desktop;
use crate::hook::target_gate::{self, TargetAuthority, VerifiedTarget};
use crate::scoped_reader::process_incarnation;
use crate::tts::catalog::enumerate_provider_catalog;
use crate::tts::{OneCoreEngine, Sapi5Engine, TtsEngine};

const MAX_WINEVENT_RING: usize = 64;
const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
const EVENT_SYSTEM_MENUSTART: u32 = 0x0004;
const EVENT_SYSTEM_MENUEND: u32 = 0x0005;
const EVENT_SYSTEM_MENUPOPUPSTART: u32 = 0x0006;
const EVENT_SYSTEM_MENUPOPUPEND: u32 = 0x0007;
const EVENT_OBJECT_CREATE: u32 = 0x8000;
const EVENT_OBJECT_DESTROY: u32 = 0x8001;
const EVENT_OBJECT_FOCUS: u32 = 0x8005;
const EVENT_OBJECT_SELECTION: u32 = 0x8006;
const EVENT_OBJECT_NAMECHANGE: u32 = 0x800C;
const EVENT_OBJECT_VALUECHANGE: u32 = 0x800E;
const EVENT_OBJECT_TEXTSELECTIONCHANGED: u32 = 0x8014;
const EVENT_OBJECT_LIVEREGIONCHANGED: u32 = 0x8019;

/// Lightweight event-driven wakeup primitive shared by zero-value WinEvent
/// callbacks, `WH_KEYBOARD_LL`, and Control Center commands so the runtime
/// worker wakes immediately on real activity without tight 50 Hz idle polling.
#[derive(Clone, Default)]
pub struct WakeSignal(Arc<(Mutex<bool>, Condvar)>);

impl WakeSignal {
    pub fn new() -> Self {
        Self(Arc::new((Mutex::new(false), Condvar::new())))
    }

    pub fn notify(&self) {
        let (lock, cv) = &*self.0;
        let mut notified = match lock.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        *notified = true;
        cv.notify_one();
    }

    pub fn wait_timeout(&self, dur: Duration) -> bool {
        let (lock, cv) = &*self.0;
        let guard = match lock.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if *guard {
            let mut g = guard;
            *g = false;
            return true;
        }
        let (mut guard, _) = match cv.wait_timeout(guard, dur) {
            Ok(res) => res,
            Err(p) => p.into_inner(),
        };
        let was_notified = *guard;
        *guard = false;
        was_notified
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DiscoveryMode {
    LiveDesktop,
    ScopedFixtures,
}

/// Real Windows foreground discovery port backed by live `GetForegroundWindow`,
/// `GetWindowThreadProcessId`, kernel `GetProcessTimes` process incarnation,
/// and `desktop` secure/unknown desktop checks.
///
/// Explicitly distinguishes production [`Self::live_desktop`] from fixture-only
/// [`Self::scoped_to_fixtures`]. Any missing/unknown input desktop, secure
/// desktop (`Winlogon` / `Screen-saver`), expired PID, or reused PID fails
/// closed (`Ok(None)` / `secure_input_or_desktop_active() == true`).
pub struct WindowsForegroundDiscovery {
    mode: DiscoveryMode,
    allowed_pids: Option<Vec<u32>>,
    forced_fixture_target: Option<AppIdentity>,
    last_fg_hwnd: isize,
}

impl WindowsForegroundDiscovery {
    /// Production opt-in foreground discovery observing real desktop foreground
    /// transitions with live process-incarnation and desktop-authority checks.
    pub fn live_desktop() -> Self {
        Self {
            mode: DiscoveryMode::LiveDesktop,
            allowed_pids: None,
            forced_fixture_target: None,
            last_fg_hwnd: 0,
        }
    }

    /// Constrain discovery strictly to explicitly owned synthetic fixture PIDs
    /// so automated qualification never inspects unrelated user applications.
    pub fn scoped_to_fixtures(allowed_pids: Vec<u32>) -> Self {
        Self {
            mode: DiscoveryMode::ScopedFixtures,
            allowed_pids: Some(allowed_pids),
            forced_fixture_target: None,
            last_fg_hwnd: 0,
        }
    }

    /// For non-focus-stealing fixture tests, explicitly select which owned
    /// fixture process is logically active without taking foreground focus.
    pub fn set_owned_fixture_target(&mut self, target: Option<AppIdentity>) {
        self.forced_fixture_target = target;
    }

    pub fn last_foreground_hwnd(&self) -> isize {
        self.last_fg_hwnd
    }

    fn desktop_is_untrusted_or_secure() -> bool {
        let Some(input_name) = desktop::input_desktop() else {
            // Missing or inaccessible input desktop (e.g. Winlogon/UAC/lock screen)
            // MUST be treated conservatively as secure/untrusted.
            return true;
        };
        if input_name.trim().is_empty()
            || desktop::is_secure_desktop(&input_name)
            || input_name.eq_ignore_ascii_case("Screen-saver")
        {
            return true;
        }
        let Some(thread_name) = desktop::thread_desktop() else {
            return true;
        };
        !thread_name.eq_ignore_ascii_case(&input_name)
    }
}

impl ForegroundDiscoveryPort for WindowsForegroundDiscovery {
    fn current_foreground(&mut self) -> Result<Option<AppIdentity>, LifecycleFailure> {
        if Self::desktop_is_untrusted_or_secure() {
            self.last_fg_hwnd = 0;
            return Ok(None);
        }

        if let Some(ref forced) = self.forced_fixture_target {
            if forced.pid == 0 || forced.launch_epoch_ms == 0 {
                return Ok(None);
            }
            let Some(inc) = process_incarnation(forced.pid) else {
                return Ok(None);
            };
            if inc.creation_time_100ns != forced.launch_epoch_ms {
                return Ok(None);
            }
            return Ok(Some(forced.clone()));
        }

        if self.mode == DiscoveryMode::ScopedFixtures
            && self.allowed_pids.as_ref().is_none_or(Vec::is_empty)
        {
            return Ok(None);
        }

        // SAFETY: read-only Win32 foreground window & owner PID queries.
        let fg = unsafe { GetForegroundWindow() };
        if fg.is_invalid() || fg.0.is_null() {
            self.last_fg_hwnd = 0;
            return Ok(None);
        }
        let mut pid = 0u32;
        // SAFETY: valid out-pointer to u32.
        let _tid = unsafe { GetWindowThreadProcessId(fg, Some(&mut pid)) };
        if pid == 0 {
            self.last_fg_hwnd = 0;
            return Ok(None);
        }
        if let Some(ref allowed) = self.allowed_pids {
            if !allowed.contains(&pid) {
                self.last_fg_hwnd = 0;
                return Ok(None);
            }
        }
        let Some(inc) = process_incarnation(pid) else {
            self.last_fg_hwnd = 0;
            return Ok(None);
        };
        self.last_fg_hwnd = fg.0 as isize;
        Ok(Some(AppIdentity {
            pid,
            launch_epoch_ms: inc.creation_time_100ns,
            app_id: format!("win-pid-{pid}"),
        }))
    }

    fn permissions_granted(&self) -> bool {
        desktop::thread_desktop().is_some() && desktop::input_desktop().is_some()
    }

    fn secure_input_or_desktop_active(&self) -> bool {
        Self::desktop_is_untrusted_or_secure()
    }
}

/// Pure zero-value WinEvent metadata item captured without any COM, UIA, MSAA,
/// `GetWindowTextW`, or `SendMessageW` calls.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WinEventMeta {
    pub event_id: u32,
    pub hwnd_raw: isize,
    pub id_object: i32,
    pub id_child: i32,
    pub sequence: u64,
    pub timestamp_ms: u32,
}

impl WinEventMeta {
    pub fn is_window_opened(self) -> bool {
        self.event_id == EVENT_OBJECT_CREATE && self.id_object == 0
    }

    pub fn is_window_closed(self) -> bool {
        self.event_id == EVENT_OBJECT_DESTROY && self.id_object == 0
    }

    pub fn is_focus_or_foreground(self) -> bool {
        self.event_id == EVENT_OBJECT_FOCUS || self.event_id == EVENT_SYSTEM_FOREGROUND
    }

    pub fn is_selection_or_change(self) -> bool {
        matches!(
            self.event_id,
            EVENT_OBJECT_SELECTION
                | EVENT_OBJECT_NAMECHANGE
                | EVENT_OBJECT_VALUECHANGE
                | EVENT_OBJECT_TEXTSELECTIONCHANGED
        )
    }

    pub fn is_menu_start(self) -> bool {
        self.event_id == EVENT_SYSTEM_MENUSTART
    }

    pub fn is_menu_end(self) -> bool {
        self.event_id == EVENT_SYSTEM_MENUEND
    }

    pub fn is_menu_popup_start(self) -> bool {
        self.event_id == EVENT_SYSTEM_MENUPOPUPSTART
    }

    pub fn is_menu_popup_end(self) -> bool {
        self.event_id == EVENT_SYSTEM_MENUPOPUPEND
    }

    pub fn is_text_selection(self) -> bool {
        self.event_id == EVENT_OBJECT_TEXTSELECTIONCHANGED
    }

    pub fn is_live_region_changed(self) -> bool {
        self.event_id == EVENT_OBJECT_LIVEREGIONCHANGED
    }
}

struct WinEventRing {
    target_pid: u32,
    next_seq: u64,
    dropped: u64,
    events: VecDeque<WinEventMeta>,
    wake: Option<WakeSignal>,
}

impl WinEventRing {
    fn new(target_pid: u32, wake: Option<WakeSignal>) -> Self {
        Self {
            target_pid,
            next_seq: 1,
            dropped: 0,
            events: VecDeque::with_capacity(MAX_WINEVENT_RING),
            wake,
        }
    }

    fn push(&mut self, event_id: u32, hwnd: HWND, id_object: i32, id_child: i32, time_ms: u32) {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        if self.events.len() >= MAX_WINEVENT_RING {
            let _ = self.events.pop_front();
            self.dropped = self.dropped.saturating_add(1);
        }
        self.events.push_back(WinEventMeta {
            event_id,
            hwnd_raw: hwnd.0 as isize,
            id_object,
            id_child,
            sequence: seq,
            timestamp_ms: time_ms,
        });
        if let Some(ref w) = self.wake {
            w.notify();
        }
    }
}

thread_local! {
    static META_RING: RefCell<Option<Arc<Mutex<WinEventRing>>>> = const { RefCell::new(None) };
}

/// Strictly non-blocking, zero-value WinEvent callback.
/// NEVER calls `AccessibleObjectFromEvent`, `GetWindowTextW`, `SendMessageW`,
/// or any UIA/IA2 property getter. Records only kernel-supplied integer metadata.
unsafe extern "system" fn on_meta_winevent(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _event_thread: u32,
    event_time_ms: u32,
) {
    META_RING.with(|cell| {
        let Ok(slot) = cell.try_borrow() else {
            return;
        };
        let Some(ring) = slot.as_ref() else {
            return;
        };
        let Ok(mut guard) = ring.try_lock() else {
            return;
        };
        if guard.target_pid == 0 {
            return;
        }
        guard.push(event, hwnd, id_object, id_child, event_time_ms);
    });
}

struct WinEventWorker {
    thread_id: u32,
    alive: Arc<AtomicBool>,
    ring: Arc<Mutex<WinEventRing>>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl WinEventWorker {
    fn start(target_pid: u32, wake: Option<WakeSignal>) -> Result<Self, LifecycleFailure> {
        if target_pid == 0 {
            return Err(LifecycleFailure::SubscriptionAttachFailed);
        }
        let ring = Arc::new(Mutex::new(WinEventRing::new(target_pid, wake)));
        let alive = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = mpsc::channel::<Result<u32, ()>>();

        let worker_ring = Arc::clone(&ring);
        let worker_alive = Arc::clone(&alive);
        let handle = std::thread::Builder::new()
            .name(format!("aa-winevent-meta-{target_pid}"))
            .spawn(move || {
                // Ensure the thread message queue exists before publishing tid.
                let mut init_msg = MSG::default();
                // SAFETY: thread-local message queue initialization.
                let _ = unsafe { PeekMessageW(&mut init_msg, None, 0, 0, PM_NOREMOVE) };
                // SAFETY: plain kernel thread ID lookup.
                let tid = unsafe { GetCurrentThreadId() };

                META_RING.with(|cell| {
                    *cell.borrow_mut() = Some(worker_ring);
                });

                let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
                // Kernel-PID-scoped hooks: Windows delivers events ONLY for `target_pid`.
                // SAFETY: valid out-of-context callback; unhooked before thread exits.
                let h_fg = unsafe {
                    SetWinEventHook(
                        EVENT_SYSTEM_FOREGROUND,
                        EVENT_SYSTEM_MENUPOPUPEND,
                        None,
                        Some(on_meta_winevent),
                        target_pid,
                        0,
                        flags,
                    )
                };
                // SAFETY: valid out-of-context callback; unhooked before thread exits.
                let h_obj = unsafe {
                    SetWinEventHook(
                        EVENT_OBJECT_CREATE,
                        EVENT_OBJECT_LIVEREGIONCHANGED,
                        None,
                        Some(on_meta_winevent),
                        target_pid,
                        0,
                        flags,
                    )
                };

                if h_fg.is_invalid() || h_obj.is_invalid() {
                    // Roll back any partial hook registration cleanly.
                    if !h_fg.is_invalid() {
                        // SAFETY: hook registered above on this thread.
                        let _ = unsafe { UnhookWinEvent(h_fg) };
                    }
                    if !h_obj.is_invalid() {
                        // SAFETY: hook registered above on this thread.
                        let _ = unsafe { UnhookWinEvent(h_obj) };
                    }
                    META_RING.with(|cell| {
                        *cell.borrow_mut() = None;
                    });
                    let _ = ready_tx.send(Err(()));
                    return;
                }

                worker_alive.store(true, Ordering::Release);
                let _ = ready_tx.send(Ok(tid));

                let mut msg = MSG::default();
                // SAFETY: standard thread-local message loop until WM_QUIT.
                while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {}

                worker_alive.store(false, Ordering::Release);
                // SAFETY: hooks registered on this thread above.
                let _ = unsafe { UnhookWinEvent(h_obj) };
                let _ = unsafe { UnhookWinEvent(h_fg) };
                META_RING.with(|cell| {
                    *cell.borrow_mut() = None;
                });
            })
            .map_err(|_| LifecycleFailure::SubscriptionAttachFailed)?;

        match ready_rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Ok(thread_id)) => Ok(Self {
                thread_id,
                alive,
                ring,
                join: Some(handle),
            }),
            _ => {
                let _ = handle.join();
                Err(LifecycleFailure::SubscriptionAttachFailed)
            }
        }
    }

    fn stop_bounded(&mut self) -> bool {
        if self.thread_id != 0 {
            // SAFETY: posting WM_QUIT to our own worker thread ID.
            let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        }
        let deadline = Instant::now() + Duration::from_millis(1500);
        while self.alive.load(Ordering::Acquire) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        if !self.alive.load(Ordering::Acquire) {
            if let Some(handle) = self.join.take() {
                let _ = handle.join();
            }
            true
        } else {
            // Never hang indefinitely on an unresponsive worker; caller reports failure.
            let _ = self.join.take();
            false
        }
    }
}

impl Drop for WinEventWorker {
    fn drop(&mut self) {
        let _ = self.stop_bounded();
    }
}

/// Truly zero-value, kernel-PID-scoped Windows per-application metadata
/// subscription port backed by Win32 `SetWinEventHook`.
///
/// Guarantees ZERO pre-read acquisition of `Value`, `Name`, `Description`,
/// `HelpText`, `SelectedText`, or any COM/UIA/IA2 attribute inside the event
/// callback. Replaces `xa11y 0.17.2` window subscriptions in production until
/// upstream `xa11y` ships `EventTargetPolicy::MetadataOnly`.
pub struct WindowsWinEventMetadataSubscriptions {
    next_id: u64,
    wake: Option<WakeSignal>,
    active: HashMap<u64, WinEventWorker>,
}

impl Default for WindowsWinEventMetadataSubscriptions {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsWinEventMetadataSubscriptions {
    pub fn new() -> Self {
        Self::with_wake(None)
    }

    pub fn with_wake(wake: Option<WakeSignal>) -> Self {
        Self {
            next_id: 1,
            wake,
            active: HashMap::new(),
        }
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    pub fn is_alive(&self, subscription_id: u64) -> bool {
        self.active
            .get(&subscription_id)
            .is_some_and(|w| w.alive.load(Ordering::Acquire))
    }

    /// Pop the next metadata-only WinEvent and current drop count without blocking.
    pub fn try_pop_metadata(&self, subscription_id: u64) -> Option<(WinEventMeta, u64)> {
        let worker = self.active.get(&subscription_id)?;
        let mut guard = worker.ring.lock().ok()?;
        let ev = guard.events.pop_front()?;
        Some((ev, guard.dropped))
    }

    /// Bounded poll waiting up to `timeout` for a zero-value WinEvent metadata item.
    pub fn poll_metadata(
        &self,
        subscription_id: u64,
        timeout: Duration,
    ) -> Option<(WinEventMeta, u64)> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(hit) = self.try_pop_metadata(subscription_id) {
                return Some(hit);
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl PerAppSubscriptionPort for WindowsWinEventMetadataSubscriptions {
    fn attach(&mut self, app: &AppIdentity, _app_epoch: u64) -> Result<u64, LifecycleFailure> {
        let worker = WinEventWorker::start(app.pid, self.wake.clone())?;
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1).max(1);
        self.active.insert(id, worker);
        Ok(id)
    }

    fn retire(&mut self, subscription_id: u64) -> Result<(), LifecycleFailure> {
        if let Some(mut worker) = self.active.remove(&subscription_id) {
            if !worker.stop_bounded() {
                return Err(LifecycleFailure::WorkerUnresponsive);
            }
        }
        Ok(())
    }
}

/// Real Windows keyboard input-safety port governed directly by
/// [`target_gate`].
///
/// Guarantees:
/// - `is_fail_open()` always queries `target_gate::current() != TargetAuthority::Admitted`,
///   never a stale local boolean.
/// - Attaching an application revokes stale focus and stays strictly fail-open
///   until a verified non-zero `(fg_hwnd, focus_hwnd, pid, creation_time_100ns)`
///   is positively admitted via `target_gate::admit_target`.
pub struct WindowsInputSafety {
    scoped_app: Option<(u32, u64)>,
    last_verified: Option<VerifiedTarget>,
}

impl Default for WindowsInputSafety {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsInputSafety {
    pub fn new() -> Self {
        let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
        Self {
            scoped_app: None,
            last_verified: None,
        }
    }

    /// Admit keyboard authority ONLY for a live verified non-protected focused
    /// control belonging to the currently scoped application.
    pub fn admit_verified_windows_focus(
        &mut self,
        pid: u32,
        creation_time_100ns: u64,
        fg_hwnd: isize,
        focus_hwnd: isize,
    ) -> bool {
        if pid == 0
            || creation_time_100ns == 0
            || fg_hwnd == 0
            || focus_hwnd == 0
            || self.scoped_app != Some((pid, creation_time_100ns))
        {
            self.revoke_focus_fail_open();
            return false;
        }
        let verified = target_gate::admit_target(pid, creation_time_100ns, fg_hwnd, focus_hwnd);
        if verified.authority == TargetAuthority::Admitted
            && verified.pid == pid
            && verified.creation_time_100ns == creation_time_100ns
            && verified.fg_hwnd == fg_hwnd
            && verified.focus_hwnd == focus_hwnd
            && verified.generation != 0
        {
            self.last_verified = Some(verified);
            true
        } else {
            self.revoke_focus_fail_open();
            false
        }
    }

    pub fn last_verified(&self) -> Option<VerifiedTarget> {
        self.last_verified
    }
}

impl InputSafetyPort for WindowsInputSafety {
    fn admit_app(&mut self, app: &AppIdentity, _app_epoch: u64, target_generation: u64) -> bool {
        if app.pid == 0 || app.launch_epoch_ms == 0 || target_generation == 0 {
            self.revoke_fail_open();
            return false;
        }
        // Revoke any stale focus binding from a prior app; remain strictly
        // fail-open until verified focus HWND admission succeeds.
        let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
        self.last_verified = None;
        self.scoped_app = Some((app.pid, app.launch_epoch_ms));
        true
    }

    fn admit_verified_focus(
        &mut self,
        app: &AppIdentity,
        _app_epoch: u64,
        target_generation: u64,
        focus_identity: u64,
    ) -> bool {
        if target_generation == 0 || focus_identity == 0 {
            self.revoke_focus_fail_open();
            return false;
        }
        let focus_hwnd = focus_identity as isize;
        // Require non-zero foreground/focus HWND; when a caller provides a
        // focused HWND identity directly without a separate fg HWND, bind both
        // to the verified handle (exact split fg/focus binding is available via
        // `admit_verified_windows_focus`).
        self.admit_verified_windows_focus(app.pid, app.launch_epoch_ms, focus_hwnd, focus_hwnd)
    }

    fn revoke_focus_fail_open(&mut self) {
        let _ = target_gate::revoke(TargetAuthority::ProtectedFailOpen);
        self.last_verified = None;
    }

    fn revoke_fail_open(&mut self) {
        self.scoped_app = None;
        self.last_verified = None;
        let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
    }

    fn is_fail_open(&self) -> bool {
        target_gate::current() != TargetAuthority::Admitted
    }
}

/// Output mode for [`WindowsNativeSpeechSink`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WindowsSpeechMode {
    /// Real native OneCore (`SynthesizeTextToStreamAsync`) or SAPI 5
    /// (`SpMemoryStream`) synthesis strictly to memory buffers: verifies exact
    /// voice selection, COM/WinRT rate/volume readback, non-zero PCM output,
    /// and cancellation without emitting audible sound.
    SilentMemorySynthesis,
    /// Production isolated audio-capture output sink: runs the exact chunked
    /// `speech_chunks` -> OneCore synthesis -> WAV parse -> silence trim ->
    /// chunk-by-chunk capture delivery loop + RMS waveform verification +
    /// device-change/suspend/resume/recovery lifecycle (`human_audible_verified=false`).
    IsolatedAudioCapture,
    /// Real native OneCore WASAPI / SAPI 5 speaker audio output.
    /// Requires explicit owner authorization.
    LiveAudible,
}

/// Measured real native Windows synthesizer sample (strictly distinguished from
/// in-process pipeline latency and human-confirmed acoustic onset).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowsNativeSpeechSample {
    pub stream_id: u64,
    pub output_epoch: u64,
    pub voice_id: String,
    pub applied_rate_milli: u32,
    pub applied_volume: u16,
    pub sample_rate: u32,
    pub pcm_bytes: usize,
    pub submit_us: u64,
    pub first_pcm_us: u64,
    pub first_output_buffer_us: u64,
    pub synth_us: u64,
    pub non_silent_frames: u64,
    pub rms_energy_milli: u32,
    pub chunks_delivered: u32,
    pub device_epoch: u64,
    pub human_audible_verified: bool,
}

enum RealWindowsEngine {
    OneCore(OneCoreEngine),
    Sapi5(Sapi5Engine),
}

/// Real production Windows [`NativeSpeechSink`] owning a live persistent
/// [`OneCoreEngine`] or [`Sapi5Engine`].
///
/// Guarantees:
/// - Engine initialization failure returns `Err(SinkError::Unavailable)` and
///   NEVER pretends tuning or submission succeeded.
/// - Refuses `RemoteOnly` (Edge/Natural) voices before any engine call.
/// - Performs live WinRT/COM voice, rate, and volume readback verification.
pub struct WindowsNativeSpeechSink {
    provider: Provider,
    mode: WindowsSpeechMode,
    engine: RealWindowsEngine,
    catalog: Vec<OwnedCatalogVoice>,
    next_stream_id: u64,
    pending_callbacks: VecDeque<NativeCallback>,
    live_in_flight: Option<(u64, u64, Instant)>,
    last_submitted: Option<(u64, u64)>,
    submitted_streams: u64,
    pub samples: Vec<WindowsNativeSpeechSample>,
    pub recorded: Vec<RecordedSpeech>,
    pub cancel_ack_samples_us: Vec<u64>,
    pub cancel_calls: u64,
}

impl WindowsNativeSpeechSink {
    pub fn new(provider: Provider, mode: WindowsSpeechMode) -> Result<Self, SinkError> {
        let engine = match provider {
            Provider::WindowsOneCore => RealWindowsEngine::OneCore(
                OneCoreEngine::new().map_err(|_| SinkError::Unavailable)?,
            ),
            Provider::WindowsSapi5 => {
                RealWindowsEngine::Sapi5(Sapi5Engine::new().map_err(|_| SinkError::Unavailable)?)
            }
            Provider::MacAvSpeech | Provider::LinuxSpeechDispatcher => {
                return Err(SinkError::Unavailable)
            }
        };
        let catalog = enumerate_provider_catalog(provider).map_err(|_| SinkError::Unavailable)?;
        Ok(Self {
            provider,
            mode,
            engine,
            catalog,
            next_stream_id: 1,
            pending_callbacks: VecDeque::with_capacity(64),
            live_in_flight: None,
            last_submitted: None,
            submitted_streams: 0,
            samples: Vec::new(),
            recorded: Vec::new(),
            cancel_ack_samples_us: Vec::new(),
            cancel_calls: 0,
        })
    }

    pub fn mode(&self) -> WindowsSpeechMode {
        self.mode
    }

    pub fn pop_callback(&mut self) -> Option<NativeCallback> {
        if let Some(cb) = self.pending_callbacks.pop_front() {
            return Some(cb);
        }
        if self.mode == WindowsSpeechMode::LiveAudible {
            if let Some((stream_id, output_epoch, submitted_at)) = self.live_in_flight {
                if !self.is_busy() && submitted_at.elapsed() >= Duration::from_millis(60) {
                    self.live_in_flight = None;
                    self.pending_callbacks.push_back(NativeCallback {
                        stream_id,
                        output_epoch,
                        kind: NativeCallbackKind::BackingReleased,
                    });
                    return Some(NativeCallback {
                        stream_id,
                        output_epoch,
                        kind: NativeCallbackKind::Finished,
                    });
                }
            }
        }
        None
    }

    pub fn last_stream(&self) -> Option<(u64, u64)> {
        self.last_submitted
    }
    pub fn submitted_streams(&self) -> u64 {
        self.submitted_streams
    }
}

impl NativeSpeechSink for WindowsNativeSpeechSink {
    fn provider(&self) -> Provider {
        self.provider
    }

    fn catalog(&self) -> Vec<OwnedCatalogVoice> {
        self.catalog.clone()
    }

    fn select_and_verify(
        &mut self,
        voice_id: &str,
        rate: i16,
        volume: u16,
    ) -> Result<VerifiedTuning, SinkError> {
        if !(-10..=10).contains(&rate) || volume > 100 {
            return Err(SinkError::TuningRejected);
        }
        let Some(entry) = self
            .catalog
            .iter()
            .find(|v| v.provider == self.provider && v.opaque_id == voice_id)
        else {
            return Err(SinkError::VoiceNotFound);
        };
        if !entry.is_verified_local() {
            return Err(SinkError::RemoteVoiceRefused);
        }
        match &mut self.engine {
            RealWindowsEngine::OneCore(oc) => {
                let actual_id = oc
                    .set_voice_verified(voice_id)
                    .map_err(|_| SinkError::VoiceNotFound)?;
                if actual_id != voice_id {
                    return Err(SinkError::ReadbackMismatch);
                }
                let _rate_milli = oc
                    .set_rate_verified(i32::from(rate))
                    .map_err(|_| SinkError::ReadbackMismatch)?;
                let actual_vol = oc
                    .set_volume_verified(volume)
                    .map_err(|_| SinkError::ReadbackMismatch)?;
                if actual_vol.abs_diff(volume) > 1 {
                    return Err(SinkError::ReadbackMismatch);
                }
            }
            RealWindowsEngine::Sapi5(s5) => {
                s5.set_voice(voice_id)
                    .map_err(|_| SinkError::VoiceNotFound)?;
                if s5.active_voice_id().as_deref() != Some(voice_id) {
                    return Err(SinkError::ReadbackMismatch);
                }
                s5.set_rate(i32::from(rate))
                    .map_err(|_| SinkError::ReadbackMismatch)?;
                if s5.get_rate() != i32::from(rate) {
                    return Err(SinkError::ReadbackMismatch);
                }
                s5.set_volume(volume)
                    .map_err(|_| SinkError::ReadbackMismatch)?;
                if s5.get_volume() != volume {
                    return Err(SinkError::ReadbackMismatch);
                }
            }
        }
        Ok(VerifiedTuning {
            provider: self.provider,
            voice_id: entry.opaque_id.clone(),
            applied_rate: rate,
            applied_volume: volume,
        })
    }

    fn submit(
        &mut self,
        text: &str,
        voice_id: &str,
        rate: i16,
        volume: u16,
        interrupt: bool,
        output_epoch: u64,
        mark: Option<u64>,
    ) -> Result<u64, SinkError> {
        let stream_id = self.next_stream_id;
        self.next_stream_id = self.next_stream_id.saturating_add(1).max(1);

        match self.mode {
            WindowsSpeechMode::SilentMemorySynthesis | WindowsSpeechMode::IsolatedAudioCapture => {
                let use_capture = self.mode == WindowsSpeechMode::IsolatedAudioCapture;
                let receipt = match &mut self.engine {
                    RealWindowsEngine::OneCore(oc) => {
                        if use_capture {
                            oc.synthesize_isolated_capture(text, interrupt)
                                .map_err(|_| SinkError::SubmitFailed)?
                        } else {
                            oc.synthesize_silent(text, interrupt)
                                .map_err(|_| SinkError::SubmitFailed)?
                        }
                    }
                    RealWindowsEngine::Sapi5(s5) => s5
                        .synthesize_silent_pcm(text)
                        .map_err(|_| SinkError::SubmitFailed)?,
                };
                if receipt.pcm_bytes == 0 {
                    return Err(SinkError::SubmitFailed);
                }
                allaloud_runtime::speech::multilingual::retain_native_sample(
                    &mut self.samples,
                    WindowsNativeSpeechSample {
                        stream_id,
                        output_epoch,
                        voice_id: receipt.voice_id,
                        applied_rate_milli: receipt.applied_rate_milli,
                        applied_volume: receipt.applied_volume,
                        sample_rate: receipt.sample_rate,
                        pcm_bytes: receipt.pcm_bytes,
                        submit_us: receipt.submit_us,
                        first_pcm_us: receipt.first_pcm_us,
                        first_output_buffer_us: receipt.first_output_buffer_us,
                        synth_us: receipt.synth_us,
                        non_silent_frames: receipt.non_silent_frames,
                        rms_energy_milli: receipt.rms_energy_milli,
                        chunks_delivered: receipt.chunks_delivered,
                        device_epoch: receipt.device_epoch,
                        human_audible_verified: false,
                    },
                    self.mode == WindowsSpeechMode::LiveAudible,
                );
                self.pending_callbacks.push_back(NativeCallback {
                    stream_id,
                    output_epoch,
                    kind: NativeCallbackKind::Started,
                });
                self.pending_callbacks.push_back(NativeCallback {
                    stream_id,
                    output_epoch,
                    kind: NativeCallbackKind::Finished,
                });
                self.pending_callbacks.push_back(NativeCallback {
                    stream_id,
                    output_epoch,
                    kind: NativeCallbackKind::BackingReleased,
                });
            }
            WindowsSpeechMode::LiveAudible => {
                let t0 = Instant::now();
                let res = match &mut self.engine {
                    RealWindowsEngine::OneCore(oc) => match mark {
                        Some(m) => oc.speak_marked(text, m, 0, interrupt),
                        None => oc.speak(text, interrupt),
                    },
                    RealWindowsEngine::Sapi5(s5) => match mark {
                        Some(m) => s5.speak_marked(text, m, 0, interrupt),
                        None => s5.speak(text, interrupt),
                    },
                };
                res.map_err(|_| SinkError::SubmitFailed)?;
                let submit_us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);
                let dev_epoch = self.device_epoch();
                allaloud_runtime::speech::multilingual::retain_native_sample(
                    &mut self.samples,
                    WindowsNativeSpeechSample {
                        stream_id,
                        output_epoch,
                        voice_id: voice_id.to_owned(),
                        applied_rate_milli: 0,
                        applied_volume: volume,
                        sample_rate: 0,
                        pcm_bytes: 0,
                        submit_us,
                        first_pcm_us: 0,
                        first_output_buffer_us: 0,
                        synth_us: 0,
                        non_silent_frames: 0,
                        rms_energy_milli: 0,
                        chunks_delivered: 0,
                        device_epoch: dev_epoch,
                        human_audible_verified: false,
                    },
                    self.mode == WindowsSpeechMode::LiveAudible,
                );
                self.live_in_flight = Some((stream_id, output_epoch, Instant::now()));
                self.pending_callbacks.push_back(NativeCallback {
                    stream_id,
                    output_epoch,
                    kind: NativeCallbackKind::Started,
                });
            }
        }

        self.last_submitted = Some((output_epoch, stream_id));
        self.submitted_streams = self.submitted_streams.saturating_add(1);
        // Raw ordinary text is diagnostic-only, never a live session history.
        if self.mode != WindowsSpeechMode::LiveAudible {
            self.recorded.push(RecordedSpeech {
                stream_id,
                output_epoch,
                voice_id: voice_id.to_owned(),
                rate,
                volume,
                text: text.to_owned(),
                interrupt,
                mark,
            });
        }
        Ok(stream_id)
    }

    fn cancel_active(&mut self) -> Result<(), SinkError> {
        let ack_us = match &mut self.engine {
            RealWindowsEngine::OneCore(oc) => {
                oc.cancel_ack_us().map_err(|_| SinkError::CancelFailed)?
            }
            RealWindowsEngine::Sapi5(s5) => {
                s5.cancel_ack_us().map_err(|_| SinkError::CancelFailed)?
            }
        };
        allaloud_runtime::speech::multilingual::retain_native_sample(
            &mut self.cancel_ack_samples_us,
            ack_us,
            self.mode == WindowsSpeechMode::LiveAudible,
        );
        self.cancel_calls = self.cancel_calls.saturating_add(1);
        if self.mode != WindowsSpeechMode::LiveAudible {
            self.pending_callbacks.clear();
        }
        if let Some((stream_id, output_epoch, _)) = self.live_in_flight.take() {
            self.pending_callbacks.push_back(NativeCallback {
                stream_id,
                output_epoch,
                kind: NativeCallbackKind::Cancelled,
            });
            self.pending_callbacks.push_back(NativeCallback {
                stream_id,
                output_epoch,
                kind: NativeCallbackKind::BackingReleased,
            });
        }
        Ok(())
    }

    fn is_busy(&self) -> bool {
        match self.mode {
            WindowsSpeechMode::SilentMemorySynthesis | WindowsSpeechMode::IsolatedAudioCapture => {
                !self.pending_callbacks.is_empty()
            }
            WindowsSpeechMode::LiveAudible => match &self.engine {
                RealWindowsEngine::OneCore(oc) => oc.is_speaking(),
                RealWindowsEngine::Sapi5(s5) => s5.is_speaking(),
            },
        }
    }

    fn suspend(&mut self) -> Result<(), SinkError> {
        self.pending_callbacks.clear();
        self.live_in_flight = None;
        match &mut self.engine {
            RealWindowsEngine::OneCore(oc) => oc.suspend().map_err(|_| SinkError::CancelFailed),
            RealWindowsEngine::Sapi5(s5) => s5.stop().map_err(|_| SinkError::CancelFailed),
        }
    }

    fn resume(&mut self) -> Result<(), SinkError> {
        match &mut self.engine {
            RealWindowsEngine::OneCore(oc) => oc.resume().map_err(|_| SinkError::Unavailable),
            RealWindowsEngine::Sapi5(_) => Ok(()),
        }
    }

    fn on_audio_device_change(&mut self) -> Result<(), SinkError> {
        self.pending_callbacks.clear();
        match &mut self.engine {
            RealWindowsEngine::OneCore(oc) => oc
                .notify_device_change()
                .map_err(|_| SinkError::CancelFailed),
            RealWindowsEngine::Sapi5(s5) => s5.stop().map_err(|_| SinkError::CancelFailed),
        }
    }

    fn recover(&mut self) -> Result<(), SinkError> {
        self.pending_callbacks.clear();
        self.engine = match self.provider {
            Provider::WindowsOneCore => RealWindowsEngine::OneCore(
                OneCoreEngine::new().map_err(|_| SinkError::Unavailable)?,
            ),
            Provider::WindowsSapi5 => {
                RealWindowsEngine::Sapi5(Sapi5Engine::new().map_err(|_| SinkError::Unavailable)?)
            }
            Provider::MacAvSpeech | Provider::LinuxSpeechDispatcher => {
                return Err(SinkError::Unavailable)
            }
        };
        Ok(())
    }

    fn device_epoch(&self) -> u64 {
        match &self.engine {
            RealWindowsEngine::OneCore(oc) => oc.device_epoch(),
            RealWindowsEngine::Sapi5(_) => 1,
        }
    }
}

/// Test-only synthetic fixture wrapper around upstream `xa11y 0.17.2`
/// `App::subscribe_with(["window_opened", "window_closed"])`.
///
/// NOT USED IN PRODUCTION: audit of `xa11y-windows-0.17.2/src/uia.rs:9955,10281`
/// confirmed `WatchHandler` registers on the desktop root with `BATCH_PROPERTIES`
/// (including `UIA_ValueValuePropertyId`, `Name`, `FullDescription`, `HelpText`)
/// and snapshots before returning. Production code uses
/// [`WindowsWinEventMetadataSubscriptions`] until upstream ships
/// `EventTargetPolicy::MetadataOnly`.
#[cfg(test)]
pub struct WindowsXa11yMetadataSubscriptions {
    next_id: u64,
    active: HashMap<u64, xa11y::Subscription>,
}

#[cfg(test)]
impl Default for WindowsXa11yMetadataSubscriptions {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
impl WindowsXa11yMetadataSubscriptions {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            active: HashMap::new(),
        }
    }
    pub fn active_count(&self) -> usize {
        self.active.len()
    }
}

#[cfg(test)]
impl PerAppSubscriptionPort for WindowsXa11yMetadataSubscriptions {
    fn attach(&mut self, app: &AppIdentity, _app_epoch: u64) -> Result<u64, LifecycleFailure> {
        let provider = xa11y::provider_for_backend("uia")
            .map_err(|_| LifecycleFailure::SubscriptionAttachFailed)?;
        let xa_app = xa11y::App::by_pid_with(provider, app.pid, Duration::from_secs(3))
            .map_err(|_| LifecycleFailure::SubscriptionAttachFailed)?;
        let subscription = xa_app
            .subscribe_with(
                &xa11y::SubscribeOptions::new()
                    .kinds(["window_opened", "window_closed"])
                    .buffer(32),
            )
            .map_err(|_| LifecycleFailure::SubscriptionAttachFailed)?;
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1).max(1);
        self.active.insert(id, subscription);
        Ok(id)
    }
    fn retire(&mut self, subscription_id: u64) -> Result<(), LifecycleFailure> {
        let _ = self.active.remove(&subscription_id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_input_safety_refuses_unknown_focus_and_tracks_live_target_gate() {
        let mut safety = WindowsInputSafety::new();
        assert!(safety.is_fail_open());

        let invalid = AppIdentity {
            pid: 0,
            launch_epoch_ms: 0,
            app_id: "invalid".into(),
        };
        assert!(!safety.admit_app(&invalid, 1, 1));
        assert!(safety.is_fail_open());

        let app = AppIdentity {
            pid: 4242,
            launch_epoch_ms: 99_001,
            app_id: "win-app-a".into(),
        };
        // App attach MUST stay strictly fail-open until verified non-zero focus HWND arrives.
        assert!(safety.admit_app(&app, 1, 1));
        assert!(safety.is_fail_open());

        // Zero HWND is refused.
        assert!(!safety.admit_verified_windows_focus(4242, 99_001, 0x100, 0));
        assert!(safety.is_fail_open());

        // Verified focus HWND admits cleanly.
        assert!(safety.admit_verified_windows_focus(4242, 99_001, 0x100, 0x200));
        assert!(!safety.is_fail_open());

        // External target_gate revoke immediately reflects in is_fail_open().
        let _ = target_gate::revoke(TargetAuthority::ProtectedFailOpen);
        assert!(safety.is_fail_open());

        // Different app cannot hijack scoped app admission.
        assert!(!safety.admit_verified_windows_focus(4243, 99_001, 0x100, 0x200));
        assert!(safety.is_fail_open());

        target_gate::reset_unrestricted();
    }

    #[test]
    fn windows_foreground_discovery_rejects_expired_or_mismatched_pid() {
        let mut disc = WindowsForegroundDiscovery::scoped_to_fixtures(vec![std::process::id()]);
        // Mismatched creation timestamp must fail closed to None.
        disc.set_owned_fixture_target(Some(AppIdentity {
            pid: std::process::id(),
            launch_epoch_ms: 1,
            app_id: "stale-pid".into(),
        }));
        assert_eq!(disc.current_foreground(), Ok(None));

        // Exact live incarnation succeeds when on an ordinary interactive desktop.
        if let Some(inc) = process_incarnation(std::process::id()) {
            let live = AppIdentity {
                pid: inc.pid,
                launch_epoch_ms: inc.creation_time_100ns,
                app_id: "self-live".into(),
            };
            disc.set_owned_fixture_target(Some(live.clone()));
            if disc.permissions_granted() && !disc.secure_input_or_desktop_active() {
                assert_eq!(disc.current_foreground(), Ok(Some(live)));
            }
        }

        // Live desktop mode never panics and returns valid PID+incarnation when foreground exists.
        let mut live_disc = WindowsForegroundDiscovery::live_desktop();
        let res = live_disc.current_foreground();
        assert!(res.is_ok());
    }
}
