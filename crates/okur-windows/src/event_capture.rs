//! The live capture of accessibility events: WinEvent and UI Automation hooks on a thread of
//! their own, each event read into a `TraceEvent` (`okur_windows_model::event_trace`) as it
//! happens. The screen reader consumes the stream (`run_live`), the harness records it
//! (`run_recording`, written to a trace file by `okur-lab trace`), and parity replays the
//! recordings through the same converter.

use crate::native_context::{NativeNotificationOrigin, NativeObservationLifetime};
use crate::uia_capture::{
    automation, column_headers_of, focus_chain_from, focus_context_of, focus_subtree_of,
    focused_element, window_subtree, window_text, with_properties,
};
use okur_windows_model::event_trace::{
    event_name, keeps_dialog_read, TraceEvent, TraceObject, TracePoint, UIA_FOCUS_WINDOWS,
    UIA_SELECTION_PROCESSES,
};
use okur_windows_model::uia_snapshot::UiaNode;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use windows::core::implement;
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    AccessibleObjectFromEvent, IAccessible, IUIAutomation, SetWinEventHook, UnhookWinEvent,
    HWINEVENTHOOK,
};
use windows::Win32::UI::Accessibility::{
    IUIAutomationElement, IUIAutomationEventHandler, IUIAutomationEventHandler_Impl,
    IUIAutomationFocusChangedEventHandler, IUIAutomationFocusChangedEventHandler_Impl,
    IUIAutomationNotificationEventHandler, IUIAutomationNotificationEventHandler_Impl,
    NotificationKind, NotificationProcessing, TreeScope_Subtree, UIA_LiveRegionChangedEventId,
    UIA_SelectionItem_ElementSelectedEventId, UIA_Window_WindowOpenedEventId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetWindowThreadProcessId, MsgWaitForMultipleObjects, PeekMessageW,
    TranslateMessage, MSG, PM_NOREMOVE, PM_REMOVE, QS_ALLINPUT,
};

const WINEVENT_OUTOFCONTEXT: u32 = 0x0000;
const WINEVENT_SKIPOWNPROCESS: u32 = 0x0002;

/// How soon a focus event naming the focused element again is a repeat of the last one.
const REPEATED_FOCUS: std::time::Duration = std::time::Duration::from_millis(1000);
/// How soon after a focus a selection or value change of the same element is its echo.
const FOCUS_ECHO: std::time::Duration = std::time::Duration::from_millis(300);
/// A WinEvent about an object itself rather than one of its children.
const CHILDID_SELF: i32 = 0;

/// A focus event that was read: the element it named, when, its event's window and MSAA
/// object.
#[derive(Clone)]
struct SeenFocus {
    element: IUIAutomationElement,
    at: std::time::Instant,
    window: isize,
    object: i32,
}

impl SeenFocus {
    /// Whether `element` is this focus's element, named again within `within`.
    fn names(
        &self,
        uia: &IUIAutomation,
        element: &IUIAutomationElement,
        within: std::time::Duration,
    ) -> bool {
        self.at.elapsed() < within
                // SAFETY: comparing two valid automation elements.
                && unsafe { uia.CompareElements(element, &self.element) }
                    .is_ok_and(|same| same.as_bool())
    }
}

/// Native notification receipt evidence stays outside the replay schema.
/// Registration-local ordinals distinguish receipts, not semantic causal
/// events. They cannot establish C1 source identity or pair a chess move.
pub(crate) struct NativeNotificationEvidence {
    pub ordinal: u64,
    pub received_at: u128,
    pub kind: i32,
    pub processing: i32,
    pub has_activity: bool,
    pub sender_pid: u32,
    pub original_foreground: isize,
    pub foreground_source: bool,
    // Original content-free window/process receipt. Absence is not a
    // positive source correlation, and never authorizes a typed event.
    pub origin: Option<NativeNotificationOrigin>,
}

struct NativeNotificationCapture {
    notification: okur_windows_model::event_trace::TraceNotification,
    evidence: NativeNotificationEvidence,
}

type NativeTraceSink = Box<dyn FnMut(TraceEvent, Option<NativeNotificationEvidence>)>;

struct TraceState {
    /// Receives every event: the trace file, or the live screen reader.
    sink: NativeTraceSink,
    uia: Option<IUIAutomation>,
    count: usize,
    /// Feeding the live screen reader: events it does not use are dropped before any
    /// cross-process read, and live-region pages are captured elsewhere.
    live: bool,
    /// The last focus event about a whole object (not a child item): the same element
    /// named again right after is not read twice.
    last_object_focus: Option<SeenFocus>,
    /// The last focus event read, of any kind: a selection or value change for its
    /// element right after is its echo.
    last_focus_read: Option<SeenFocus>,
    /// A foreground change for which a usable focus has not yet arrived.
    foreground_recovery: ForegroundRecovery,
    /// Told when the page in front changes (live only), at most every
    /// [`PAGE_CHANGE_INTERVAL`].
    page_changed: Option<Box<dyn FnMut(PageChange)>>,
    page_changed_at: Option<std::time::Instant>,
    /// Page changes not told since the last one, for the debug log.
    page_changes_dropped: usize,
    /// Tracing (not live): every page change is recorded as a `page_change` event, with
    /// its object and nothing read (`okur-lab trace --page-changes`).
    record_page_changes: bool,
    /// Where the mouse pointer was when last looked at.
    last_mouse: Option<[i32; 2]>,
    /// When the mouse last moved, until what it points to is traced where it rests.
    mouse_moved_at: Option<std::time::Instant>,
    /// The controls of the dialog in front as last read, for the next focus in it.
    dialog_read: Option<DialogRead>,
    /// The object of the last focus event, by window and object id: the one NetUI state
    /// change that is read.
    focused_object: Option<(isize, i32)>,
}

/// A foreground or native keyboard-focus window transition gets a bounded
/// recovery budget. A missing/unusable final capture may also reopen it
/// once without a transition (e.g. a burst ends back on the original control).
#[derive(Default)]
struct ForegroundRecovery {
    target: (isize, isize),
    attempts: usize,
    next: Option<std::time::Instant>,
}

impl ForegroundRecovery {
    const DELAYS: [std::time::Duration; 3] = [
        std::time::Duration::from_millis(250),
        std::time::Duration::from_millis(500),
        std::time::Duration::from_secs(1),
    ];

    fn confirm(&mut self, target: (isize, isize)) {
        if target.0 != 0 && target.1 != 0 {
            self.target = target;
            self.attempts = 0;
            self.next = None;
        }
    }

    fn observe(&mut self, target: (isize, isize), now: std::time::Instant) {
        if target.0 != 0 && target.1 != 0 && self.target != target {
            self.target = target;
            self.attempts = 0;
            self.next = Self::DELAYS.first().map(|delay| now + *delay);
        }
    }

    fn miss(&mut self, target: (isize, isize), now: std::time::Instant) {
        self.observe(target, now);
        if self.target == target
            && target.0 != 0
            && target.1 != 0
            && self.attempts == 0
            && self.next.is_none()
        {
            self.next = Self::DELAYS.first().map(|delay| now + *delay);
        }
    }

    fn due(&mut self, target: (isize, isize), now: std::time::Instant) -> bool {
        if target.0 == 0 || target.1 == 0 {
            return false;
        }
        self.observe(target, now);
        if self.next.is_none_or(|next| now < next) {
            return false;
        }
        self.attempts += 1;
        self.next = Self::DELAYS.get(self.attempts).map(|delay| now + *delay);
        true
    }
}

fn recover_foreground_focus() {
    if live_failed() {
        return;
    }
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    // SAFETY: read-only queries, no native accessibility calls on this path.
    let front = unsafe { GetForegroundWindow() };
    let focused = keyboard_focus_window();
    let target = (front.0 as isize, focused.0 as isize);
    let due = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let Some(state) = state.as_mut().filter(|s| s.live) else {
            return false;
        };
        if !state
            .foreground_recovery
            .due(target, std::time::Instant::now())
        {
            return false;
        }
        state.last_object_focus = None;
        true
    });
    // SAFETY: verify both targets immediately before the recovery read.
    if due && unsafe { GetForegroundWindow() } == front && keyboard_focus_window() == focused {
        tracing::debug!("native focus recovery read");
        record_current_focus();
    }
}

/// A dialog's controls as read for a focus in it: its layout and the control tree of the
/// page the focus was on (or of the dialog). The Font dialog's tree took 801 ms to read
/// per Tab (median, old-pc, 541; performance review P6); the next focus uses it again
/// while no change came from the dialog's process since ([`DIALOG_CHANGES`]).
struct DialogRead {
    dialog: isize,
    root: isize,
    changes: u64,
    layout: crate::screen_lines::DialogLayout,
    tree: okur_windows_model::uia_snapshot::UiaNode,
}

thread_local! {
    /// The process of the dialog whose controls were last read, and how many changes came
    /// from it. A change is counted here at once, outside the trace state, so none is lost
    /// while that state is in use.
    static DIALOG_CHANGES: Cell<(u32, u64)> = const { Cell::new((0, 0)) };
}

/// The process that owns a window, or 0 for none.
fn process_id(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    // SAFETY: valid out-pointer; a stale or null hwnd yields pid 0.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

/// An event of `hwnd` that may have changed a dialog: counted when it comes from the
/// process of the dialog last read.
fn dialog_changed(event: &str, hwnd: HWND) {
    DIALOG_CHANGES.with(|changes| {
        let (watched, count) = changes.get();
        if watched != 0 && process_id(hwnd) == watched {
            changes.set((watched, count + 1));
            tracing::debug!(event, hwnd = hwnd.0 as isize, "dialog changed");
        }
    });
}

/// The changes counted for `dialog`'s process, which is watched from now on (moving the
/// watch to another process counts as a change).
fn dialog_changes(dialog: HWND) -> u64 {
    let pid = process_id(dialog);
    DIALOG_CHANGES.with(|changes| {
        let (watched, count) = changes.get();
        if watched == pid {
            count
        } else {
            changes.set((pid, count + 1));
            count + 1
        }
    })
}

/// Whether a window is a Win32 push button (`BS_PUSHBUTTON` or `BS_DEFPUSHBUTTON`).
fn is_push_button(hwnd: HWND, class: &str) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongW, GWL_STYLE};
    const BS_TYPEMASK: i32 = 0xF;
    const BS_DEFPUSHBUTTON: i32 = 1;
    class.eq_ignore_ascii_case("Button") && {
        // SAFETY: a style read of a window; a stale one reads 0.
        let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) };
        style & BS_TYPEMASK <= BS_DEFPUSHBUTTON
    }
}

/// The shortest time between two page changes told: a page being built reports its
/// objects shown and reordered by the hundred.
const PAGE_CHANGE_INTERVAL: std::time::Duration = std::time::Duration::from_millis(200);

thread_local! {
    // The out-of-context hook calls back on the installing thread, so thread-local
    // state is sufficient and needs no locking.
    static STATE: RefCell<Option<TraceState>> = const { RefCell::new(None) };
    /// Set while an event is read (see [`in_turn`]).
    static READING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The events that arrived while one was read, in order.
    static DEFERRED: RefCell<std::collections::VecDeque<Deferred>> =
        const { RefCell::new(std::collections::VecDeque::new()) };
    /// How many waiting events were dropped since the queue last drained.
    static DROPPED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// When a console last wrote to its screen, and its window: read once its writing
    /// pauses ([`record_console_text`]).
    static CONSOLE_WRITTEN: std::cell::Cell<Option<(std::time::Instant, isize)>> =
        const { std::cell::Cell::new(None) };
}

/// How long a console's writing pauses before its screen is read: a command's output
/// comes in many updates, and the screen is read once for them.
const CONSOLE_QUIET: std::time::Duration = std::time::Duration::from_millis(150);

/// A classic console wrote to its screen (`EVENT_CONSOLE_UPDATE_REGION`, `_SIMPLE`,
/// `_SCROLL`): noted, and read once it pauses. Nothing is read here: output comes in bursts.
unsafe extern "system" fn on_console_update(
    _hook: HWINEVENTHOOK,
    _win_event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    CONSOLE_WRITTEN.with(|written| {
        written.set(Some((std::time::Instant::now(), hwnd.0 as isize)));
    });
}

/// The console in front's screen, once its writing has paused for [`CONSOLE_QUIET`]: a
/// `console_update` with the rows it shows, which the engine compares with the rows before
/// for Screen Echo.
fn record_console_text() {
    if live_failed() {
        return;
    }
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let Some((at, window)) = CONSOLE_WRITTEN.with(std::cell::Cell::get) else {
        return;
    };
    if at.elapsed() < CONSOLE_QUIET {
        return;
    }
    CONSOLE_WRITTEN.with(|written| written.set(None));
    // SAFETY: plain Win32 call with no preconditions.
    if unsafe { GetForegroundWindow() }.0 as isize != window {
        return;
    }
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let Some(state) = state.as_mut() else { return };
        let Some(text) = state
            .uia
            .as_ref()
            .and_then(crate::text_context::visible_text)
        else {
            return;
        };
        let mut event = mouse_event(None);
        event.event = "console_update".to_owned();
        event.hwnd = window;
        event.window_class = Some("ConsoleWindowClass".to_owned());
        event.text_context = Some(okur_core::TextContext {
            text,
            caret: 0,
            selection: None,
            font: None,
            word: None,
            misspelled: Vec::new(),
            structure: None,
            line: None,
        });
        if live_failed() {
            return;
        }
        (state.sink)(event, None);
        state.count += 1;
    });
}

/// A WinEvent that arrived while another was read, read after it.
struct Deferred {
    t_ms: u128,
    name: &'static str,
    win_event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
}

/// How long a focus left out for its window not being in front waits for that window to come
/// to the front.
const FOCUS_BEFORE_FRONT: std::time::Duration = std::time::Duration::from_secs(3);

thread_local! {
    /// The last focus left out for its window not being in front, and when. Explorer focuses
    /// a window's list before the window comes to the front, then reports only the
    /// foreground: Programs and Features opened cold was silent (old-pc, 2026-11-03), where
    /// JAWS reads it. The focus is read when its window comes to the front.
    static FOCUS_BEHIND: RefCell<Option<(Deferred, std::time::Instant)>> = const { RefCell::new(None) };
}

thread_local! {
    // Separate from STATE: reentrant native callbacks may run while STATE is borrowed.
    static LIVE_HEALTH: RefCell<Option<okur_runtime::EventSink>> = const { RefCell::new(None) };
    // Same registration as the existing callbacks; not a C1 registry.
    static NATIVE_OBSERVATION: RefCell<Option<NativeObservationLifetime>> = const { RefCell::new(None) };
}

fn native_observation() -> Option<NativeObservationLifetime> {
    NATIVE_OBSERVATION.with(|state| state.borrow().clone())
}

fn observe_transition() {
    NATIVE_OBSERVATION.with(|state| {
        if let Some(lifetime) = state.borrow().as_ref() {
            lifetime.transition();
        }
    });
}

struct ObservationRegistration(NativeObservationLifetime);
impl Drop for ObservationRegistration {
    fn drop(&mut self) {
        self.0.retire();
        NATIVE_OBSERVATION.with(|state| {
            state.borrow_mut().take();
        });
    }
}

fn live_failed() -> bool {
    // The registration's independent stop flag also closes acquisition
    // during a drained callback batch or reentrant native read.
    if NATIVE_OBSERVATION.with(|state| state.borrow().as_ref().is_some_and(|owner| !owner.open())) {
        return true;
    }
    LIVE_HEALTH.with(|health| {
        health
            .borrow()
            .as_ref()
            .is_some_and(okur_runtime::EventSink::is_closed)
    })
}

fn fault_live(boundary: &'static str) {
    if let Some(lifetime) = native_observation() {
        lifetime.retire();
    }
    LIVE_HEALTH.with(|health| {
        if let Some(health) = health.borrow().as_ref() {
            health.fault(boundary);
        }
    });
}

/// The most events kept waiting: past it the oldest are dropped, since the newest say where
/// the focus is now, and their count is logged once the queue drains (performance review
/// 2026-10-25, 20).
const MAX_DEFERRED: usize = 512;

/// Whether a newer caret or selection event of `hwnd` is already waiting: the text read
/// for this one would see what that one's sees, after the reads before it. Word fires dozens
/// of caret events a key, and reading each had the tracer seconds behind the keys in Word's
/// form (one trial of 1055: 117 such reads, 27 s).
fn newer_caret_waiting(hwnd: HWND) -> bool {
    DEFERRED.with(|d| {
        d.borrow()
            .iter()
            .any(|e| e.hwnd == hwnd && matches!(e.name, "caret" | "text_selection_change"))
    })
}
/// Office's NetUI windows: the ribbon, the status bar.
const NETUI_CLASS: &str = "NetUIHWND";
/// How long a stopping trace reads what still waits, at most, and without a message.
const DRAIN_MAX: std::time::Duration = std::time::Duration::from_secs(60);
const DRAIN_IDLE: std::time::Duration = std::time::Duration::from_secs(1);

/// Runs `read` with the tracer marked busy, then the events that arrived meanwhile, in
/// order. A cross-process read (MSAA's `WM_GETOBJECT`) waits in `SendMessage`, where
/// Windows delivers the next WinEvent on this thread before the read returns: read there,
/// it borrowed `STATE` inside the first event's borrow and aborted the reader
/// (performance review 2026-10-23, P1).
///
/// Each read runs under [`guarded`]: the message pump's own reads did not, and a panic in
/// one would have ended event speech for the session (performance review 2026-10-25,
/// finding 11); the tracer is never left marked busy either.
fn in_turn(read: impl FnOnce()) {
    if live_failed() {
        DEFERRED.with(|d| d.borrow_mut().clear());
        return;
    }
    READING.with(|r| r.set(true));
    guarded("read", read);
    while let Some(event) = DEFERRED.with(|d| d.borrow_mut().pop_front()) {
        if live_failed() {
            DEFERRED.with(|d| d.borrow_mut().clear());
            break;
        }
        guarded("deferred event", || {
            record_at(
                event.t_ms,
                event.name,
                event.win_event,
                event.hwnd,
                event.id_object,
                event.id_child,
                None,
            )
        });
    }
    READING.with(|r| r.set(false));
    let dropped = DROPPED.with(|d| d.take());
    if dropped > 0 {
        tracing::warn!(
            dropped,
            "events dropped while one was read: too many waiting"
        );
    }
}

/// [`record_at`] now, or after the event being read when one is.
fn record_in_turn(event: Deferred) {
    if READING.with(|r| r.get()) {
        let live = LIVE_HEALTH.with(|health| health.borrow().is_some());
        let overflow = DEFERRED.with(|d| {
            let mut deferred = d.borrow_mut();
            if deferred.len() >= MAX_DEFERRED {
                DROPPED.with(|n| n.set(n.get() + 1));
                if live {
                    return true;
                }
                deferred.pop_front();
            }
            deferred.push_back(event);
            false
        });
        if overflow {
            fault_live("WinEvent reentrant delivery");
        }
        return;
    }
    in_turn(|| {
        record_at(
            event.t_ms,
            event.name,
            event.win_event,
            event.hwnd,
            event.id_object,
            event.id_child,
            None,
        )
    });
}

fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn process_name(hwnd: HWND) -> Option<String> {
    process_image(hwnd).as_deref().and_then(image_name)
}

/// The executable's full path of the process that owns `hwnd`.
fn process_image(hwnd: HWND) -> Option<String> {
    let mut pid = 0u32;
    // SAFETY: valid out-pointer; a stale hwnd yields pid 0.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    process_image_of(pid)
}

/// An executable's file name, from its full path.
fn image_name(path: &str) -> Option<String> {
    path.rsplit('\\').next().map(str::to_owned)
}

/// The product name and version of the executable at `path`, from its version resource
/// (ProductName, ProductVersion), read once per executable.
fn product_of_image(path: &str) -> (Option<String>, Option<String>) {
    type Product = (Option<String>, Option<String>);
    thread_local! {
        static PRODUCTS: std::cell::RefCell<std::collections::HashMap<String, Product>> =
            std::cell::RefCell::new(std::collections::HashMap::new());
    }
    let path = path.to_owned();
    PRODUCTS.with(|products| {
        products
            .borrow_mut()
            .entry(path.clone())
            .or_insert_with(|| version_strings(&path))
            .clone()
    })
}

/// ProductName and ProductVersion from the version resource of the file at `path`.
fn version_strings(path: &str) -> (Option<String>, Option<String>) {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: NUL-terminated path; the size query writes nothing else.
    let size = unsafe { GetFileVersionInfoSizeW(PCWSTR(wide.as_ptr()), None) };
    if size == 0 {
        return (None, None);
    }
    let mut data = vec![0u8; size as usize];
    // SAFETY: the buffer is `size` bytes, as asked.
    let read =
        unsafe { GetFileVersionInfoW(PCWSTR(wide.as_ptr()), None, size, data.as_mut_ptr().cast()) };
    if read.is_err() {
        return (None, None);
    }
    // A value of the version block: a pointer into `data` and its length.
    let query = |sub: &str| -> Option<(*const std::ffi::c_void, u32)> {
        let sub: Vec<u16> = sub.encode_utf16().chain(std::iter::once(0)).collect();
        let mut value: *mut std::ffi::c_void = std::ptr::null_mut();
        let mut len = 0u32;
        // SAFETY: `data` holds the block GetFileVersionInfoW filled; the result points
        // into it.
        let found = unsafe {
            VerQueryValueW(
                data.as_ptr().cast(),
                PCWSTR(sub.as_ptr()),
                &mut value,
                &mut len,
            )
        }
        .as_bool();
        (found && !value.is_null() && len > 0).then_some((value.cast_const(), len))
    };
    // The first language and code page the file lists, else US English in Unicode.
    let translation = query("\\VarFileInfo\\Translation")
        .filter(|&(_, len)| len >= 4)
        .map(|(value, _)| {
            // SAFETY: at least four bytes: a language and a code page, two u16s.
            let pair = unsafe { std::slice::from_raw_parts(value.cast::<u16>(), 2) };
            format!(
                "{:04x}{:04x}",
                pair.first().copied().unwrap_or(0x0409),
                pair.get(1).copied().unwrap_or(0x04b0)
            )
        })
        .unwrap_or_else(|| "040904b0".to_owned());
    let string = |name: &str| -> Option<String> {
        let (value, len) = query(&format!("\\StringFileInfo\\{translation}\\{name}"))?;
        // SAFETY: a string value of `len` UTF-16 units, its NUL included.
        let units = unsafe { std::slice::from_raw_parts(value.cast::<u16>(), len as usize) };
        let text = String::from_utf16_lossy(units);
        let text = text.trim_end_matches('\0').trim().to_owned();
        (!text.is_empty()).then_some(text)
    };
    (string("ProductName"), string("ProductVersion"))
}

/// Notepad's own version resource names Windows as its product (live: reads a system
/// file).
#[test]
#[ignore = "live: reads C:\\Windows\\notepad.exe"]
fn a_system_executable_names_its_product_and_version() {
    let (product, version) = version_strings("C:\\Windows\\notepad.exe");
    assert!(product.is_some_and(|p| p.contains("Windows")));
    assert!(version.is_some_and(|v| v.starts_with("10.")));
}

/// A process is named by its executable's file name, read from the one path that also gives
/// its product.
#[test]
fn a_process_is_named_by_its_executables_file_name() {
    assert_eq!(
        image_name("C:\\Windows\\System32\\notepad.exe").as_deref(),
        Some("notepad.exe")
    );
    assert_eq!(image_name("notepad.exe").as_deref(), Some("notepad.exe"));
}

/// The executable's file name of process `pid`.
fn process_name_of(pid: u32) -> Option<String> {
    process_image_of(pid).as_deref().and_then(image_name)
}

/// The executable's full path of process `pid`.
fn process_image_of(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    // SAFETY: limited-information query of another process; the handle is closed below.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok {
            return None;
        }
        Some(String::from_utf16_lossy(
            buf.get(..len as usize).unwrap_or_default(),
        ))
    }
}

/// The focused item's index of a Win32 list view (`LVM_GETNEXTITEM`), for a focus UI
/// Automation gives as the list itself: Programs and Features entered with no program
/// selected, where JAWS says "FolderView List view | Not Selected 7-Zip 18.05 (x64) | Igor
/// Pavlov | ... | 1 of 119" [obs, 3156/s1].
fn list_view_focused_index(hwnd: HWND, class: &str) -> Option<usize> {
    if !class.to_ascii_uppercase().contains("SYSLISTVIEW32") {
        return None;
    }
    let [index, _] = win32_list_position(hwnd, class)?;
    usize::try_from(index).ok()
}

/// The selection of a Win32 combo box or list box as `[index, count]`, asked of the
/// control itself (`CB_GETCURSEL`/`CB_GETCOUNT`, `LB_GETCURSEL`/`LB_GETCOUNT`). A
/// collapsed WinForms combo box exposes no items through UIA, yet JAWS says "2 of 3".
fn win32_list_position(hwnd: HWND, class: &str) -> Option<[i32; 2]> {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetParent, SendMessageTimeoutW, SMTO_ABORTIFHUNG,
    };
    // An edit inside a combo box: the combo box's selection.
    if class.eq_ignore_ascii_case("Edit") {
        // SAFETY: plain Win32 query on a window handle.
        let parent = unsafe { GetParent(hwnd) }.ok()?;
        let (_, parent_class) = window_text(parent);
        return parent_class
            .to_ascii_uppercase()
            .contains("COMBOBOX")
            .then(|| win32_list_position(parent, &parent_class))
            .flatten();
    }
    let upper = class.to_ascii_uppercase();
    // A list view: its focused item and item count (LVM_GETNEXTITEM with LVNI_FOCUSED,
    // searching from the start; LVM_GETITEMCOUNT). Counting its items through UIA took
    // 2 s per item in a 300-item list (dev box, 2026-10-15).
    if upper.contains("SYSLISTVIEW32") {
        const LVM_GETITEMCOUNT: u32 = 0x1004;
        const LVM_GETNEXTITEM: u32 = 0x100C;
        const LVNI_FOCUSED: isize = 0x0001;
        let ask = |msg: u32, wparam: usize, lparam: isize| {
            let mut result = 0usize;
            // SAFETY: read-only integer queries with a timeout, to a window that may be
            // gone.
            let sent = unsafe {
                SendMessageTimeoutW(
                    hwnd,
                    msg,
                    WPARAM(wparam),
                    LPARAM(lparam),
                    SMTO_ABORTIFHUNG,
                    200,
                    Some(&mut result),
                )
            };
            (sent.0 != 0).then_some(result as i32)
        };
        let count = ask(LVM_GETITEMCOUNT, 0, 0).filter(|&n| n > 0)?;
        let index = ask(LVM_GETNEXTITEM, usize::MAX, LVNI_FOCUSED).filter(|&i| i >= 0)?;
        return Some([index, count]);
    }
    if upper == "BUTTON" {
        return win32_radio_position(hwnd);
    }
    let (get_sel, get_count) = if upper.contains("COMBOBOX") {
        (0x0147, 0x0146)
    } else if upper.contains("LISTBOX") {
        (0x0188, 0x018B)
    } else {
        return None;
    };
    let ask_with = |msg: u32, wparam: WPARAM, lparam: LPARAM| {
        let mut result = 0usize;
        // SAFETY: a read-only query message with a timeout, to a window that may be gone;
        // a string parameter outlives the call (the system copies it across processes).
        let sent = unsafe {
            SendMessageTimeoutW(
                hwnd,
                msg,
                wparam,
                lparam,
                SMTO_ABORTIFHUNG,
                200,
                Some(&mut result),
            )
        };
        // CB_ERR/LB_ERR is -1, as the low 32 bits of the result.
        (sent.0 != 0).then_some(result as i32)
    };
    let ask = |msg: u32| ask_with(msg, WPARAM(0), LPARAM(0));
    let count = ask(get_count).filter(|&n| n > 0)?;
    let index = ask(get_sel).filter(|&i| i >= 0).or_else(|| {
        // An editable combo box's typed text selects nothing: its position is that of
        // the list item with the same text (JAWS on the Run dialog: "C: | 1 of 6").
        const CB_FINDSTRINGEXACT: u32 = 0x0158;
        if !upper.contains("COMBOBOX") {
            return None;
        }
        let text = crate::screen_lines::control_text(hwnd);
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        ask_with(
            CB_FINDSTRINGEXACT,
            WPARAM(usize::MAX),
            LPARAM(wide.as_ptr() as isize),
        )
        .filter(|&i| i >= 0)
    })?;
    Some([index, count])
}

/// A radio button's place among the radio buttons of its group, as Windows groups them
/// (from a control with `WS_GROUP` to the next, the run its arrow keys move in): JAWS's
/// Links List says "Sort Links In Tab Order radio button checked 1 of 2" and, in the
/// group after it, "Display All Links ... 1 of 3" [obs, 222/s5-s6]. Not a radio button:
/// `None`.
fn win32_radio_position(hwnd: HWND) -> Option<[i32; 2]> {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindow, GetWindowLongW, GWL_STYLE, GW_HWNDNEXT, GW_HWNDPREV,
    };
    const WS_GROUP: i32 = 0x0002_0000;
    const BS_TYPEMASK: i32 = 0x000F;
    const BS_RADIOBUTTON: i32 = 0x0004;
    const BS_AUTORADIOBUTTON: i32 = 0x0009;
    // Enough for any dialog; a broken window chain cannot loop forever.
    const MOST: usize = 256;
    // SAFETY: plain Win32 queries on window handles that may be gone (they then fail).
    let style = |h: HWND| unsafe { GetWindowLongW(h, GWL_STYLE) };
    let is_radio = |h: HWND| {
        window_text(h).1.eq_ignore_ascii_case("Button")
            && matches!(style(h) & BS_TYPEMASK, BS_RADIOBUTTON | BS_AUTORADIOBUTTON)
    };
    // SAFETY: as above.
    let step = |h: HWND, way| {
        unsafe { GetWindow(h, way) }
            .ok()
            .filter(|n| !n.is_invalid())
    };
    if !is_radio(hwnd) {
        return None;
    }
    let mut first = hwnd;
    for _ in 0..MOST {
        if style(first) & WS_GROUP != 0 {
            break;
        }
        match step(first, GW_HWNDPREV) {
            Some(previous) => first = previous,
            None => break,
        }
    }
    let (mut index, mut count, mut window) = (None, 0, first);
    for _ in 0..MOST {
        if is_radio(window) {
            if window == hwnd {
                index = Some(count);
            }
            count += 1;
        }
        match step(window, GW_HWNDNEXT).filter(|n| style(*n) & WS_GROUP == 0) {
            Some(next) => window = next,
            None => break,
        }
    }
    Some([index?, count])
}

/// A Chromium live region that changed, with its subtree, and the page after the change.
fn chromium_live_region(
    hwnd: HWND,
    class: &str,
    child_id: i32,
    with_page: bool,
) -> (
    Option<okur_windows_model::ia2_snapshot::Ia2Node>,
    Option<okur_windows_model::ia2_snapshot::Ia2Node>,
) {
    use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GA_ROOT};
    if class != "Chrome_RenderWidgetHostHWND" {
        return (None, None);
    }
    // SAFETY: plain Win32 query on a window handle.
    let top = unsafe { GetAncestor(hwnd, GA_ROOT) };
    // Live events from another tab/window of the same process are not the
    // foreground's announcements. Keep historical trace capture separate.
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    if !with_page && (top.is_invalid() || unsafe { GetForegroundWindow() } != top) {
        return (None, None);
    }
    // Do not search another render tree using a window-local object ID.
    let region = xa11y_windows::ia2::capture_render_object(hwnd, child_id).ok();
    if !with_page && unsafe { GetForegroundWindow() } != top {
        return (None, None);
    }
    (
        region,
        with_page
            .then(|| xa11y_windows::ia2::capture_chromium_document(top).ok())
            .flatten(),
    )
}

/// The title and class of `hwnd`'s top-level window, and the virtual desktop's name when
/// that window is the desktop.
/// The top-level window of `hwnd`: its title, its class, the virtual desktop's name when
/// it is the desktop, and whether its owner stays available (a modeless dialog's does).
fn top_window(hwnd: HWND) -> TopWindow {
    use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GetWindow, GA_ROOT, GW_OWNER};
    // SAFETY: plain Win32 query on a window handle.
    let top = unsafe { GetAncestor(hwnd, GA_ROOT) };
    if top.is_invalid() {
        return TopWindow::default();
    }
    let (title, class) = window_text(top);
    let desktop =
        matches!(class.as_str(), "Progman" | "WorkerW").then(crate::virtual_desktop::current_name);
    // SAFETY: plain Win32 queries on window handles.
    let owner_enabled = unsafe { GetWindow(top, GW_OWNER) }
        .ok()
        .filter(|owner| !owner.is_invalid())
        .map(|owner| unsafe { IsWindowEnabled(owner) }.as_bool());
    TopWindow {
        title: Some(title).filter(|t| !t.is_empty()),
        class: Some(class).filter(|c| !c.is_empty()),
        desktop,
        owner_enabled,
    }
}

/// The window in front, as [`top_window`] reads it.
#[derive(Default)]
struct TopWindow {
    title: Option<String>,
    class: Option<String>,
    desktop: Option<String>,
    owner_enabled: Option<bool>,
}

/// The events the live screen reader consumes ([`EventConverter`]). Not caret and text
/// selection events: live, the actions worker reads the field after each key, and without
/// their text the converter makes nothing of them, though reading their MSAA object cost
/// the WinEvent thread a cross-process call or six for each, 16% of all events (performance
/// review, 2026-10-20, P5; `caret_events_without_their_text_give_nothing`).
const LIVE_EVENTS: [&str; 15] = [
    "focus",
    "dialog_shown",
    "tool_tip_shown",
    "uia_focus",
    "uia_selected",
    "foreground",
    "value_change",
    "state_change",
    "selection",
    "live_region_change",
    "alert",
    "menu_start",
    "menu_end",
    "menu_popup_start",
    "menu_popup_end",
];

/// Whether the application of `hwnd`'s window has stopped answering (Windows calls a window
/// hung once it has pumped no message for 5 s).
fn in_hung_window(hwnd: HWND) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, IsHungAppWindow, GA_ROOT};
    // SAFETY: plain Win32 queries on a window handle that may be gone.
    unsafe {
        let top = GetAncestor(hwnd, GA_ROOT);
        !top.is_invalid() && IsHungAppWindow(top).as_bool()
    }
}

/// Whether `hwnd` belongs to the process of the foreground window.
fn in_foreground_process(hwnd: HWND) -> bool {
    in_front_application(hwnd) == Some(true)
}

/// Whether `hwnd` is the application in front's: a window of its process, of the UWP app
/// its frame shows ([`foreground_processes`]), or a window of another process inside the
/// one in front. Windows Settings' controls are its own process's core window, inside a
/// frame of ApplicationFrameHost's: a focus there taken for a process behind left Okur
/// silent in all of Settings (old-pc, 2026-11-02). None while either is unknown (the
/// window in front is briefly none while windows switch).
fn in_front_application(hwnd: HWND) -> Option<bool> {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetForegroundWindow, GetWindowThreadProcessId, GA_ROOT,
    };
    let mut event_pid = 0u32;
    // SAFETY: plain Win32 queries with a valid out-pointer.
    let (foreground, root) = unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut event_pid));
        (GetForegroundWindow(), GetAncestor(hwnd, GA_ROOT))
    };
    let [frame, app] = processes_of_front(foreground);
    if event_pid == 0 || frame == 0 {
        return None;
    }
    Some(event_pid == frame || event_pid == app || root == foreground)
}

/// Whether `hwnd` is inside a file dialog's navigation pane (Windows'
/// `NamespaceTreeControl`), a few windows up.
fn in_namespace_tree(hwnd: HWND) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::GetParent;
    let mut window = hwnd;
    for _ in 0..6 {
        // SAFETY: plain Win32 query on a window handle, which may be gone.
        let Ok(parent) = (unsafe { GetParent(window) }) else {
            return false;
        };
        if window_text(parent).1 == "NamespaceTreeControl" {
            return true;
        }
        window = parent;
    }
    false
}

/// Whether `hwnd` belongs to an application other than the one in front, both known (a
/// window in front is briefly none while windows switch).
fn in_background_process(hwnd: HWND) -> bool {
    in_front_application(hwnd) == Some(false)
}

fn msaa_object(hwnd: HWND, id_object: i32, id_child: i32) -> Option<TraceObject> {
    let mut acc: Option<IAccessible> = None;
    let mut child = VARIANT::default();
    // SAFETY: standard MSAA event-object resolution with valid out-pointers.
    unsafe {
        AccessibleObjectFromEvent(
            hwnd,
            id_object as u32,
            id_child as u32,
            &mut acc,
            &mut child,
        )
        .ok()?;
        let acc = acc?;
        let states = acc
            .get_accState(&child)
            .ok()
            .and_then(|v| i32::try_from(&v).ok())
            .map(|s| s as u32)
            .unwrap_or(0);
        Some(TraceObject {
            role: acc
                .get_accRole(&child)
                .ok()
                .and_then(|v| i32::try_from(&v).ok()),
            name: acc.get_accName(&child).ok().map(|b| b.to_string()),
            value: (states & xa11y_windows::ia2::msaa_states::STATE_SYSTEM_PROTECTED == 0)
                .then(|| {
                    acc.get_accValue(&child)
                        .ok()
                        .map(|b| b.to_string())
                        .filter(|s| !s.is_empty())
                })
                .flatten(),
            states,
            shortcut: acc
                .get_accKeyboardShortcut(&child)
                .ok()
                .map(|b| b.to_string())
                .filter(|s| !s.trim().is_empty()),
            // The caret's place alone: other objects' places are not traced.
            location: (id_object == OBJID_CARET_ID)
                .then(|| {
                    let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
                    acc.accLocation(&mut x, &mut y, &mut w, &mut h, &child)
                        .ok()
                        .map(|()| [x, y, x.saturating_add(w), y.saturating_add(h)])
                })
                .flatten(),
        })
    }
}

/// `OBJID_CARET`, the caret's object in a window.
const OBJID_CARET_ID: i32 = -8;

/// The window class of NetUI, the ribbon's framework (WordPad's, Paint's, Office's).
const NETUI_WINDOW: &str = "NetUIHWND";
/// How deep and how many of a NetUI focus's MSAA objects are read: its ribbon's tabs and
/// their groups, not every button of every group.
const NETUI_DEPTH: usize = 3;
const NETUI_BUDGET: usize = 150;

/// MSAA's roles of the objects whose children a NetUI focus reads: the ribbon itself (a
/// property page) and the panes and groupings around a tab row.
const NETUI_CONTAINERS: [i32; 4] = [0x0A, 0x10, 0x14, 0x26];
/// MSAA's window role: where a NetUI control's ancestors stop.
const MSAA_WINDOW: i32 = 0x09;
/// How many of a NetUI control's ancestors are read at most.
const NETUI_ANCESTORS: usize = 8;

/// What a NetUI focus reads of its MSAA objects ([`netui_read`]).
#[derive(Default)]
struct NetuiRead {
    tree: Option<okur_windows_model::event_trace::MsaaNode>,
    siblings: Vec<okur_windows_model::event_trace::MsaaNode>,
    ancestors: Vec<okur_windows_model::event_trace::MsaaNode>,
    description: Option<String>,
    control: Option<okur_windows_model::event_trace::NetuiControl>,
}

/// For a NetUI focus whose MSAA object has `role`: a container's children to
/// [`NETUI_DEPTH`] (the ribbon Alt focuses), at most [`NETUI_BUDGET`] objects; a control's
/// siblings without theirs, its ancestors up to the window, its description, and what
/// Office's own UIA element for it says ([`netui_control`]).
fn netui_read(
    uia: Option<&IUIAutomation>,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    role: i32,
) -> NetuiRead {
    use windows::Win32::UI::Accessibility::IAccessible;
    let mut acc: Option<IAccessible> = None;
    let mut child = VARIANT::default();
    // SAFETY: standard MSAA event-object resolution with valid out-pointers.
    let found = unsafe {
        AccessibleObjectFromEvent(
            hwnd,
            id_object as u32,
            id_child as u32,
            &mut acc,
            &mut child,
        )
    };
    let Some(acc) = acc.filter(|_| found.is_ok()) else {
        return NetuiRead::default();
    };
    let mut budget = NETUI_BUDGET;
    if NETUI_CONTAINERS.contains(&role) {
        return NetuiRead {
            tree: Some(msaa_node(&acc, &child, NETUI_DEPTH, &mut budget)),
            ..NetuiRead::default()
        };
    }
    // SAFETY: a property read on a valid IAccessible.
    let description = unsafe { acc.get_accDescription(&child) }
        .ok()
        .map(|d| d.to_string())
        .filter(|d| !d.trim().is_empty());
    let control = uia.and_then(|uia| netui_control(uia, &acc, &child));
    // A simple element's parent is the object that named it; a full object asks its own.
    let parent_of = |object: &IAccessible| {
        // SAFETY: a property read on a valid IAccessible.
        unsafe { object.accParent() }
            .ok()
            .and_then(|p| windows::core::Interface::cast::<IAccessible>(&p).ok())
    };
    let parent = if is_self(&child) {
        parent_of(&acc)
    } else {
        Some(acc)
    };
    let siblings = parent
        .as_ref()
        .map(|p| msaa_node(p, &VARIANT::from(0i32), 1, &mut budget).children)
        .unwrap_or_default();
    let mut ancestors = Vec::new();
    let mut next = parent;
    while let Some(object) = next.take() {
        let mut node = msaa_node(&object, &VARIANT::from(0i32), 0, &mut budget);
        if node.role == Some(MSAA_WINDOW) || ancestors.len() == NETUI_ANCESTORS {
            break;
        }
        let own = VARIANT::from(0i32);
        // SAFETY: property reads on a valid IAccessible.
        let (value, description) = unsafe {
            (
                object.get_accValue(&own).ok(),
                object.get_accDescription(&own).ok(),
            )
        };
        let text = |b: Option<windows::core::BSTR>| {
            b.map(|b| b.to_string()).filter(|t| !t.trim().is_empty())
        };
        node.value = text(value);
        node.description = text(description);
        ancestors.push(node);
        next = parent_of(&object);
    }
    ancestors.reverse();
    NetuiRead {
        tree: None,
        siblings,
        ancestors,
        description,
        control,
    }
}

/// What Office's own UIA element for a NetUI control says ([`okur_windows_model::event_trace::NetuiControl`]): the
/// element at the MSAA object's center, when it has the object's name. 10 ms a control on
/// old-pc, where searching the ribbon's UIA tree for the element with the keyboard focus
/// took 20 to 50 (`okur-lab msaa-focus`, 2026-10-25).
fn netui_control(
    uia: &IUIAutomation,
    acc: &windows::Win32::UI::Accessibility::IAccessible,
    child: &VARIANT,
) -> Option<okur_windows_model::event_trace::NetuiControl> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::Accessibility::{IUIAutomationTogglePattern, UIA_TogglePatternId};
    let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
    // SAFETY: out-pointers to locals on a valid IAccessible.
    unsafe { acc.accLocation(&mut x, &mut y, &mut w, &mut h, child) }.ok()?;
    // SAFETY: a property read on a valid IAccessible.
    let name = unsafe { acc.get_accName(child) }
        .ok()
        .map(|b| b.to_string());
    let center = POINT {
        x: x.saturating_add(w / 2),
        y: y.saturating_add(h / 2),
    };
    // SAFETY: UIA reads on a valid automation object and the element it gives.
    let element = unsafe { uia.ElementFromPoint(center) }
        .ok()
        .filter(|e| unsafe { e.CurrentName() }.ok().map(|b| b.to_string()) == name);
    // SAFETY: UIA reads on a valid element.
    let (help_text, toggle_state, control_type) =
        element.map_or((None, None, None), |element| unsafe {
            (
                element
                    .CurrentHelpText()
                    .ok()
                    .map(|b| b.to_string())
                    .filter(|t| !t.trim().is_empty()),
                element
                    .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                    .ok()
                    .and_then(|p| p.CurrentToggleState().ok())
                    .map(|s| s.0),
                element.CurrentControlType().ok().map(|c| c.0),
            )
        });
    Some(okur_windows_model::event_trace::NetuiControl {
        bounds: Some([x, y, x.saturating_add(w), y.saturating_add(h)]),
        help_text,
        toggle_state,
        control_type,
    })
}

/// Whether an MSAA child variant names the object itself (`CHILDID_SELF`).
fn is_self(child: &VARIANT) -> bool {
    i32::try_from(child).map_or(true, |id| id == 0)
}

/// One MSAA object, and its children to `depth` while `budget` lasts.
fn msaa_node(
    acc: &windows::Win32::UI::Accessibility::IAccessible,
    child: &VARIANT,
    depth: usize,
    budget: &mut usize,
) -> okur_windows_model::event_trace::MsaaNode {
    use windows::Win32::System::Variant::VT_DISPATCH;
    use windows::Win32::UI::Accessibility::{AccessibleChildren, IAccessible};
    *budget = budget.saturating_sub(1);
    // SAFETY: property reads on a valid IAccessible.
    let mut node = unsafe {
        okur_windows_model::event_trace::MsaaNode {
            role: acc
                .get_accRole(child)
                .ok()
                .and_then(|v| i32::try_from(&v).ok()),
            name: acc
                .get_accName(child)
                .ok()
                .map(|b| b.to_string())
                .filter(|n| !n.trim().is_empty()),
            states: acc
                .get_accState(child)
                .ok()
                .and_then(|v| i32::try_from(&v).ok())
                .map_or(0, |s| s as u32),
            value: None,
            description: None,
            children: Vec::new(),
        }
    };
    if depth == 0 || *budget == 0 || !is_self(child) {
        return node;
    }
    // SAFETY: a property read on a valid IAccessible.
    let count = unsafe { acc.accChildCount() }.unwrap_or(0).clamp(0, 200);
    let mut children = vec![VARIANT::default(); usize::try_from(count).unwrap_or(0)];
    let mut obtained = 0i32;
    // SAFETY: the slice's length is the count asked for.
    if unsafe { AccessibleChildren(acc, 0, &mut children, &mut obtained) }.is_err() {
        return node;
    }
    for item in children.iter().take(usize::try_from(obtained).unwrap_or(0)) {
        if *budget == 0 {
            break;
        }
        // SAFETY: reading the discriminant and, for VT_DISPATCH, the dispatch pointer.
        let object = unsafe {
            (item.Anonymous.Anonymous.vt == VT_DISPATCH)
                .then(|| item.Anonymous.Anonymous.Anonymous.pdispVal.as_ref())
                .flatten()
                .and_then(|d| windows::core::Interface::cast::<IAccessible>(d).ok())
        };
        node.children.push(match object {
            Some(object) => msaa_node(&object, &VARIANT::from(0i32), depth - 1, budget),
            None => msaa_node(acc, item, 0, budget),
        });
    }
    node
}

/// A panic unwinding out of a WinEvent callback, an `extern "system"` function, aborts the
/// process: each callback's work runs under this guard, and a panic is logged instead
/// (performance review 2026-10-24, 5).
fn guarded(callback: &'static str, work: impl FnOnce()) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).is_err() {
        tracing::error!(
            callback,
            "a WinEvent callback panicked; the event is dropped"
        );
        fault_live("WinEvent callback panic");
    }
}

unsafe extern "system" fn on_event(
    hook: HWINEVENTHOOK,
    win_event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    thread: u32,
    time: u32,
) {
    // SAFETY: the same call with the same arguments Windows passed.
    guarded("on_event", || unsafe {
        on_event_guarded(hook, win_event, hwnd, id_object, id_child, thread, time)
    });
}

unsafe fn on_event_guarded(
    _hook: HWINEVENTHOOK,
    win_event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    time: u32,
) {
    // Receipt precedes the compatibility filters and any native reads.
    // Conservative invalidation includes otherwise unannounced transitions.
    if matches!(win_event, 0x0003..=0x0011 | 0x8005..=0x800a | 0x800c..=0x800e | 0x8014) {
        observe_transition();
    }
    let Some(name) = event_name(win_event, id_object) else {
        return;
    };
    record_in_turn(Deferred {
        t_ms: event_ms(time),
        name,
        win_event,
        hwnd,
        id_object,
        id_child,
    });
}

/// When an event happened, in Unix milliseconds, from its `dwmsEventTime` (the tick count
/// when Windows raised it): events wait in the hook's queue while the ones before them are
/// read, and a trace places each in the step it belongs to by this time.
fn event_ms(time: u32) -> u128 {
    use windows::Win32::System::SystemInformation::GetTickCount;
    // SAFETY: plain Win32 call with no preconditions.
    let waited = unsafe { GetTickCount() }.wrapping_sub(time);
    now_ms().saturating_sub(u128::from(waited))
}

/// Objects shown, hidden or reordered in the page in front (`EVENT_OBJECT_SHOW`, `_HIDE`,
/// `_REORDER`): the page changed. Chromium reports its web objects on the page's
/// "Chrome Legacy Window" by their negative uniqueIDs. Nothing is read across processes:
/// a page being built sends these by the hundred.
unsafe extern "system" fn on_page_change(
    hook: HWINEVENTHOOK,
    win_event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    thread: u32,
    time: u32,
) {
    // SAFETY: the same call with the same arguments Windows passed.
    guarded("on_page_change", || unsafe {
        on_page_change_guarded(hook, win_event, hwnd, id_object, id_child, thread, time)
    });
}

unsafe fn on_page_change_guarded(
    _hook: HWINEVENTHOOK,
    win_event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    // A page change is evidence against the original structural sample,
    // even if the compatibility announcement is subsequently coalesced.
    observe_transition();
    // Destroy and IA2 role changes invalidate original observations, but
    // do not invent a compatibility page-change or read the dying object.
    if win_event == 0x8001 || (win_event == 0x0123 && native_observation().is_some()) {
        return;
    }
    use windows::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetClassNameW, GetForegroundWindow, IsWindowVisible, GA_ROOT,
    };
    const OBJID_WINDOW: i32 = 0;
    const OBJID_CLIENT: i32 = -4;
    // A control shown, hidden or moved in a dialog last read (a property sheet's page
    // switched) changes it; the caret and the mouse pointer shown or hidden do not.
    if matches!(id_object, OBJID_WINDOW | OBJID_CLIENT) {
        dialog_changed(if win_event == 0x8003 { "hide" } else { "show" }, hwnd);
    }
    // The dialog in front shown: its controls are read again, a focus having arrived while
    // it was still hidden (Notepad's Font dialog), as Say Window reads it shown [obs,
    // 665/s3].
    const EVENT_OBJECT_SHOW: u32 = 0x8002;
    if win_event == EVENT_OBJECT_SHOW && id_object == OBJID_WINDOW && id_child == 0 {
        let mut class = [0u16; 16];
        // SAFETY: plain Win32 queries on the event's window, with a valid buffer.
        let front_dialog = unsafe {
            GetForegroundWindow() == hwnd && {
                let length = GetClassNameW(hwnd, &mut class);
                class.get(..length as usize).is_some_and(|c| {
                    okur_windows_model::event_trace::WIN32_DIALOG_CLASS
                        .encode_utf16()
                        .eq(c.iter().copied())
                })
            }
        };
        if front_dialog {
            record_in_turn(Deferred {
                t_ms: now_ms(),
                name: "dialog_shown",
                win_event,
                hwnd,
                id_object,
                id_child,
            });
        }
        // A tool tip shown for the window in front, comctl32's or WinForms' own: JAWS says
        // an edit's balloon tip as it shows [obs, 1138/s1, s2]. Another window's (the
        // taskbar's, another program's) is never read.
        // SAFETY: plain Win32 queries on the event's window, with a valid buffer.
        let front_tool_tip = unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{GetWindow, GW_OWNER};
            let mut class = [0u16; 64];
            let length = GetClassNameW(hwnd, &mut class);
            class.get(..length as usize).is_some_and(|c| {
                String::from_utf16_lossy(c)
                    .contains(okur_windows_model::event_trace::TOOL_TIP_CLASS)
            }) && GetWindow(hwnd, GW_OWNER).is_ok_and(|owner| owner == GetForegroundWindow())
        };
        if front_tool_tip {
            record_in_turn(Deferred {
                t_ms: now_ms(),
                name: "tool_tip_shown",
                win_event,
                hwnd,
                id_object,
                id_child,
            });
        }
    }
    if id_object != OBJID_CLIENT || id_child >= 0 {
        return;
    }
    let mut class = [0u16; 32];
    // SAFETY: plain Win32 queries on the event's window, with a valid buffer.
    let (in_page_in_front, foreground) = unsafe {
        let foreground = GetForegroundWindow();
        let length = GetClassNameW(hwnd, &mut class);
        (
            class
                .get(..length as usize)
                .is_some_and(|class| CHROME_PAGE_WINDOW.encode_utf16().eq(class.iter().copied()))
                && IsWindowVisible(hwnd).as_bool()
                && !foreground.is_invalid()
                && GetAncestor(hwnd, GA_ROOT) == foreground,
            foreground.0 as isize,
        )
    };
    if !in_page_in_front {
        return;
    }
    STATE.with(|s| {
        let Ok(mut state) = s.try_borrow_mut() else {
            return;
        };
        let Some(state) = state.as_mut() else {
            return;
        };
        // A trace of focus alone takes these events for its dialogs only.
        if !state.live && !state.record_page_changes {
            return;
        }
        if state.record_page_changes {
            let event = TraceEvent {
                t_ms: now_ms(),
                event: "page_change".to_owned(),
                win_event,
                hwnd: hwnd.0 as isize,
                id_object,
                id_child,
                window_class: Some(CHROME_PAGE_WINDOW.to_owned()),
                window_style: None,
                spin_box: false,
                focus_window_class: None,
                focus_elsewhere: false,
                menu_bar: Vec::new(),
                status_bar: Vec::new(),
                window_title: None,
                process: None,
                process_product: None,
                process_version: None,
                object: None,
                focus_chain: Vec::new(),
                focus_siblings: Vec::new(),
                focus_subtree: None,
                list_position: None,
                column_headers: Vec::new(),
                text_context: None,
                region: None,
                page: None,
                top_window_title: None,
                top_window_class: None,
                app_window_texts: Vec::new(),
                top_window_owner_enabled: None,
                virtual_desktop: None,
                dialog_lines: Vec::new(),
                dialog_text: Vec::new(),
                dialog_page: None,
                group_box: None,
                default_button: None,
                dialog_tree: None,
                notification: None,
                mouse: None,
                point: None,
                msaa_tree: None,
                msaa_siblings: Vec::new(),
                msaa_ancestors: Vec::new(),
                msaa_description: None,
                netui_control: None,
                modal_dialog: None,
            };
            (state.sink)(event, None);
            state.count += 1;
            return;
        }
        // Every change is passed on with its object; the engine is told at most every
        // PAGE_CHANGE_INTERVAL.
        let notify = !state
            .page_changed_at
            .is_some_and(|at| at.elapsed() < PAGE_CHANGE_INTERVAL);
        if notify {
            tracing::debug!(
                event = win_event,
                object = id_child,
                dropped_before = state.page_changes_dropped,
                "page changed"
            );
            state.page_changed_at = Some(std::time::Instant::now());
            state.page_changes_dropped = 0;
        } else {
            state.page_changes_dropped += 1;
        }
        if let Some(page_changed) = state.page_changed.as_mut() {
            page_changed(PageChange {
                event: win_event,
                object: id_child,
                foreground,
                notify,
            });
        }
    });
}

/// The window class of a Chromium page ("Chrome Legacy Window").
const CHROME_PAGE_WINDOW: &str = "Chrome_RenderWidgetHostHWND";

/// IA2 text inserted into and removed from an object's text (`AccessibleEventId.idl`).
pub const IA2_EVENT_TEXT_INSERTED: u32 = 0x011E;
pub const IA2_EVENT_TEXT_REMOVED: u32 = 0x011F;

/// An object shown, hidden or reordered in the page in front (`EVENT_OBJECT_SHOW`,
/// `_HIDE`, `_REORDER`), or whose text changed (`IA2_EVENT_TEXT_INSERTED`, `_REMOVED`),
/// by its (negative) IA2 uniqueID. `notify`: the engine is to be
/// told now (at most every [`PAGE_CHANGE_INTERVAL`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageChange {
    pub event: u32,
    pub object: i32,
    pub foreground: isize,
    pub notify: bool,
}

/// Chromium chrome can attach custom landmark metadata to a native edit
/// or combo box. It is a presentation classification, never C1 edit or
/// interception authority. Preserve actual document landmarks and do not
/// infer an edit from a localized name, an application title or ARIA alone.
fn normalize_native_browser_edit(chain: &mut [UiaNode], class: &str) {
    const UIA_EDIT: i32 = 50004;
    const UIA_COMBOBOX: i32 = 50003;
    if !class.starts_with("Chrome_")
        || chain
            .iter()
            .any(|node| node.control_type == okur_windows_model::event_trace::UIA_DOCUMENT)
    {
        return;
    }
    let Some(leaf) = chain.last_mut().filter(|node| {
        matches!(node.aria_role.as_deref(), Some("textbox" | "combobox"))
            && node.landmark_type.is_some()
    }) else {
        return;
    };
    let native_edit = matches!(leaf.control_type, UIA_EDIT | UIA_COMBOBOX);
    // Content-free evidence of transient provider classification: no name,
    // text, value, window handle, native ID, or keystroke in this diagnostic.
    tracing::debug!(
        control_type = leaf.control_type,
        native_edit,
        focused = leaf.has_keyboard_focus,
        readonly = ?leaf.value_is_read_only,
        password = leaf.is_password,
        "browser native field classification"
    );
    if native_edit {
        leaf.landmark_type = None;
        leaf.localized_landmark_type = None;
    }
}

/// A confirmed read-only browser document root is not a text field. Its
/// content belongs to the document worker, not an eager field-context read
/// which can fetch the whole text before delivering useful focus metadata.
/// Unknown or explicitly writable documents keep the existing read path.
fn read_only_browser_document_focus(
    class: &str,
    chain: &[UiaNode],
    object: Option<&TraceObject>,
) -> bool {
    // Chromium can name the top-level HWND for the very same focused
    // document (especially on ARM64). Do not require the render HWND when
    // the actual focused UIA leaf independently identifies a Document.
    if !matches!(class, CHROME_PAGE_WINDOW | "Chrome_WidgetWin_1") {
        return false;
    }
    let Some(leaf) = chain.last() else {
        return false;
    };
    if leaf.control_type != okur_windows_model::event_trace::UIA_DOCUMENT
        || leaf.value_is_read_only == Some(false)
        || leaf.is_password
        || leaf
            .aria_role
            .as_deref()
            .is_some_and(|role| !matches!(role, "" | "document"))
    {
        return false;
    }
    leaf.value_is_read_only == Some(true)
        || leaf.aria_properties.as_deref().is_some_and(|properties| {
            properties
                .split(';')
                .any(|property| property.trim() == "readonly=true")
        })
        || (class == CHROME_PAGE_WINDOW
            && object.is_some_and(|object| {
                // A top-level WinEvent's MSAA object may be unrelated to the
                // focused document. Use this fallback only on its render HWND.
                object.role == Some(0x0f)
                    && object.states & xa11y_windows::ia2::msaa_states::STATE_SYSTEM_READONLY != 0
            }))
}

/// UIA's focus-changed event id.
const UIA_FOCUS_CHANGED: u32 = 20005;
/// An event read taking longer is logged with its stages.
const SLOW_EVENT: std::time::Duration = std::time::Duration::from_millis(250);
/// Posted to the tracer thread by [`UiaFocusHandler`].
const WM_UIA_FOCUS: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 1;

/// A UIA element handed from UIA's event thread to the tracer thread.
struct MtaElement(IUIAutomationElement);
// SAFETY: both threads are in the multithreaded apartment, where a COM object may be
// called from any thread.
unsafe impl Send for MtaElement {}

/// Preserve the window observed by the existing focus callback.
struct QueuedUiaFocus {
    element: MtaElement,
    original_foreground: isize,
    received_at: u128,
}

fn same_focus_window(original: isize, observed: isize) -> bool {
    original != 0 && original == observed
}

fn focus_window_current(hwnd: HWND) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    // SAFETY: read-only native window identity query.
    same_focus_window(hwnd.0 as isize, unsafe { GetForegroundWindow() }.0 as isize)
}

/// Focus changes kept for the tracer thread at most (Tab held down repeats fast).
const MAX_UIA_FOCUSED: usize = 8;

/// Larger live limit still bounds the retained COM references. Unlike a diagnostic
/// trace, the live reader cannot silently forget focus or notification transitions.
const MAX_LIVE_UIA: usize = 128;

fn guarded_uia(
    health: Option<&okur_runtime::EventSink>,
    kind: &'static str,
    work: impl FnOnce() -> windows::core::Result<()>,
) -> windows::core::Result<()> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)) {
        Ok(result) => result,
        Err(_) => {
            tracing::error!(kind, "UIA callback panicked");
            if let Some(health) = health {
                health.fault(kind);
            }
            Ok(())
        }
    }
}

/// Native callback mailbox belonging to exactly one registration lifetime.
/// None is terminal: a late callback can never enqueue into a new owner.
struct UiaQueue<T> {
    pending: Mutex<Option<VecDeque<T>>>,
    stop: Option<Arc<AtomicBool>>,
}

impl<T> Default for UiaQueue<T> {
    fn default() -> Self {
        Self::new(None)
    }
}

impl<T> UiaQueue<T> {
    fn new(stop: Option<Arc<AtomicBool>>) -> Self {
        Self {
            pending: Mutex::new(Some(VecDeque::new())),
            stop,
        }
    }

    fn stopped(&self) -> bool {
        self.stop
            .as_ref()
            .is_some_and(|stop| stop.load(Ordering::Acquire))
    }

    fn is_open(&self) -> bool {
        !self.stopped() && self.pending.lock().is_ok_and(|q| q.is_some())
    }

    fn has_pending(&self) -> bool {
        self.pending
            .lock()
            .is_ok_and(|q| q.as_ref().is_some_and(|q| !q.is_empty()))
    }

    fn drain(&self) -> Vec<T> {
        self.pending
            .lock()
            .ok()
            .and_then(|mut q| q.as_mut().map(|q| q.drain(..).collect()))
            .unwrap_or_default()
    }

    fn close(&self) -> Option<VecDeque<T>> {
        // Retire under the queue lock. Release COM references outside it.
        self.pending.lock().ok().and_then(|mut q| q.take())
    }
}

struct UiaQueues {
    /// The elements of UIA focus changes not yet recorded, oldest first, for the tracer
    /// thread: on Windows 11 the task switcher's items are named only by the event, while
    /// `GetFocusedElement` answers with the switcher's input pane (seen live on the dev box,
    /// 2026-10-15). Each is recorded: keeping only the latest lost the first item to the
    /// switcher window's own focus right after it.
    focused: Arc<UiaQueue<QueuedUiaFocus>>,
    selected: Arc<UiaQueue<MtaElement>>,
    notifications: Arc<UiaQueue<NativeNotificationCapture>>,
    live_regions: Arc<UiaQueue<MtaElement>>,
    windows_opened: Arc<UiaQueue<(MtaElement, u32)>>,
}

impl UiaQueues {
    fn new(stop: Option<Arc<AtomicBool>>) -> Self {
        Self {
            focused: Arc::new(UiaQueue::new(stop.clone())),
            selected: Arc::new(UiaQueue::new(stop.clone())),
            notifications: Arc::new(UiaQueue::new(stop.clone())),
            live_regions: Arc::new(UiaQueue::new(stop.clone())),
            windows_opened: Arc::new(UiaQueue::new(stop)),
        }
    }

    fn close(&self) {
        // Fence every mailbox before dropping retained provider references.
        let retired = (
            self.focused.close(),
            self.selected.close(),
            self.notifications.close(),
            self.live_regions.close(),
            self.windows_opened.close(),
        );
        drop(retired);
    }
}

fn enqueue_uia<T>(
    queue: &UiaQueue<T>,
    value: T,
    health: Option<&okur_runtime::EventSink>,
    kind: &'static str,
) -> bool {
    enqueue_uia_with(queue, health, kind, || Some(value))
}

/// Construct receipt metadata only after the original registration and
/// queue capacity have been accepted. No native calls in this closure.
fn enqueue_uia_with<T>(
    queue: &UiaQueue<T>,
    health: Option<&okur_runtime::EventSink>,
    kind: &'static str,
    value: impl FnOnce() -> Option<T>,
) -> bool {
    let Ok(mut pending) = queue.pending.lock() else {
        if let Some(health) = health {
            health.fault(kind);
        }
        return false;
    };
    if queue.stopped() {
        return false;
    }
    let Some(queue) = pending.as_mut() else {
        return false;
    };
    let limit = if health.is_some() {
        MAX_LIVE_UIA
    } else {
        MAX_UIA_FOCUSED
    };
    if queue.len() >= limit {
        if let Some(health) = health {
            drop(pending);
            health.fault(kind);
            return false;
        }
        queue.pop_front();
        tracing::warn!(kind, "UIA trace queue overflow");
    }
    let Some(value) = value() else {
        drop(pending);
        if let Some(health) = health {
            health.fault(kind);
        }
        return false;
    };
    let wake = queue.is_empty();
    queue.push_back(value);
    wake
}

fn wake_uia(thread: u32, message: u32, health: Option<&okur_runtime::EventSink>) {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW;
    // SAFETY: callback targets the message thread registered for this listener.
    if let Err(error) = unsafe { PostThreadMessageW(thread, message, WPARAM(0), LPARAM(0)) } {
        tracing::warn!(%error, "UIA wake failed");
        if let Some(health) = health {
            health.fault("UIA wake");
        }
    }
}

/// Wakes the tracer thread on UIA focus changes in [`UIA_FOCUS_WINDOWS`]. UIA calls it on
/// its own threads, and it also reports every WinEvent focus (UIA bridges MSAA), so it
/// only checks the foreground window's class, a call that crosses no process.
#[implement(IUIAutomationFocusChangedEventHandler)]
struct UiaFocusHandler {
    thread: u32,
    queue: Arc<UiaQueue<QueuedUiaFocus>>,
    health: Option<okur_runtime::EventSink>,
    observation: Option<NativeObservationLifetime>,
}

impl IUIAutomationFocusChangedEventHandler_Impl for UiaFocusHandler_Impl {
    fn HandleFocusChangedEvent(
        &self,
        sender: windows::core::Ref<IUIAutomationElement>,
    ) -> windows::core::Result<()> {
        guarded_uia(self.health.as_ref(), "UIA focus", || {
            // Before class filtering, deduplication, queueing or COM calls.
            if let Some(lifetime) = &self.observation {
                lifetime.transition();
            }
            if !self.queue.is_open()
                || self
                    .health
                    .as_ref()
                    .is_some_and(okur_runtime::EventSink::is_closed)
            {
                return Ok(());
            }
            use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow};
            let mut class = [0u16; 64];
            // SAFETY: plain Win32 queries with a valid buffer; the post targets a thread
            // that pumps messages until the handler is removed.
            unsafe {
                let original_foreground = GetForegroundWindow();
                let received_at = now_ms();
                let length = GetClassNameW(original_foreground, &mut class);
                let class = String::from_utf16_lossy(class.get(..length as usize).unwrap_or(&[]));
                if UIA_FOCUS_WINDOWS.contains(&class.as_str()) {
                    if let Some(element) = sender.as_ref() {
                        if enqueue_uia(
                            &self.queue,
                            QueuedUiaFocus {
                                element: MtaElement(element.clone()),
                                original_foreground: original_foreground.0 as isize,
                                received_at,
                            },
                            self.health.as_ref(),
                            "UIA focus",
                        ) {
                            wake_uia(self.thread, WM_UIA_FOCUS, self.health.as_ref());
                        }
                    }
                }
            }
            Ok(())
        })
    }
}

/// Records the focus as it is now, as a focus event on the foreground thread's focused
/// window (the foreground window when it has none).
fn record_current_focus() {
    if live_failed() {
        return;
    }
    const OBJID_CLIENT: i32 = -4;
    const EVENT_OBJECT_FOCUS: u32 = 0x8005;
    let focused = keyboard_focus_window();
    if !focused.is_invalid() {
        record("focus", EVENT_OBJECT_FOCUS, focused, OBJID_CLIENT, 0, None);
    }
}

/// The window with the keyboard focus in the foreground thread (the foreground window
/// when none has it). A focus event can arrive on another window: the dialog box whose
/// field has the focus.
pub(crate) fn keyboard_focus_window() -> HWND {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, GUITHREADINFO,
    };
    // SAFETY: plain Win32 queries; the info struct is sized as the call requires.
    unsafe {
        let foreground = GetForegroundWindow();
        let thread = GetWindowThreadProcessId(foreground, None);
        let mut info = GUITHREADINFO {
            cbSize: u32::try_from(std::mem::size_of::<GUITHREADINFO>()).unwrap_or(0),
            ..Default::default()
        };
        match GetGUIThreadInfo(thread, &mut info) {
            Ok(()) if !info.hwndFocus.is_invalid() => info.hwndFocus,
            _ => foreground,
        }
    }
}

/// The window is an up-down control's buddy: an `msctls_updown32` beside it names it as the
/// window it steps (`UDM_GETBUDDY`). JAWS says such an edit as an "edit spin box" [obs,
/// 546/s8].
fn is_spin_buddy(hwnd: HWND) -> bool {
    use windows::core::w;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GetParent, SendMessageTimeoutW, SMTO_ABORTIFHUNG,
    };
    const UDM_GETBUDDY: u32 = 0x0400 + 106;
    // A dialog has a few up-down controls at most; the count bounds a window list that
    // changes as it is walked.
    const MAX_UP_DOWNS: usize = 32;
    // SAFETY: plain Win32 queries on window handles that may be gone (they then fail).
    let Ok(parent) = (unsafe { GetParent(hwnd) }) else {
        return false;
    };
    let mut after: Option<HWND> = None;
    for _ in 0..MAX_UP_DOWNS {
        // SAFETY: as above, with a static class name.
        let Ok(up_down) =
            (unsafe { FindWindowExW(Some(parent), after, w!("msctls_updown32"), None) })
        else {
            return false;
        };
        let mut buddy = 0usize;
        // SAFETY: a read-only query with a timeout, to a window that may be gone or hung.
        let sent = unsafe {
            SendMessageTimeoutW(
                up_down,
                UDM_GETBUDDY,
                WPARAM(0),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                100,
                Some(&mut buddy),
            )
        };
        if sent.0 != 0 && buddy == hwnd.0 as usize {
            return true;
        }
        after = Some(up_down);
    }
    false
}

/// Records the focus UIA reported last, on the tracer thread.
fn record_uia_focus(queue: &UiaQueue<QueuedUiaFocus>) {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let elements = queue.drain();
    let live = queue.stop.is_some();
    for capture in &elements {
        if queue.stopped() || live_failed() {
            break;
        }
        // SAFETY: read-only foreground query.
        let foreground = unsafe { GetForegroundWindow() };
        if live && !same_focus_window(capture.original_foreground, foreground.0 as isize) {
            tracing::debug!("retired foreground UIA focus discarded before native read");
            continue;
        }
        let original = if live {
            HWND(capture.original_foreground as *mut core::ffi::c_void)
        } else {
            foreground
        };
        record_at(
            if live { capture.received_at } else { now_ms() },
            "uia_focus",
            UIA_FOCUS_CHANGED,
            original,
            0,
            0,
            Some(&capture.element.0),
        );
    }
}

/// UIA's element-selected event id.
const UIA_ELEMENT_SELECTED: u32 = 20012;
/// Posted to the tracer thread by [`UiaSelectedHandler`].
const WM_UIA_SELECTED: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 2;

/// Wakes the tracer thread on UIA element selections in [`UIA_SELECTION_PROCESSES`] in
/// front. Selections everywhere reach it (it is registered on the desktop), so it only
/// looks up the foreground window's process before anything else.
#[implement(IUIAutomationEventHandler)]
struct UiaSelectedHandler {
    thread: u32,
    queue: Arc<UiaQueue<MtaElement>>,
    health: Option<okur_runtime::EventSink>,
}

impl IUIAutomationEventHandler_Impl for UiaSelectedHandler_Impl {
    fn HandleAutomationEvent(
        &self,
        sender: windows::core::Ref<IUIAutomationElement>,
        _event: windows::Win32::UI::Accessibility::UIA_EVENT_ID,
    ) -> windows::core::Result<()> {
        guarded_uia(self.health.as_ref(), "UIA selection", || {
            if !self.queue.is_open()
                || self
                    .health
                    .as_ref()
                    .is_some_and(okur_runtime::EventSink::is_closed)
            {
                return Ok(());
            }
            use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
            // SAFETY: plain Win32 call with no preconditions.
            let process = process_name(unsafe { GetForegroundWindow() }).unwrap_or_default();
            if !UIA_SELECTION_PROCESSES
                .iter()
                .any(|p| p.eq_ignore_ascii_case(&process))
            {
                return Ok(());
            }
            // The application in front's own selections only: the taskbar's news feed turns its
            // headlines with selections of its own, and with Settings in front its MSN page's
            // address reached a trace (3155, old-pc, 2026-11-02).
            // SAFETY: a property read on the element UIA passed in.
            let pid = sender
                .as_ref()
                .and_then(|e| unsafe { e.CurrentProcessId() }.ok())
                .and_then(|p| u32::try_from(p).ok())
                .unwrap_or(0);
            if pid == 0 || !foreground_processes().contains(&pid) {
                return Ok(());
            }
            if let Some(element) = sender.as_ref() {
                if enqueue_uia(
                    &self.queue,
                    MtaElement(element.clone()),
                    self.health.as_ref(),
                    "UIA selection",
                ) {
                    wake_uia(self.thread, WM_UIA_SELECTED, self.health.as_ref());
                }
            }
            Ok(())
        })
    }
}

/// Records the selections UIA reported, on the tracer thread.
fn record_uia_selected(queue: &UiaQueue<MtaElement>) {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let elements: Vec<MtaElement> = queue.drain();
    // SAFETY: plain Win32 call with no preconditions.
    let foreground = unsafe { GetForegroundWindow() };
    for element in &elements {
        if queue.stopped() || live_failed() {
            break;
        }
        record(
            "uia_selected",
            UIA_ELEMENT_SELECTED,
            foreground,
            0,
            0,
            Some(&element.0),
        );
    }
}

const WM_UIA_NOTIFICATION: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 3;

/// The processes of the window in front: its own, and for a UWP app in a frame
/// (ApplicationFrameHost: Windows Settings) the app's, which owns its core window.
/// Windows' shell, whose UIA notifications are its toasts ("New notification from Windows
/// PowerShell, ...", which JAWS says whatever is in front [obs, 533/s1]): the notification
/// host, or Explorer.
fn is_notification_host(pid: u32) -> bool {
    process_name_of(pid).is_some_and(|name| {
        name.eq_ignore_ascii_case("ShellExperienceHost.exe")
            || name.eq_ignore_ascii_case("explorer.exe")
    })
}

fn foreground_processes() -> [u32; 2] {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    // SAFETY: plain Win32 call with no preconditions.
    processes_of_front(unsafe { GetForegroundWindow() })
}

/// The core window of a Store app's frame `frame` (`Windows.UI.Core.CoreWindow`): the app's
/// own window, in another process than the frame's.
pub(crate) fn core_window(frame: HWND) -> Option<HWND> {
    use windows::core::w;
    use windows::Win32::UI::WindowsAndMessaging::FindWindowExW;
    // SAFETY: a plain Win32 query with a static class name.
    unsafe { FindWindowExW(Some(frame), None, w!("Windows.UI.Core.CoreWindow"), None) }.ok()
}

/// [`foreground_processes`] of the window `foreground`.
fn processes_of_front(foreground: HWND) -> [u32; 2] {
    let mut frame = 0u32;
    let mut app = 0u32;
    // SAFETY: plain Win32 queries with valid out-pointers.
    unsafe {
        GetWindowThreadProcessId(foreground, Some(&mut frame));
        if let Some(core) = core_window(foreground) {
            GetWindowThreadProcessId(core, Some(&mut app));
        }
    }
    [frame, app]
}

/// Wakes the tracer thread on UIA notifications from the application in front: what an
/// application says without a focus or a live region (Settings' search box: "Suggestions
/// available", which JAWS reads; dev box, 2026-10-16).
#[implement(IUIAutomationNotificationEventHandler)]
struct UiaNotificationHandler {
    thread: u32,
    queue: Arc<UiaQueue<NativeNotificationCapture>>,
    health: Option<okur_runtime::EventSink>,
    next_receipt: AtomicU64,
    observation: Option<NativeObservationLifetime>,
}

fn notification_receipt(next: &AtomicU64) -> Option<u64> {
    next.try_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
        value.checked_add(1)
    })
    .ok()
}

impl IUIAutomationNotificationEventHandler_Impl for UiaNotificationHandler_Impl {
    fn HandleNotificationEvent(
        &self,
        sender: windows::core::Ref<IUIAutomationElement>,
        kind: NotificationKind,
        processing: NotificationProcessing,
        display: &windows::core::BSTR,
        activity: &windows::core::BSTR,
    ) -> windows::core::Result<()> {
        guarded_uia(self.health.as_ref(), "UIA notification", || {
            if !self.queue.is_open()
                || self
                    .health
                    .as_ref()
                    .is_some_and(okur_runtime::EventSink::is_closed)
            {
                return Ok(());
            }
            // Keep the original negative-only registration ticket before
            // asking the sender anything; never create a ticket on drain.
            let ticket = self
                .observation
                .as_ref()
                .and_then(|owner| owner.ticket().ok());
            let received_at = now_ms();
            use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
            // SAFETY: native foreground observation before querying the sender.
            let original_foreground = unsafe { GetForegroundWindow() };
            let foreground = processes_of_front(original_foreground);
            // SAFETY: property-only query on the element UIA passed in.
            let pid = sender
                .as_ref()
                .and_then(|e| unsafe { e.CurrentProcessId() }.ok())
                .and_then(|p| u32::try_from(p).ok())
                .unwrap_or(0);
            let foreground_source = pid != 0 && foreground.contains(&pid)
                && !original_foreground.is_invalid()
                // SAFETY: verify the original front did not change during the PID query.
                && unsafe { GetForegroundWindow() } == original_foreground;
            if pid == 0 || !(foreground_source || is_notification_host(pid)) {
                // Do not materialize text from an unrelated process.
                let units = display.len();
                tracing::debug!(units, "UIA notification from a process behind, not taken");
                return Ok(());
            }
            let origin = if foreground_source {
                ticket.and_then(|ticket| {
                    NativeNotificationOrigin::capture(ticket, original_foreground, pid).ok()
                })
            } else {
                None
            };
            // Compatibility route only. This does not establish typed
            // ordinary sensitivity or replace C1/W2 output admission.
            let text = display.to_string();
            if text.trim().is_empty() {
                return Ok(());
            }
            tracing::debug!(chars = text.chars().count(), "UIA notification");
            let notification = okur_windows_model::event_trace::TraceNotification {
                text,
                processing: processing.0,
                process: process_name_of(pid),
            };
            // This registration's accepted mailbox order is monotonic even
            // when COM invokes handlers concurrently. The original receipt
            // time remains independent of acquisition and drain latency.
            if enqueue_uia_with(
                &self.queue,
                self.health.as_ref(),
                "UIA notification",
                || {
                    Some(NativeNotificationCapture {
                        notification,
                        evidence: NativeNotificationEvidence {
                            ordinal: notification_receipt(&self.next_receipt)?,
                            received_at,
                            kind: kind.0,
                            processing: processing.0,
                            has_activity: !activity.is_empty(),
                            sender_pid: pid,
                            original_foreground: original_foreground.0 as isize,
                            foreground_source,
                            origin,
                        },
                    })
                },
            ) {
                wake_uia(self.thread, WM_UIA_NOTIFICATION, self.health.as_ref());
            }
            Ok(())
        })
    }
}

/// Records the notifications UIA reported, on the tracer thread.
fn record_uia_notifications(queue: &UiaQueue<NativeNotificationCapture>) {
    for NativeNotificationCapture {
        notification,
        evidence,
    } in queue.drain()
    {
        if queue.stopped() || live_failed() {
            break;
        }
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            let Some(state) = state.as_mut() else { return };
            let event = TraceEvent {
                t_ms: if state.live {
                    evidence.received_at
                } else {
                    now_ms()
                },
                event: "uia_notification".to_owned(),
                win_event: UIA_NOTIFICATION_EVENT,
                hwnd: 0,
                id_object: 0,
                id_child: 0,
                window_class: None,
                window_style: None,
                spin_box: false,
                focus_window_class: None,
                focus_elsewhere: false,
                menu_bar: Vec::new(),
                status_bar: Vec::new(),
                window_title: None,
                process: None,
                process_product: None,
                process_version: None,
                object: None,
                focus_chain: Vec::new(),
                focus_siblings: Vec::new(),
                focus_subtree: None,
                list_position: None,
                column_headers: Vec::new(),
                text_context: None,
                region: None,
                page: None,
                top_window_title: None,
                top_window_class: None,
                app_window_texts: Vec::new(),
                top_window_owner_enabled: None,
                virtual_desktop: None,
                dialog_lines: Vec::new(),
                dialog_text: Vec::new(),
                dialog_page: None,
                group_box: None,
                default_button: None,
                dialog_tree: None,
                notification: Some(notification),
                mouse: None,
                point: None,
                msaa_tree: None,
                msaa_siblings: Vec::new(),
                msaa_ancestors: Vec::new(),
                msaa_description: None,
                netui_control: None,
                modal_dialog: None,
            };
            (state.sink)(event, state.live.then_some(evidence));
            state.count += 1;
        });
    }
}

/// How long the mouse stays where it went before a trace reads what it points to.
const MOUSE_REST: std::time::Duration = std::time::Duration::from_millis(100);

/// Records where the mouse pointer went, when it moved since last looked at: the JAWS
/// cursor follows it, and JAWS's routing moves it. Windows raises no event for that. A
/// trace (not the live screen reader, which asks when it wants) also records what the
/// mouse points to once it rests there, a `mouse_point`, for mouse echo in replay.
fn record_mouse_move() {
    if live_failed() {
        return;
    }
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut point = POINT::default();
    // SAFETY: valid out-pointer.
    if unsafe { GetCursorPos(&mut point) }.is_err() {
        return;
    }
    let at = [point.x, point.y];
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let Some(state) = state.as_mut() else { return };
        if state.last_mouse == Some(at) {
            let rested = state
                .mouse_moved_at
                .is_some_and(|moved| moved.elapsed() >= MOUSE_REST);
            if !state.live && rested {
                state.mouse_moved_at = None;
                let read = state
                    .uia
                    .as_ref()
                    .and_then(|uia| crate::mouse_point::read(uia, at[0], at[1]));
                if let Some((chain, texts)) = read {
                    let mut event = mouse_event(None);
                    event.event = "mouse_point".to_owned();
                    event.focus_chain = chain;
                    event.point = Some(TracePoint { at, texts });
                    (state.sink)(event, None);
                    state.count += 1;
                }
            }
            return;
        }
        state.last_mouse = Some(at);
        state.mouse_moved_at = Some(std::time::Instant::now());
        (state.sink)(mouse_event(Some(at)), None);
        state.count += 1;
    });
}

/// A `mouse_move` to `at`, with nothing else read.
fn mouse_event(at: Option<[i32; 2]>) -> TraceEvent {
    TraceEvent {
        mouse: at,
        ..bare_event(now_ms(), "mouse_move")
    }
}

/// An event with nothing read about it but its name and time.
fn bare_event(t_ms: u128, name: &str) -> TraceEvent {
    TraceEvent {
        t_ms,
        event: name.to_owned(),
        win_event: 0,
        hwnd: 0,
        id_object: 0,
        id_child: 0,
        window_class: None,
        window_style: None,
        spin_box: false,
        focus_window_class: None,
        focus_elsewhere: false,
        menu_bar: Vec::new(),
        status_bar: Vec::new(),
        window_title: None,
        process: None,
        process_product: None,
        process_version: None,
        object: None,
        focus_chain: Vec::new(),
        focus_siblings: Vec::new(),
        focus_subtree: None,
        list_position: None,
        column_headers: Vec::new(),
        text_context: None,
        region: None,
        page: None,
        top_window_title: None,
        top_window_class: None,
        app_window_texts: Vec::new(),
        top_window_owner_enabled: None,
        virtual_desktop: None,
        dialog_lines: Vec::new(),
        dialog_text: Vec::new(),
        dialog_page: None,
        group_box: None,
        default_button: None,
        dialog_tree: None,
        notification: None,
        mouse: None,
        point: None,
        msaa_tree: None,
        msaa_siblings: Vec::new(),
        msaa_ancestors: Vec::new(),
        msaa_description: None,
        netui_control: None,
        modal_dialog: None,
    }
}

/// UIA's notification event id.
const UIA_NOTIFICATION_EVENT: u32 = 20035;

const WM_UIA_LIVE_REGION: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 4;
/// UIA's live region changed event id.
const UIA_LIVE_REGION_EVENT: u32 = 20024;

/// Wakes the tracer thread when a live region changes in the application in front: a
/// native application's (Windows Settings' cards as a page is shown again). A browser's
/// page regions are read through IA2 from their WinEvent instead.
#[implement(IUIAutomationEventHandler)]
struct UiaLiveRegionHandler {
    thread: u32,
    queue: Arc<UiaQueue<MtaElement>>,
    health: Option<okur_runtime::EventSink>,
}

impl IUIAutomationEventHandler_Impl for UiaLiveRegionHandler_Impl {
    fn HandleAutomationEvent(
        &self,
        sender: windows::core::Ref<IUIAutomationElement>,
        _event: windows::Win32::UI::Accessibility::UIA_EVENT_ID,
    ) -> windows::core::Result<()> {
        guarded_uia(self.health.as_ref(), "UIA live region", || {
            if !self.queue.is_open()
                || self
                    .health
                    .as_ref()
                    .is_some_and(okur_runtime::EventSink::is_closed)
            {
                return Ok(());
            }
            let Some(element) = sender.as_ref() else {
                return Ok(());
            };
            // SAFETY: property reads on the element UIA passed in.
            let pid = unsafe { element.CurrentProcessId() }
                .ok()
                .and_then(|p| u32::try_from(p).ok())
                .unwrap_or(0);
            if pid == 0 || !foreground_processes().contains(&pid) {
                return Ok(());
            }
            // SAFETY: as above.
            let framework = unsafe { element.CurrentFrameworkId() }
                .map(|f| f.to_string())
                .unwrap_or_default();
            if matches!(framework.as_str(), "Chrome" | "Gecko") {
                return Ok(());
            }
            if enqueue_uia(
                &self.queue,
                MtaElement(element.clone()),
                self.health.as_ref(),
                "UIA live region",
            ) {
                wake_uia(self.thread, WM_UIA_LIVE_REGION, self.health.as_ref());
            }
            Ok(())
        })
    }
}

/// Records the live regions UIA reported, each with what it holds, on the tracer thread.
fn record_uia_live_regions(queue: &UiaQueue<MtaElement>) {
    let elements: Vec<MtaElement> = queue.drain();
    for element in elements {
        if queue.stopped() || live_failed() {
            break;
        }
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            let Some(state) = state.as_mut() else { return };
            let Some(region) = state
                .uia
                .as_ref()
                .and_then(|uia| crate::uia_capture::element_subtree(uia, &element.0, 2))
            else {
                return;
            };
            let event = TraceEvent {
                t_ms: now_ms(),
                event: "uia_live_region".to_owned(),
                win_event: UIA_LIVE_REGION_EVENT,
                hwnd: 0,
                id_object: 0,
                id_child: 0,
                window_class: None,
                window_style: None,
                spin_box: false,
                focus_window_class: None,
                focus_elsewhere: false,
                menu_bar: Vec::new(),
                status_bar: Vec::new(),
                window_title: None,
                process: None,
                process_product: None,
                process_version: None,
                object: None,
                focus_chain: Vec::new(),
                focus_siblings: Vec::new(),
                focus_subtree: Some(region),
                list_position: None,
                column_headers: Vec::new(),
                text_context: None,
                region: None,
                page: None,
                top_window_title: None,
                top_window_class: None,
                app_window_texts: Vec::new(),
                top_window_owner_enabled: None,
                virtual_desktop: None,
                dialog_lines: Vec::new(),
                dialog_text: Vec::new(),
                dialog_page: None,
                group_box: None,
                default_button: None,
                dialog_tree: None,
                notification: None,
                mouse: None,
                point: None,
                msaa_tree: None,
                msaa_siblings: Vec::new(),
                msaa_ancestors: Vec::new(),
                msaa_description: None,
                netui_control: None,
                modal_dialog: None,
            };
            (state.sink)(event, None);
            state.count += 1;
        });
    }
}

const WM_UIA_WINDOW_OPENED: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 5;
/// UIA's window opened event id.
const UIA_WINDOW_OPENED_EVENT: u32 = 20016;

/// Wakes the tracer thread when one of the shell's windows opens: a toast's banner, a
/// Windows.UI.Core.CoreWindow of ShellExperienceHost on Windows 10, which raises only UIA's
/// WindowOpened as it shows (`docs/references/notifications-research.md`). The 533 traces
/// had no event of the toast JAWS said [obs, 533/s1].
#[implement(IUIAutomationEventHandler)]
struct UiaWindowOpenedHandler {
    thread: u32,
    queue: Arc<UiaQueue<(MtaElement, u32)>>,
    health: Option<okur_runtime::EventSink>,
}

impl IUIAutomationEventHandler_Impl for UiaWindowOpenedHandler_Impl {
    fn HandleAutomationEvent(
        &self,
        sender: windows::core::Ref<IUIAutomationElement>,
        _event: windows::Win32::UI::Accessibility::UIA_EVENT_ID,
    ) -> windows::core::Result<()> {
        guarded_uia(self.health.as_ref(), "UIA window opened", || {
            if !self.queue.is_open()
                || self
                    .health
                    .as_ref()
                    .is_some_and(okur_runtime::EventSink::is_closed)
            {
                return Ok(());
            }
            let Some(element) = sender.as_ref() else {
                return Ok(());
            };
            // SAFETY: a property read on the element UIA passed in.
            let pid = unsafe { element.CurrentProcessId() }
                .ok()
                .and_then(|p| u32::try_from(p).ok())
                .unwrap_or(0);
            if pid == 0 || !is_notification_host(pid) {
                return Ok(());
            }
            if enqueue_uia(
                &self.queue,
                (MtaElement(element.clone()), pid),
                self.health.as_ref(),
                "UIA window opened",
            ) {
                wake_uia(self.thread, WM_UIA_WINDOW_OPENED, self.health.as_ref());
            }
            Ok(())
        })
    }
}

/// Records the shell's windows UIA reported opened, each with what it holds (a toast's
/// title and text), on the tracer thread. Research for now: replay takes none of them.
fn record_uia_windows_opened(queue: &UiaQueue<(MtaElement, u32)>) {
    let opened: Vec<(MtaElement, u32)> = queue.drain();
    for (element, pid) in opened {
        if queue.stopped() || live_failed() {
            break;
        }
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            let Some(state) = state.as_mut() else { return };
            let Some(window) = state
                .uia
                .as_ref()
                .and_then(|uia| crate::uia_capture::element_subtree(uia, &element.0, 4))
            else {
                return;
            };
            let event = TraceEvent {
                t_ms: now_ms(),
                event: "uia_window_opened".to_owned(),
                win_event: UIA_WINDOW_OPENED_EVENT,
                hwnd: 0,
                id_object: 0,
                id_child: 0,
                window_class: None,
                window_style: None,
                spin_box: false,
                focus_window_class: None,
                focus_elsewhere: false,
                menu_bar: Vec::new(),
                status_bar: Vec::new(),
                window_title: None,
                process: process_name_of(pid),
                process_product: None,
                process_version: None,
                object: None,
                focus_chain: Vec::new(),
                focus_siblings: Vec::new(),
                focus_subtree: Some(window),
                list_position: None,
                column_headers: Vec::new(),
                text_context: None,
                region: None,
                page: None,
                top_window_title: None,
                top_window_class: None,
                app_window_texts: Vec::new(),
                top_window_owner_enabled: None,
                virtual_desktop: None,
                dialog_lines: Vec::new(),
                dialog_text: Vec::new(),
                dialog_page: None,
                group_box: None,
                default_button: None,
                dialog_tree: None,
                notification: None,
                mouse: None,
                point: None,
                msaa_tree: None,
                msaa_siblings: Vec::new(),
                msaa_ancestors: Vec::new(),
                msaa_description: None,
                netui_control: None,
                modal_dialog: None,
            };
            (state.sink)(event, None);
            state.count += 1;
        });
    }
}

/// Records one event through the sink, with what the engine needs read now. `element`
/// is the focused element when the event names it (UIA); otherwise UIA's focus is read.
fn record(
    name: &'static str,
    win_event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    element: Option<&IUIAutomationElement>,
) {
    record_at(
        now_ms(),
        name,
        win_event,
        hwnd,
        id_object,
        id_child,
        element,
    );
}

/// [`record`] for an event raised at `t_ms`.
fn record_at(
    t_ms: u128,
    name: &'static str,
    win_event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    element: Option<&IUIAutomationElement>,
) {
    if live_failed() {
        return;
    }
    // Before anything is read: a read that never returns leaves this as the log's last
    // line, naming the event (613's tracer stopped a second after the page loaded).
    tracing::debug!(
        event = name,
        hwnd = hwnd.0 as isize,
        id_object,
        id_child,
        "reading event"
    );
    let (title, class) = if hwnd.is_invalid() {
        (String::new(), String::new())
    } else {
        window_text(hwnd)
    };
    // A change in the dialog last read makes that read stale (performance review P6).
    if !keeps_dialog_read(name, name == "state_change" && is_push_button(hwnd, &class)) {
        dialog_changed(name, hwnd);
    }
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let Some(state) = state.as_mut() else { return };
        if state.live && name == "uia_focus" && !focus_window_current(hwnd) {
            return;
        }
        // A change to the focused control (check box toggled, tree item expanded, combo
        // box value) is spoken with the same context as a focus landing on it.
        let focused = matches!(name, "focus" | "uia_focus");
        let changes_focus_context = matches!(name, "state_change" | "value_change" | "selection");
        // Live, every cross-process read on this thread delays the events behind it: drop
        // what the engine never uses (name and description changes, alerts) and changes
        // in other applications (the taskbar, the tray clock) before reading anything.
        // The window in front renaming itself is kept: its title is read anew.
        let foreground_renamed = name == "name_change"
            && id_object == okur_windows_model::event_trace::OBJID_WINDOW
            && {
                use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
                // SAFETY: plain Win32 call with no preconditions.
                let front = unsafe { GetForegroundWindow() };
                front == hwnd
            };
        // A focus in an application not in front is not the user's: Windows Settings,
        // running behind Chrome, reported its search box focused while the page kept the
        // focus, and JAWS said nothing of it (221, old-pc, 2026-10-18).
        if name == "focus" && in_background_process(hwnd) {
            let behind = Deferred {
                t_ms,
                name,
                win_event,
                hwnd,
                id_object,
                id_child,
            };
            FOCUS_BEHIND.with(|f| *f.borrow_mut() = Some((behind, std::time::Instant::now())));
            return;
        }
        // Nor are its changes recorded: nothing replays them, and the taskbar's news and
        // weather widget put the reference machine's location into traces (its MSN
        // links, old-pc, 2026-10-18).
        let change = matches!(
            name,
            "name_change"
                | "description_change"
                | "value_change"
                | "state_change"
                | "selection"
                | "selection_add"
                | "selection_remove"
                | "selection_within"
                | "text_selection_change"
        );
        if change && in_background_process(hwnd) {
            return;
        }
        // Office's NetUI (its ribbon, its status bar) changes the state of dozens of its
        // objects at each tab or view: 423 state changes read in one trial of Word's
        // ribbon took 35 s and put the tracer 15 s behind the keys (1043, old-pc,
        // 2026-10-25). There only a change to the object last focused is read.
        if name == "focus" {
            state.focused_object = Some((hwnd.0 as isize, id_object));
        }
        if name == "state_change"
            && class == NETUI_CLASS
            && state.focused_object != Some((hwnd.0 as isize, id_object))
        {
            tracing::debug!(event = name, "NetUI state change not read");
            return;
        }
        // The taskbar's news and weather widget is never recorded, even when Explorer is
        // in front: it put the weather where the reference machine is into a trace (its
        // title "13°C ...", 504, old-pc, 2026-10-19).
        if class == okur_windows_model::event_trace::NEWS_AND_WEATHER_CLASS {
            return;
        }
        // A file dialog's navigation pane names the account's pinned and recent folders as
        // it fills its tree (Quick access: 524, round 38); only the focus moving into it is
        // recorded.
        if name != "focus" && class.eq_ignore_ascii_case("SysTreeView32") && in_namespace_tree(hwnd)
        {
            return;
        }
        if state.live
            && ((!LIVE_EVENTS.contains(&name) && !foreground_renamed)
                || (changes_focus_context && !in_foreground_process(hwnd)))
        {
            return;
        }
        // A hung application's window is not read live: each cross-process call into it
        // would wait for it, and every focus and event behind it with it (performance
        // review, 2026-10-20, P4). Its events are dropped until it answers again.
        if state.live && in_hung_window(hwnd) {
            tracing::debug!(event = name, "event of a hung window not read");
            return;
        }
        // A tool tip shown is its MSAA object, read alone: a balloon's name is its title and
        // its text, "Unacceptable Character: You can only type a number here.", which UI
        // Automation gives without the title, and its role tells it from a plain tool tip
        // (research on old-pc, 2026-11-04; [obs, 1138]).
        if name == "tool_tip_shown" {
            let event = TraceEvent {
                win_event,
                hwnd: hwnd.0 as isize,
                id_object,
                id_child,
                window_class: Some(class).filter(|s| !s.is_empty()),
                object: msaa_object(
                    hwnd,
                    okur_windows_model::event_trace::OBJID_CLIENT,
                    CHILDID_SELF,
                ),
                ..bare_event(t_ms, name)
            };
            (state.sink)(event, None);
            state.count += 1;
            return;
        }
        // Live, a window come to the front is its handle to the converter (a renamed window
        // is matched with it); its focus comes in an event of its own. Its focus read here,
        // 12 to 15 cross-process calls, held that focus up: 73% of the recorded windows come
        // to the front have a focus within 200 ms after (second review, 2026-11-03). A trace
        // keeps the whole read, which parity's setup replays.
        if state.live && name == "foreground" {
            let event = TraceEvent {
                win_event,
                hwnd: hwnd.0 as isize,
                id_object,
                id_child,
                window_class: Some(class).filter(|s| !s.is_empty()),
                window_title: Some(title).filter(|s| !s.is_empty()),
                ..bare_event(t_ms, name)
            };
            (state.sink)(event, None);
            state.count += 1;
            return;
        }
        // A state or selection change of another control than the focused one is not read
        // further live: the converter would drop it, and deciding needs only the event's
        // MSAA object. The focus, its ancestors, siblings and text, read for a change, were
        // read in vain for 73% of the state changes recorded (performance review P5,
        // step 2).
        // The object read here is the one recorded: read twice, it cost six more
        // cross-process calls per change (performance review 2026-10-23, P10).
        let mut object_read: Option<Option<TraceObject>> = None;
        if state.live && matches!(name, "state_change" | "selection" | "value_change") {
            let object = msaa_object(hwnd, id_object, id_child);
            let in_focus_window =
                name == "value_change" && object.is_none() && keyboard_focus_window() == hwnd;
            if !okur_windows_model::event_trace::live_change_kept(
                name,
                (hwnd.0 as isize, id_object, id_child),
                object.as_ref(),
                &class,
                in_focus_window,
            ) {
                return;
            }
            object_read = Some(object);
        }
        // A live region outside a Chromium page is read from UIA's own event
        // ([`UiaLiveRegionHandler`]); this one has nothing to read, and its MSAA object took
        // 970 ms to answer as Windows Settings opened (dev box, 2026-10-17).
        if name == "live_region_change" && class != "Chrome_RenderWidgetHostHWND" {
            return;
        }
        // An alert outside a page (a message box's) is read from its dialog's focus.
        if state.live && name == "alert" && class != "Chrome_RenderWidgetHostHWND" {
            return;
        }
        // Each read's end, in milliseconds since the event arrived, for the debug log when
        // an event holds the thread up (a UIA call waiting out its timeout).
        let clock = std::time::Instant::now();
        let mut stages: Vec<(&str, u128)> = Vec::new();
        // The focused element is asked for once: chain and context are read around the
        // same element. A second GetFocusedElement right after a window switch could
        // block for seconds while UIA's focus settled (7 s into Windows 11 Notepad, dev
        // box), and could answer with another element than the chain's.
        let uia_named = matches!(name, "uia_focus" | "uia_selected");
        // The dialog in front shown after its focus was read: read again, as a focus is,
        // for its controls [obs, 665/s3].
        let shown = name == "dialog_shown";
        let reads_focus = focused
            || shown
            || name == "foreground"
            || changes_focus_context
            || name == "uia_selected";
        let asked = match (element, state.uia.as_ref()) {
            // A WinEvent focus is its window's: UI Automation can still give the last focus as
            // the window comes to the front, and the focus would be taken for a repeat of it.
            (None, Some(uia)) if name == "focus" => {
                xa11y_windows::uia_element::focus_in_window(uia, hwnd)
            }
            (None, Some(uia)) if reads_focus => focused_element(uia),
            _ => None,
        };
        let element = element.or(asked.as_ref());
        // The same element named by focus events right after one another is read once:
        // Windows Terminal reports one focus five times, once from each of its windows
        // (dev box, 2026-10-15). Any other focus between them makes the next one new. An
        // event about a child object (a WinForms menu item, while UIA still names the
        // control behind the menu [obs, 302]) is always read.
        let window = hwnd.0 as isize;
        if focused && !uia_named {
            if let (Some(uia), Some(element)) = (state.uia.as_ref(), element) {
                // Another MSAA object of the window is another focus: UIA names only the
                // window of Word's ribbon, whose controls are objects of their own, and took
                // Grow Font's focus right after the ribbon's for a repeat [obs, 1045/s9].
                // UIA's own focus events, passed on as WinEvents with ids of their own,
                // name no MSAA object: the same element again is still a repeat.
                let last = state
                    .last_object_focus
                    .as_ref()
                    .filter(|last| {
                        id_child == CHILDID_SELF && last.names(uia, element, REPEATED_FOCUS)
                    })
                    .map(|last| last.object);
                let repeated = last.is_some_and(|object| {
                    object == id_object || {
                        let read = msaa_object(hwnd, id_object, id_child);
                        let none = read.is_none();
                        object_read = Some(read);
                        none
                    }
                });
                let seen = SeenFocus {
                    element: element.clone(),
                    at: std::time::Instant::now(),
                    window,
                    // A repeat keeps the object it repeats: Word names Cut twice around
                    // UIA's own focus event [obs, 1045/s3].
                    object: last.filter(|_| repeated).unwrap_or(id_object),
                };
                state.last_object_focus = (id_child == CHILDID_SELF).then(|| seen.clone());
                state.last_focus_read = Some(seen);
                if repeated {
                    tracing::debug!(event = name, "repeated focus not read");
                    return;
                }
            }
        }
        // A list's selection and value change for the item just focused (a list view
        // reports both after each arrow key) say nothing the focus did not: 70 ms each,
        // per key (dev box, 2026-10-15). A state change (a check box toggled) is always
        // read.
        if matches!(name, "selection" | "value_change") {
            if let (Some(uia), Some(element)) = (state.uia.as_ref(), element) {
                let echo = state.last_focus_read.as_ref().is_some_and(|last| {
                    last.window == window && last.names(uia, element, FOCUS_ECHO)
                });
                // Slider value changes can be genuine even immediately after focus.
                // SAFETY: read the type of the valid UIA element already identified.
                let slider_change = echo
                    && name == "value_change"
                    && unsafe { element.CurrentControlType() }.is_ok_and(|kind| {
                        kind == windows::Win32::UI::Accessibility::UIA_SliderControlTypeId
                    });
                let tree_child = echo
                    && name == "selection"
                    && id_child > 0
                    && class.contains("SysTreeView32")
                    && object_read
                        .as_ref()
                        .and_then(|o| o.as_ref())
                        .is_some_and(|o| o.role == Some(0x24) && o.states & 0x4 != 0);
                if echo && !slider_change && !tree_child {
                    tracing::debug!(event = name, "focus echo not read");
                    return;
                }
            }
        }
        let verified_tree_item = if state.live
            && (focused || name == "selection")
            && !uia_named
            && id_child > 0
            && class.contains("SysTreeView32")
        {
            let object = object_read.get_or_insert_with(|| msaa_object(hwnd, id_object, id_child));
            match (state.uia.as_ref(), element, object.as_ref()) {
                (Some(uia), Some(tree), Some(object))
                    if object.role == Some(0x24) && object.states & 0x4 != 0 =>
                {
                    object
                        .name
                        .as_deref()
                        .filter(|name| !name.trim().is_empty())
                        .and_then(|name| {
                            xa11y_windows::uia_element::selected_tree_item(uia, tree, name)
                        })
                }
                _ => None,
            }
        } else {
            None
        };
        let element = verified_tree_item.as_ref().or(element);
        stages.push(("element", clock.elapsed().as_millis()));
        // The focused element's properties are fetched once, for the chain and the context.
        let element = match (state.uia.as_ref(), element) {
            (Some(uia), Some(element)) if reads_focus => with_properties(uia, element),
            _ => None,
        };
        // A list view with the focus itself is read at its focused item, as a focus on the
        // item is [obs, 3156/s1]: counted among the list's items, past a details view's
        // header, each step a message to the list view.
        const LIST_VIEW_STEPS: usize = 500;
        let element = match (state.uia.as_ref(), element) {
            (Some(uia), Some(list)) if focused && !uia_named && id_child == CHILDID_SELF => {
                list_view_focused_index(hwnd, &class)
                    .and_then(|index| {
                        xa11y_windows::uia_element::nth_list_item(
                            uia,
                            &list,
                            index,
                            LIST_VIEW_STEPS,
                        )
                    })
                    .and_then(|item| with_properties(uia, &item))
                    .or(Some(list))
            }
            (_, element) => element,
        };
        stages.push(("properties", clock.elapsed().as_millis()));
        let element = element.as_ref();
        let mut focus = match (state.uia.as_ref(), element) {
            (Some(uia), Some(element)) if reads_focus => focus_chain_from(uia, element),
            _ => Vec::new(),
        };
        // Where the focus is on the screen: the PC cursor's place (Alt+Delete). A control
        // that is a window of its own (a Win32 or WinForms control) gives its window's
        // rectangle, in real pixels for this DPI-aware process whatever the window's own
        // awareness: UI Automation gave a WinForms button's unscaled at 125% (516/s8).
        if let (Some(element), Some(focused)) = (element.filter(|_| focused), focus.last_mut()) {
            // SAFETY: property reads on a valid element, then a Win32 read into a RECT.
            // The focus read with its properties brings both (`with_properties`).
            let window = unsafe {
                element
                    .CachedNativeWindowHandle()
                    .or_else(|_| element.CurrentNativeWindowHandle())
            }
            .ok()
            .filter(|h| !h.is_invalid())
            .and_then(|h| {
                let mut rect = windows::Win32::Foundation::RECT::default();
                unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(h, &mut rect) }
                    .ok()
                    .map(|()| rect)
            });
            let from_window = window.is_some();
            let rect = window.or_else(|| {
                unsafe {
                    element
                        .CachedBoundingRectangle()
                        .or_else(|_| element.CurrentBoundingRectangle())
                }
                .ok()
            });
            if let Some(r) = rect {
                focused.bounds = Some([r.left, r.top, r.right, r.bottom]);
                // SAFETY: reads of this thread's awareness; no preconditions.
                let awareness = unsafe {
                    windows::Win32::UI::HiDpi::GetAwarenessFromDpiAwarenessContext(
                        windows::Win32::UI::HiDpi::GetThreadDpiAwarenessContext(),
                    )
                };
                tracing::debug!(
                    bounds = ?focused.bounds,
                    from_window,
                    awareness = awareness.0,
                    "focus bounds"
                );
            }
        }
        stages.push(("chain", clock.elapsed().as_millis()));
        let list_position = if focused || changes_focus_context {
            win32_list_position(hwnd, &class).or_else(|| {
                let focus_window = keyboard_focus_window();
                (focus_window != hwnd)
                    .then(|| win32_list_position(focus_window, &window_text(focus_window).1))
                    .flatten()
            })
        } else {
            None
        };
        stages.push(("position", clock.elapsed().as_millis()));
        // Siblings give a position when nothing else does, and a dialog box's text and
        // buttons. Reading them in a long list took 2 s per item (dev box, 2026-10-15),
        // where the list already gives the position.
        // A UIA focus has no MSAA object: the focused item is UIA's. Read before the siblings,
        // whose need its role tells (a button menu counts its place among them).
        let object = match object_read {
            Some(object) => object,
            None => (!uia_named)
                .then(|| msaa_object(hwnd, id_object, id_child))
                .flatten(),
        };
        let needs_siblings = okur_windows_model::event_trace::focus_needs_siblings(
            &focus,
            list_position.is_some(),
            object.as_ref().and_then(|o| o.role),
        );
        let (focus_siblings, focus_subtree) = match (name, state.uia.as_ref()) {
            // A focus UIA names (the task switcher's items) is read by name alone: on the
            // switcher's first opening its tree answers slowly, and reading around the item
            // held the thread for seconds while the next items went by (dev box).
            (_, Some(_)) if uia_named => (Vec::new(), None),
            (_, Some(uia)) if focused => match element {
                Some(element) => focus_context_of(uia, element, needs_siblings),
                None => (Vec::new(), None),
            },
            (_, Some(uia)) if changes_focus_context => {
                (Vec::new(), element.and_then(|e| focus_subtree_of(uia, e)))
            }
            _ => (Vec::new(), None),
        };
        let column_headers = match (state.uia.as_ref(), element) {
            (Some(uia), Some(element)) if focused && !uia_named => column_headers_of(uia, element),
            _ => Vec::new(),
        };
        stages.push(("context", clock.elapsed().as_millis()));
        // The window is the one in front now, when the focus chain was read: an event's
        // own window can have lost the foreground meanwhile (the task switcher's last
        // events arrive after the switch back, seen live on the dev box).
        let TopWindow {
            title: top_window_title,
            class: top_window_class,
            desktop: virtual_desktop,
            owner_enabled: top_window_owner_enabled,
        } = if focused || shown || name == "foreground" {
            use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
            // SAFETY: plain Win32 call with no preconditions.
            top_window(unsafe { GetForegroundWindow() })
        } else {
            TopWindow::default()
        };
        // A Store app's frame: the texts in its core window, the page's title among them
        // (Windows Settings' "System" [obs, 3158/s14]). Live they are read when Insert+T asks
        // (`Request::AppWindowTexts`), not with every focus, where they cost 4-13 ms of a
        // Settings focus (performance review 2026-11-03, P6); a trace keeps them for replay.
        const APP_WINDOW_CHILDREN: usize = 32;
        let app_window_texts = match (state.uia.as_ref(), top_window_class.as_deref()) {
            (Some(uia), Some("ApplicationFrameWindow")) if focused && !state.live => {
                use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
                // SAFETY: plain Win32 call with no preconditions.
                core_window(unsafe { GetForegroundWindow() })
                    .map(|core| {
                        xa11y_windows::uia_element::window_texts(uia, core, APP_WINDOW_CHILDREN)
                    })
                    .unwrap_or_default()
            }
            _ => Vec::new(),
        };
        let (dialog, dialog_tree, dialog_page, group_box, default_button) = if (focused || shown)
            && top_window_class.as_deref() == Some("#32770")
        {
            use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
            // SAFETY: plain Win32 call with no preconditions.
            let window = unsafe { GetForegroundWindow() };
            // Say Window's controls: the page the focus is on, or the dialog.
            let root =
                crate::screen_lines::page_window(keyboard_focus_window(), window).unwrap_or(window);
            let changes = dialog_changes(window);
            let reused = state.dialog_read.as_ref().filter(|read| {
                read.dialog == window.0 as isize
                    && read.root == root.0 as isize
                    && read.changes == changes
            });
            let (layout, tree) = match reused {
                Some(read) => {
                    tracing::debug!("dialog read reused");
                    (read.layout.clone(), Some(read.tree.clone()))
                }
                None => {
                    let layout = crate::screen_lines::dialog_layout(window);
                    tracing::debug!(text = ?layout.text, "dialog read");
                    let tree = state.uia.as_ref().and_then(|uia| {
                        window_subtree(uia, root)
                            .map(okur_windows_model::event_trace::without_nested_tree_items)
                    });
                    // A dialog still hidden as its focus arrives (the Font dialog,
                    // 541) has no visible controls to lay out yet: read again.
                    // SAFETY: plain Win32 query on a window handle.
                    let shown =
                        unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(window) }
                            .as_bool();
                    state.dialog_read = tree.clone().filter(|_| shown).map(|tree| DialogRead {
                        dialog: window.0 as isize,
                        root: root.0 as isize,
                        changes,
                        layout: layout.clone(),
                        tree,
                    });
                    (layout, tree)
                }
            };
            (
                layout,
                tree,
                crate::screen_lines::page_of(keyboard_focus_window(), window),
                crate::screen_lines::group_box_of(keyboard_focus_window(), window),
                crate::screen_lines::default_button_of(window),
            )
        } else {
            (
                crate::screen_lines::DialogLayout::default(),
                None,
                None,
                None,
                None,
            )
        };
        stages.push(("window", clock.elapsed().as_millis()));
        // An alert in a page (role="alert") is read as a live region: Chromium tells of its
        // new content with an alert event alone, no live region change [obs, round-aria12,
        // 2346/s1].
        let page_alert = name == "alert" && class == "Chrome_RenderWidgetHostHWND";
        let (region, page) = if name == "live_region_change" || page_alert {
            // Live, the page after the change is captured by the listener's page worker.
            chromium_live_region(hwnd, &class, id_child, !state.live)
        } else {
            (None, None)
        };
        // Live, after an edit key the actions worker reads the field once it has settled.
        // Reading here too would race it with a half-updated state (a selection still
        // being extended), and whichever arrived first would be spoken.
        let caret_moved = matches!(name, "caret" | "text_selection_change");
        // The document's value changed: a form field's too, which the text does not show (a
        // check box toggled), so its form fields kept are read again; not for another
        // window's change (Word's ribbon boxes, which put the tracer a step behind, 1061).
        if name == "value_change" {
            crate::text_context::forget_form_fields_of(hwnd.0 as isize);
        }
        // Explicit MSAA protection is authoritative even when the UIA proxy
        // omits IsPassword. Never ask that field for its actual text.
        let protected = object.as_ref().is_some_and(|object| {
            object.role == Some(0x2a)
                && object.states & xa11y_windows::ia2::msaa_states::STATE_SYSTEM_PROTECTED != 0
        }) || focus.last().is_some_and(|node| node.is_password);
        let defer_document_text = state.live
            && focused
            && !caret_moved
            && read_only_browser_document_focus(&class, &focus, object.as_ref());
        if defer_document_text {
            tracing::debug!("read-only browser document focus: field text acquisition skipped");
        } else if state.live
            && focused
            && matches!(class.as_str(), CHROME_PAGE_WINDOW | "Chrome_WidgetWin_1")
        {
            if let Some(leaf) = focus
                .last()
                .filter(|node| node.control_type == okur_windows_model::event_trace::UIA_DOCUMENT)
            {
                // Classify the denied optimization without logging document
                // text, value, title, or an unbounded ARIA property string.
                tracing::debug!(
                    readonly = ?leaf.value_is_read_only,
                    explicit_document_role = leaf.aria_role.as_deref() == Some("document"),
                    native_password = leaf.is_password,
                    "browser document focus retained field text acquisition"
                );
            }
        }
        let text_started = std::time::Instant::now();
        let text_context = if (focused || changes_focus_context || caret_moved)
            && !protected
            && !defer_document_text
            && !uia_named
            && !(state.live && caret_moved)
            && !(caret_moved && newer_caret_waiting(hwnd))
        {
            // A browser's own controls (its address bar) are read as an application's: the
            // page names a focus of its own, which is not the one typed in.
            let in_page = focus
                .iter()
                .any(|n| n.control_type == okur_windows_model::event_trace::UIA_DOCUMENT);
            let read = || {
                state.uia.as_ref().and_then(|uia| {
                    if in_page {
                        crate::text_context::read_focused(uia)
                    } else {
                        crate::text_context::read_focused_outside_page(uia)
                    }
                })
            };
            let first = read();
            // Chromium fires the caret event before its IA2 caret offset moves: a trace
            // reads the field again once it has settled (live, the actions worker polls
            // for the change after the key instead). Only Chromium's: elsewhere (Word) the
            // second read only doubled each caret event's cost. A caret event of a page's
            // text area can come with no focus chain, and read once it kept the caret where
            // it was (1208/s4, "caret: 0" after Down onto a wrapped line's second part).
            let chromium = in_page || class.starts_with("Chrome_");
            if !state.live && chromium && matches!(name, "caret" | "text_selection_change") {
                std::thread::sleep(std::time::Duration::from_millis(40));
                read().or(first)
            } else {
                first
            }
        } else {
            None
        };
        if state.live && focused && class.starts_with("Chrome_") {
            tracing::debug!(
                class = %class,
                deferred = defer_document_text,
                acquired = text_context.is_some(),
                acquisition_us = text_started.elapsed().as_micros(),
                "DOC-P01 native focus text acquisition"
            );
        }
        stages.push(("text", clock.elapsed().as_millis()));
        // A list's rows changing as it draws them are not recorded: the reference machine's
        // own lists (its installed programs) stay out of the public corpus.
        if change
            && object
                .as_ref()
                .is_some_and(okur_windows_model::privacy::unvisited_list_item)
        {
            return;
        }
        // A NetUI window's focus, or an Office command bar's: its MSAA objects, which UI
        // Automation does not reach.
        let netui = match object.as_ref().and_then(|o| o.role) {
            Some(role)
                if focused
                    && (class == NETUI_WINDOW
                        || class == okur_windows_model::event_trace::COMMAND_BAR_CLASS) =>
            {
                netui_read(state.uia.as_ref(), hwnd, id_object, id_child, role)
            }
            _ => NetuiRead::default(),
        };
        let (msaa_tree, msaa_siblings) = (netui.tree, netui.siblings);
        stages.push(("msaa", clock.elapsed().as_millis()));
        if clock.elapsed() > SLOW_EVENT {
            tracing::debug!(event = name, %class, ?stages, "slow event read");
        }
        // Every read's time, for `okur-lab latency`.
        tracing::debug!(
            event = name,
            us = clock.elapsed().as_micros(),
            ?stages,
            "event read"
        );
        // The window with the keyboard focus, which a UIA focus event does not name (it
        // reports the top-level window: 316/s3 after Alt+Tab).
        let focus_window = focused.then(keyboard_focus_window);
        let window_style = focus_window.map(|w| {
            use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongW, GWL_STYLE};
            // SAFETY: plain Win32 call; a window that is gone gives 0.
            unsafe { GetWindowLongW(w, GWL_STYLE) as u32 }
        });
        let focus_window_class = focus_window
            .map(|w| window_text(w).1)
            .filter(|c| !c.is_empty());
        // Use the same effective native class as the compatibility converter.
        // Change/selection observations can carry a fresh focus chain too;
        // leaving their edit metadata unnormalized can reclassify a live
        // omnibox between the settled and rapid focus transitions.
        if state.live && reads_focus {
            let effective_class = if class.is_empty() {
                focus_window_class.as_deref().unwrap_or_default()
            } else {
                class.as_str()
            };
            normalize_native_browser_edit(&mut focus, effective_class);
        }
        let spin_box = focus_window.is_some_and(|w| {
            focus_window_class
                .as_deref()
                .is_some_and(|c| c.eq_ignore_ascii_case("Edit"))
                && is_spin_buddy(w)
        });
        // The keyboard focus outside the event's window once it is read: the focus moved on
        // while the event was read (File Explorer's list as Tab passes it [obs, 3156/s6]).
        let focus_elsewhere = focus_window.is_some_and(|w| {
            use windows::Win32::UI::WindowsAndMessaging::IsChild;
            // SAFETY: a plain query of two window handles; a window that is gone gives false.
            w != hwnd && !unsafe { IsChild(hwnd, w) }.as_bool()
        });
        let (menu_bar, status_bar) = if focused {
            crate::screen_lines::window_bars(hwnd)
        } else {
            (Vec::new(), Vec::new())
        };
        // A focus in a page's dialog: the modal dialog around it, which only IA2 says.
        let modal_dialog = if name == "focus"
            && class == "Chrome_RenderWidgetHostHWND"
            && focus.iter().any(|n| n.is_dialog == Some(true))
        {
            use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GA_ROOT};
            // SAFETY: plain Win32 query on a window handle.
            let top = unsafe { GetAncestor(hwnd, GA_ROOT) };
            xa11y_windows::ia2::chromium_modal_dialog_of(top, id_child)
                .ok()
                .flatten()
        } else {
            None
        };
        // The event's process, its executable read once (it was opened twice per focus, for
        // its name and for its product); what Ctrl+Insert+V says, the focused application's
        // product and version, from the same path.
        let image = process_image(hwnd);
        let (process_product, process_version) = match image.as_deref() {
            Some(path) if focused => product_of_image(path),
            _ => (None, None),
        };
        let event = TraceEvent {
            t_ms,
            event: name.to_owned(),
            win_event,
            hwnd: hwnd.0 as isize,
            id_object,
            id_child,
            window_class: Some(class).filter(|s| !s.is_empty()),
            window_style,
            focus_window_class,
            focus_elsewhere,
            spin_box,
            menu_bar,
            status_bar,
            window_title: Some(title).filter(|s| !s.is_empty()),
            process: image.as_deref().and_then(image_name),
            process_product,
            process_version,
            object,
            focus_chain: focus,
            focus_siblings,
            focus_subtree,
            list_position,
            column_headers,
            text_context,
            region,
            page,
            top_window_title,
            top_window_class,
            app_window_texts,
            top_window_owner_enabled,
            virtual_desktop,
            dialog_lines: dialog.rows,
            dialog_text: dialog.text,
            dialog_page,
            group_box,
            default_button,
            dialog_tree,
            notification: None,
            mouse: None,
            point: None,
            msaa_tree,
            msaa_siblings,
            msaa_ancestors: netui.ancestors,
            msaa_description: netui.description,
            netui_control: netui.control,
            modal_dialog,
        };
        if state.live && name == "uia_focus" && !focus_window_current(hwnd) {
            return;
        }
        if state.live && focused {
            use windows::Win32::UI::WindowsAndMessaging::{
                GetAncestor, GetForegroundWindow, GA_ROOT,
            };
            // SAFETY: read-only window queries. A stale handle cannot confirm focus.
            let front = unsafe { GetForegroundWindow() };
            let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
            let current = keyboard_focus_window();
            let target = (front.0 as isize, current.0 as isize);
            let usable = event
                .focus_chain
                .last()
                .is_some_and(|node| node.has_keyboard_focus)
                || event
                    .object
                    .as_ref()
                    .is_some_and(|object| object.states & 0x4 != 0);
            // Only confirm a native HWND if the focus still belongs to the
            // event and the UIA element does not name a different HWND.
            let element_window = element.and_then(|element| {
                // SAFETY: read on the valid element used for this capture.
                unsafe {
                    element
                        .CachedNativeWindowHandle()
                        .or_else(|_| element.CurrentNativeWindowHandle())
                }
                .ok()
                .filter(|h| !h.is_invalid())
            });
            if usable
                && !event.focus_elsewhere
                && !front.is_invalid()
                && front == root
                && element_window.is_none_or(|w| w == current || w == front)
            {
                state.foreground_recovery.confirm(target);
            } else if !front.is_invalid() && front == root {
                state.last_object_focus = None;
                state
                    .foreground_recovery
                    .miss(target, std::time::Instant::now());
            }
        }
        if live_failed() || (state.live && name == "uia_focus" && !focus_window_current(hwnd)) {
            return;
        }
        (state.sink)(event, None);
        state.count += 1;
    });
    // A focus left out while its window was not yet in front is read as the window comes to
    // the front: Explorer focused Programs and Features' list before showing it, and sent no
    // focus after (old-pc, 2026-11-03).
    if name == "foreground" {
        let behind = FOCUS_BEHIND.with(|f| f.borrow_mut().take());
        if let Some((focus, at)) = behind.filter(|(_, at)| at.elapsed() < FOCUS_BEFORE_FRONT) {
            use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GA_ROOT};
            // SAFETY: plain Win32 queries on window handles; a window that is gone gives none.
            let same = unsafe { GetAncestor(focus.hwnd, GA_ROOT) == GetAncestor(hwnd, GA_ROOT) };
            if same {
                tracing::debug!(
                    waited_ms = at.elapsed().as_millis(),
                    "focus read as its window came to the front"
                );
                record_at(
                    t_ms,
                    focus.name,
                    focus.win_event,
                    focus.hwnd,
                    focus.id_object,
                    focus.id_child,
                    None,
                );
            }
        }
    }
}

/// Delivers accessibility events to `sink` until `keep_running` says to stop, as the
/// harness records them (`okur-lab trace` writes them to a trace file). Returns the number
/// of events delivered. With `page_changes`, the page in front's objects shown, hidden and
/// reordered are delivered too, as `page_change` events with their object ids and nothing
/// read.
pub fn run_recording(
    mut sink: Box<dyn FnMut(TraceEvent)>,
    page_changes: bool,
    keep_running: impl Fn() -> bool,
) -> usize {
    run_hooks(
        Box::new(move |event, _| sink(event)),
        None,
        page_changes,
        None,
        None,
        None,
        keep_running,
    )
    .count
}

/// Delivers accessibility events to `sink` as they happen, with the same capture as
/// [`run_recording`], until `stop` is set. This is the live screen reader's event source,
/// so the engine consumes exactly the event stream the harness records and replays.
/// `page_changed` is told of each change to the page in front outside live regions.
pub(crate) fn run_live(
    sink: NativeTraceSink,
    page_changed: Box<dyn FnMut(PageChange)>,
    stop: &Arc<AtomicBool>,
    ready: std::sync::mpsc::SyncSender<Result<(), String>>,
    health: okur_runtime::EventSink,
    observation: NativeObservationLifetime,
) -> CaptureExit {
    NATIVE_OBSERVATION.with(|state| *state.borrow_mut() = Some(observation.clone()));
    let _registration = ObservationRegistration(observation);
    run_hooks(
        sink,
        Some(page_changed),
        false,
        Some(ready),
        Some(health),
        Some(stop.clone()),
        || !stop.load(std::sync::atomic::Ordering::Acquire),
    )
}

/// The live owner must distinguish a stopped pump from proven native
/// unregistration. Failed removal cannot authorize an in-process restart.
pub(crate) struct CaptureExit {
    pub count: usize,
    pub cleanup_ok: bool,
}

/// Installs the WinEvent hooks on this thread, pumps messages while `keep_running`,
/// and returns the number of events delivered. Live (with `page_changed`), page changes
/// are hooked too.
fn run_hooks(
    sink: NativeTraceSink,
    page_changed: Option<Box<dyn FnMut(PageChange)>>,
    record_page_changes: bool,
    ready: Option<std::sync::mpsc::SyncSender<Result<(), String>>>,
    health: Option<okur_runtime::EventSink>,
    stop: Option<Arc<AtomicBool>>,
    keep_running: impl Fn() -> bool,
) -> CaptureExit {
    let live = page_changed.is_some();
    let queues = UiaQueues::new(stop);
    let registration_started = std::time::Instant::now();
    let stage = |name: &str| {
        if live {
            tracing::debug!(
                stage = name,
                elapsed_ms = registration_started.elapsed().as_millis(),
                "Windows event registration"
            );
        }
    };
    stage("COM initialization");
    let watch = health.as_ref().and_then(|health| {
        health.watch_worker(
            "Windows accessibility capture deadline",
            std::time::Duration::from_secs(20),
        )
    });
    let startup = watch.as_ref().map(|watch| watch.begin());
    let _apartment = match crate::com::Mta::enter() {
        Ok(apartment) => apartment,
        Err(error) => {
            tracing::error!(%error, "accessibility worker could not initialize COM MTA");
            if let Some(ready) = ready {
                let _ = ready.send(Err(error.to_string()));
            }
            return CaptureExit {
                count: 0,
                cleanup_ok: true,
            };
        }
    };
    LIVE_HEALTH.with(|current| *current.borrow_mut() = health.clone());
    // COM callbacks may arrive during registration, before the main pump starts.
    let mut first_message = MSG::default();
    // SAFETY: ensures this thread has a message queue before publishing handlers.
    unsafe {
        let _ = PeekMessageW(&mut first_message, None, 0, 0, PM_NOREMOVE);
    }
    stage("UIA client creation");
    let can_register = || !live || (keep_running() && !live_failed());
    if !can_register() {
        LIVE_HEALTH.with(|current| *current.borrow_mut() = None);
        return CaptureExit {
            count: 0,
            cleanup_ok: true,
        };
    }
    // Activate outside the TraceState borrow: a stalled COM call must
    // not hold that state, and a late result cannot authorize startup.
    let client = if live {
        crate::uia_capture::automation_within_measured(
            1000,
            1000,
            |operation, duration_us, success| {
                tracing::debug!(
                    operation,
                    duration_us,
                    success,
                    elapsed_ms = registration_started.elapsed().as_millis(),
                    "Windows UIA registration native call"
                );
            },
        )
        .ok()
    } else {
        automation().ok()
    };
    if !can_register() {
        drop(client);
        queues.close();
        LIVE_HEALTH.with(|current| *current.borrow_mut() = None);
        return CaptureExit {
            count: 0,
            cleanup_ok: true,
        };
    }
    STATE.with(|s| {
        *s.borrow_mut() = Some(TraceState {
            sink,
            uia: client,
            count: 0,
            live,
            last_object_focus: None,
            last_mouse: None,
            mouse_moved_at: None,
            last_focus_read: None,
            foreground_recovery: ForegroundRecovery::default(),
            dialog_read: None,
            focused_object: None,
            page_changed,
            page_changed_at: None,
            page_changes_dropped: 0,
            record_page_changes,
        })
    });

    if !can_register() {
        queues.close();
        LIVE_HEALTH.with(|current| *current.borrow_mut() = None);
        return CaptureExit {
            count: STATE.with(|s| s.borrow_mut().take().map(|s| s.count).unwrap_or(0)),
            cleanup_ok: true,
        };
    }
    stage("WinEvent hooks");
    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    // SAFETY: out-of-context hooks with a valid callback; unhooked before returning.
    let hooks = unsafe {
        [
            SetWinEventHook(0x0002, 0x0011, None, Some(on_event), 0, 0, flags),
            // EVENT_OBJECT_FOCUS to EVENT_OBJECT_LIVEREGIONCHANGED. Live, without
            // EVENT_OBJECT_LOCATIONCHANGE: its caret moves are read by the actions worker
            // after a key, and the event cost an MSAA object read for nothing each time the
            // caret moved (performance review 2026-10-23, P18). A trace reads the field on
            // them.
            if live {
                SetWinEventHook(0x8005, 0x800A, None, Some(on_event), 0, 0, flags)
            } else {
                SetWinEventHook(0x8005, 0x8019, None, Some(on_event), 0, 0, flags)
            },
            if live {
                SetWinEventHook(0x800C, 0x8019, None, Some(on_event), 0, 0, flags)
            } else {
                HWINEVENTHOOK::default()
            },
            // EVENT_OBJECT_SHOW to EVENT_OBJECT_REORDER: a page's changes, and a dialog's,
            // whose controls read are used again until it changes.
            SetWinEventHook(
                if live { 0x8001 } else { 0x8002 },
                0x8004,
                None,
                Some(on_page_change),
                0,
                0,
                flags,
            ),
            // EVENT_CONSOLE_UPDATE_REGION to EVENT_CONSOLE_UPDATE_SCROLL: a classic
            // console's output, for Screen Echo.
            SetWinEventHook(0x4002, 0x4004, None, Some(on_console_update), 0, 0, flags),
            // IA2's own events: text changed in place (a React time stamp) raises no show,
            // hide or reorder, only IA2_EVENT_TEXT_REMOVED and _INSERTED on the block holding
            // it (old-pc, 2026-10-18). Live takes those two; a trace of page changes takes
            // all of IA2's (IA2_EVENT_ACTION_CHANGED to IA2_EVENT_ROLE_CHANGED).
            if record_page_changes {
                SetWinEventHook(0x0101, 0x0123, None, Some(on_page_change), 0, 0, flags)
            } else if live {
                SetWinEventHook(
                    IA2_EVENT_TEXT_INSERTED,
                    IA2_EVENT_TEXT_REMOVED,
                    None,
                    Some(on_page_change),
                    0,
                    0,
                    flags,
                )
            } else {
                HWINEVENTHOOK::default()
            },
            // Narrow content-free IA2 role change receipt. In diagnostic
            // mode the existing all-IA2 trace registration already covers it.
            if live && !record_page_changes {
                SetWinEventHook(0x0123, 0x0123, None, Some(on_page_change), 0, 0, flags)
            } else {
                HWINEVENTHOOK::default()
            },
        ]
    };

    // SAFETY: plain Win32 call with no preconditions.
    let thread = unsafe { GetCurrentThreadId() };
    let uia_focus: IUIAutomationFocusChangedEventHandler = UiaFocusHandler {
        thread,
        queue: queues.focused.clone(),
        health: health.clone(),
        observation: native_observation(),
    }
    .into();
    let uia = STATE.with(|s| s.borrow().as_ref().and_then(|s| s.uia.clone()));
    stage("UIA focus registration");
    let uia_focus_added = can_register()
        && uia.as_ref().is_some_and(|uia| {
            // SAFETY: a system-wide UIA handler, removed before this thread stops pumping.
            unsafe { uia.AddFocusChangedEventHandler(None, &uia_focus) }
                .inspect_err(|e| tracing::warn!("UIA focus handler not added: {e}"))
                .is_ok()
        });
    let uia_selected: IUIAutomationEventHandler = UiaSelectedHandler {
        thread,
        queue: queues.selected.clone(),
        health: health.clone(),
    }
    .into();
    // SAFETY: UIA client query on a valid automation object.
    if live {
        tracing::debug!(
            added = uia_focus_added,
            elapsed_ms = registration_started.elapsed().as_millis(),
            "Windows UIA focus registration result"
        );
    }
    stage("UIA root");
    let root = uia
        .as_ref()
        .filter(|_| can_register())
        .and_then(|uia| unsafe { uia.GetRootElement() }.ok());
    if live {
        tracing::debug!(
            available = root.is_some(),
            elapsed_ms = registration_started.elapsed().as_millis(),
            "Windows UIA root result"
        );
    }
    stage("UIA selection registration");
    let uia_selected_added = match (uia.as_ref(), root.as_ref()) {
        // SAFETY: a desktop-wide UIA handler, removed before this thread stops pumping.
        (Some(uia), Some(root)) if can_register() => unsafe {
            uia.AddAutomationEventHandler(
                UIA_SelectionItem_ElementSelectedEventId,
                root,
                TreeScope_Subtree,
                None,
                &uia_selected,
            )
        }
        .inspect_err(|e| tracing::warn!("UIA selection handler not added: {e}"))
        .is_ok(),
        _ => false,
    };
    let uia_live_region: IUIAutomationEventHandler = UiaLiveRegionHandler {
        thread,
        queue: queues.live_regions.clone(),
        health: health.clone(),
    }
    .into();
    stage("UIA live-region registration");
    let uia_live_region_added = match (uia.as_ref(), root.as_ref()) {
        // SAFETY: a desktop-wide UIA handler, removed before this thread stops pumping.
        (Some(uia), Some(root)) if can_register() => unsafe {
            uia.AddAutomationEventHandler(
                UIA_LiveRegionChangedEventId,
                root,
                TreeScope_Subtree,
                None,
                &uia_live_region,
            )
        }
        .inspect_err(|e| tracing::warn!("UIA live region handler not added: {e}"))
        .is_ok(),
        _ => false,
    };
    let uia_notification: IUIAutomationNotificationEventHandler = UiaNotificationHandler {
        thread,
        queue: queues.notifications.clone(),
        health: health.clone(),
        next_receipt: AtomicU64::new(1),
        observation: native_observation(),
    }
    .into();
    let uia5 = uia.as_ref().filter(|_| can_register()).and_then(|uia| {
        use windows::core::Interface;
        uia.cast::<windows::Win32::UI::Accessibility::IUIAutomation5>()
            .ok()
    });
    // On old-pc this handler heard none of the notifications a WinForms window raised, which
    // JAWS spoke (820, rounds 247 to 249), nor did any registration `okur-lab
    // probe-notifications` tries; why is open (the plan of round 21).
    stage("UIA notification registration");
    let uia_notification_added = match (uia5.as_ref(), root.as_ref()) {
        // SAFETY: a desktop-wide UIA handler, removed before this thread stops pumping.
        (Some(uia5), Some(root)) if can_register() => unsafe {
            uia5.AddNotificationEventHandler(root, TreeScope_Subtree, None, &uia_notification)
        }
        .inspect_err(|e| tracing::warn!("UIA notification handler not added: {e}"))
        .is_ok(),
        _ => false,
    };
    tracing::debug!(
        added = uia_notification_added,
        uia5 = uia5.is_some(),
        "UIA notification handler"
    );
    let uia_window_opened: IUIAutomationEventHandler = UiaWindowOpenedHandler {
        thread,
        queue: queues.windows_opened.clone(),
        health: health.clone(),
    }
    .into();
    stage("UIA window-opened registration");
    let uia_window_opened_added = match (uia.as_ref(), root.as_ref()) {
        // SAFETY: a desktop-wide UIA handler, removed before this thread stops pumping.
        (Some(uia), Some(root)) if can_register() => unsafe {
            uia.AddAutomationEventHandler(
                UIA_Window_WindowOpenedEventId,
                root,
                TreeScope_Subtree,
                None,
                &uia_window_opened,
            )
        }
        .inspect_err(|e| tracing::warn!("UIA window opened handler not added: {e}"))
        .is_ok(),
        _ => false,
    };
    // The live host must not install its keyboard hook when the mandatory
    // foreground/focus registrations failed. Optional UIA handlers retain their
    // existing diagnostic behavior; recording semantics are unchanged.
    stage("required registrations ready");
    let initialized = if let Some(ready) = ready {
        let foreground = hooks.first().is_some_and(|hook| !hook.is_invalid());
        let focus = hooks.get(1).is_some_and(|hook| !hook.is_invalid());
        let required = foreground && (focus || uia_focus_added) && can_register();
        if !required {
            tracing::error!(
                foreground,
                focus,
                uia_focus_added,
                "required accessibility registrations failed"
            );
        }
        let result = if required {
            Ok(())
        } else {
            Err("Required Windows foreground or focus registration failed".to_owned())
        };
        // Legacy readiness remains unchanged. The candidate observation
        // ticket is available only with BOTH focus sources and page-change
        // receipts; absence never fabricates an independent authority path.
        if let Some(lifetime) = native_observation() {
            if required
                && focus
                && uia_focus_added
                && hooks.get(2).is_some_and(|hook| !hook.is_invalid())
                && hooks.get(3).is_some_and(|hook| !hook.is_invalid())
                && hooks.get(5).is_some_and(|hook| !hook.is_invalid())
                && (record_page_changes || hooks.get(6).is_some_and(|hook| !hook.is_invalid()))
            {
                let _ = lifetime.mark_ready();
            } else {
                lifetime.retire();
            }
        }
        ready.send(result).is_ok() && required && keep_running()
    } else {
        true
    };
    // Where focus is already, as JAWS reads it when it starts: no event will report it.
    if initialized && can_register() {
        in_turn(record_current_focus);
    }

    drop(startup);
    let mut msg = MSG::default();
    // A trace keeps what happened before it was asked to stop: the events still waiting
    // are read, until no message has come for a second (at most a minute). Stopping at
    // once lost Word's lower ribbon and the return to the document, which the tracer had
    // not read yet (1043, old-pc, 2026-10-25). Live, Okur stops at once.
    let mut stop_asked: Option<std::time::Instant> = None;
    let mut last_message = std::time::Instant::now();
    loop {
        if !initialized || live_failed() {
            break;
        }
        if !keep_running() {
            if live {
                break;
            }
            let asked = *stop_asked.get_or_insert_with(std::time::Instant::now);
            if asked.elapsed() >= DRAIN_MAX || last_message.elapsed() >= DRAIN_IDLE {
                break;
            }
        }
        let _work = watch.as_ref().map(|watch| watch.begin());
        // SAFETY: standard message pump; waits at most 50 ms between stop checks.
        unsafe {
            if MsgWaitForMultipleObjects(None, false, 50, QS_ALLINPUT)
                == windows::Win32::Foundation::WAIT_FAILED
            {
                fault_live("Windows accessibility message wait");
                break;
            }
            let mut quit = false;
            let mut uia_focused = false;
            let mut uia_selected_queued = false;
            let mut uia_notified = false;
            let mut uia_live_region_queued = false;
            let mut uia_window_opened_queued = false;
            // Service queued callbacks in bounded turns during live use.
            // Recording keeps its historical drain behavior.
            let mut processed = 0;
            while (!live || processed < 256)
                && !live_failed()
                && (!live || keep_running())
                && PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool()
            {
                if msg.message == windows::Win32::UI::WindowsAndMessaging::WM_QUIT {
                    quit = true;
                    break;
                }
                processed += 1;
                last_message = std::time::Instant::now();
                if msg.hwnd.is_invalid() && msg.message == WM_UIA_FOCUS {
                    // Several focus changes queued meanwhile: the focus now is read once.
                    uia_focused = true;
                    continue;
                }
                if msg.hwnd.is_invalid() && msg.message == WM_UIA_SELECTED {
                    uia_selected_queued = true;
                    continue;
                }
                if msg.hwnd.is_invalid() && msg.message == WM_UIA_NOTIFICATION {
                    uia_notified = true;
                    continue;
                }
                if msg.hwnd.is_invalid() && msg.message == WM_UIA_LIVE_REGION {
                    uia_live_region_queued = true;
                    continue;
                }
                if msg.hwnd.is_invalid() && msg.message == WM_UIA_WINDOW_OPENED {
                    uia_window_opened_queued = true;
                    continue;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if quit {
                if live && keep_running() {
                    fault_live("Windows accessibility message pump quit");
                }
                break;
            }
            if live_failed() || (live && !keep_running()) {
                break;
            }
            in_turn(|| {
                if uia_focused || queues.focused.has_pending() {
                    record_uia_focus(&queues.focused);
                }
                if uia_selected_queued || queues.selected.has_pending() {
                    record_uia_selected(&queues.selected);
                }
                if uia_notified || queues.notifications.has_pending() {
                    record_uia_notifications(&queues.notifications);
                }
                if uia_live_region_queued || queues.live_regions.has_pending() {
                    record_uia_live_regions(&queues.live_regions);
                }
                if uia_window_opened_queued || queues.windows_opened.has_pending() {
                    record_uia_windows_opened(&queues.windows_opened);
                }
                if live {
                    recover_foreground_focus();
                }
                record_mouse_move();
                record_console_text();
            });
        }
    }
    if let Some(lifetime) = native_observation() {
        lifetime.retire();
    }
    queues.close();
    let mut cleanup_ok = true;
    for hook in hooks {
        if !hook.is_invalid() {
            // SAFETY: removal on the original installing thread.
            if !unsafe { UnhookWinEvent(hook) }.as_bool() {
                cleanup_ok = false;
                tracing::error!("native WinEvent unregistration failed");
            }
        }
    }
    if let (Some(uia), Some(root), true) = (uia.as_ref(), root.as_ref(), uia_window_opened_added) {
        // SAFETY: removes the handler added above.
        cleanup_ok &= unsafe {
            uia.RemoveAutomationEventHandler(
                UIA_Window_WindowOpenedEventId,
                root,
                &uia_window_opened,
            )
        }
        .inspect_err(|_| tracing::error!("UIA window-opened unregistration failed"))
        .is_ok();
    }
    if let (Some(uia), Some(root), true) = (uia.as_ref(), root.as_ref(), uia_live_region_added) {
        // SAFETY: removes the handler added above.
        cleanup_ok &= unsafe {
            uia.RemoveAutomationEventHandler(UIA_LiveRegionChangedEventId, root, &uia_live_region)
        }
        .inspect_err(|_| tracing::error!("UIA live-region unregistration failed"))
        .is_ok();
    }
    if let (Some(uia5), Some(root), true) = (uia5.as_ref(), root.as_ref(), uia_notification_added) {
        // SAFETY: removes the handler added above.
        cleanup_ok &= unsafe { uia5.RemoveNotificationEventHandler(root, &uia_notification) }
            .inspect_err(|_| tracing::error!("UIA notification unregistration failed"))
            .is_ok();
    }
    if let (Some(uia), Some(root), true) = (uia.as_ref(), root.as_ref(), uia_selected_added) {
        // SAFETY: removes the handler added above.
        cleanup_ok &= unsafe {
            uia.RemoveAutomationEventHandler(
                UIA_SelectionItem_ElementSelectedEventId,
                root,
                &uia_selected,
            )
        }
        .inspect_err(|_| tracing::error!("UIA selection unregistration failed"))
        .is_ok();
    }

    if let (Some(uia), true) = (uia.as_ref(), uia_focus_added) {
        // SAFETY: removes the handler added above.
        cleanup_ok &= unsafe { uia.RemoveFocusChangedEventHandler(&uia_focus) }
            .inspect_err(|_| tracing::error!("UIA focus unregistration failed"))
            .is_ok();
    }
    if live && !cleanup_ok {
        fault_live("Windows native unregistration incomplete");
    }
    LIVE_HEALTH.with(|current| *current.borrow_mut() = None);
    CaptureExit {
        count: STATE.with(|s| s.borrow_mut().take().map(|s| s.count).unwrap_or(0)),
        cleanup_ok,
    }
}

#[cfg(test)]
mod live_queue_tests {
    use super::*;

    #[test]
    fn delayed_focus_cannot_acquire_replacement_foreground() {
        assert!(same_focus_window(1, 1));
        assert!(!same_focus_window(1, 2));
        assert!(!same_focus_window(1, 0));
        assert!(!same_focus_window(0, 0));
    }

    #[test]
    fn independent_equal_text_notification_receipts_keep_mailbox_order() {
        let queue = UiaQueue::default();
        let next = AtomicU64::new(1);
        let make = |received_at| {
            Some(NativeNotificationCapture {
                notification: okur_windows_model::event_trace::TraceNotification {
                    text: "same synthetic text".to_owned(),
                    processing: 1,
                    process: None,
                },
                evidence: NativeNotificationEvidence {
                    ordinal: notification_receipt(&next)?,
                    received_at,
                    kind: 2,
                    processing: 1,
                    has_activity: true,
                    sender_pid: 1,
                    original_foreground: 1,
                    foreground_source: true,
                    origin: None,
                },
            })
        };
        assert!(enqueue_uia_with(&queue, None, "fixture", || make(10)));
        assert!(!enqueue_uia_with(&queue, None, "fixture", || make(11)));
        let drained = queue.drain();
        assert_eq!(drained.len(), 2);
        assert_eq!(drained.first().map(|n| n.evidence.ordinal), Some(1));
        assert_eq!(drained.last().map(|n| n.evidence.ordinal), Some(2));
        assert_eq!(drained.first().map(|n| n.evidence.received_at), Some(10));
        assert_eq!(drained.last().map(|n| n.evidence.received_at), Some(11));
        assert_eq!(
            drained.first().map(|n| &n.notification.text),
            drained.last().map(|n| &n.notification.text)
        );
        next.store(u64::MAX, Ordering::Relaxed);
        assert!(!enqueue_uia_with(&queue, None, "fixture", || make(12)));
        assert!(queue.drain().is_empty());
    }

    #[test]
    fn stop_request_rejects_callback_before_owner_can_unregister() {
        let stop = Arc::new(AtomicBool::new(false));
        let queue = UiaQueue::new(Some(stop.clone()));
        assert!(enqueue_uia(&queue, 1_u32, None, "synthetic"));
        stop.store(true, Ordering::Release);
        assert!(!queue.is_open());
        assert!(!enqueue_uia(&queue, 2, None, "synthetic"));
        assert_eq!(queue.drain(), vec![1]);
    }

    #[test]
    fn stopped_registration_fences_subsequent_capture_turns() {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let stop = Arc::new(AtomicBool::new(false));
        let registration =
            NativeObservationLifetime::new(stop.clone(), okur_runtime::EventSink::new(tx));
        NATIVE_OBSERVATION.with(|state| *state.borrow_mut() = Some(registration.clone()));
        let _guard = ObservationRegistration(registration);
        assert!(!live_failed());
        let entered = std::cell::Cell::new(0);
        in_turn(|| entered.set(entered.get() + 1));
        stop.store(true, Ordering::Release);
        assert!(live_failed());
        in_turn(|| entered.set(entered.get() + 1));
        assert_eq!(entered.get(), 1);
    }

    #[test]
    fn retired_registration_rejects_late_callbacks_without_touching_new_owner() {
        let old = Arc::new(UiaQueue::default());
        let late_callback = old.clone();
        assert!(enqueue_uia(&old, 1_u32, None, "synthetic"));
        assert_eq!(
            old.close().map(|q| q.into_iter().collect::<Vec<_>>()),
            Some(vec![1])
        );
        assert!(!late_callback.is_open());
        let new = UiaQueue::default();
        assert!(!enqueue_uia(&late_callback, 2, None, "synthetic"));
        assert!(enqueue_uia(&new, 3, None, "synthetic"));
        assert!(old.drain().is_empty());
        assert_eq!(new.drain(), vec![3]);
    }

    #[test]
    fn uia_burst_posts_one_wake_and_retains_order_to_the_limit() {
        let queue = UiaQueue::default();
        assert!(enqueue_uia(&queue, 0_u32, None, "synthetic"));
        for value in 1..MAX_UIA_FOCUSED as u32 {
            assert!(!enqueue_uia(&queue, value, None, "synthetic"));
        }
        assert_eq!(
            queue.drain(),
            (0..MAX_UIA_FOCUSED as u32).collect::<Vec<_>>()
        );
    }
}

#[cfg(test)]
mod foreground_recovery_tests {
    use super::ForegroundRecovery;
    use std::time::{Duration, Instant};

    #[test]
    fn missing_focus_gets_three_attempts_and_then_stops() {
        let mut recovery = ForegroundRecovery::default();
        let start = Instant::now();
        assert!(!recovery.due((1, 1), start));
        assert!(!recovery.due((1, 1), start + Duration::from_millis(249)));
        assert!(recovery.due((1, 1), start + Duration::from_millis(250)));
        assert!(recovery.due((1, 1), start + Duration::from_millis(750)));
        assert!(recovery.due((1, 1), start + Duration::from_millis(1750)));
        assert!(!recovery.due((1, 1), start + Duration::from_secs(20)));
        assert!(!recovery.due((2, 2), start + Duration::from_secs(21)));
        assert!(recovery.due((2, 2), start + Duration::from_secs(22)));
    }

    #[test]
    fn confirmed_focus_cancels_recovery_even_before_first_tick() {
        let mut recovery = ForegroundRecovery::default();
        let start = Instant::now();
        recovery.confirm((1, 1));
        assert!(!recovery.due((1, 1), start));
        assert!(!recovery.due((1, 1), start + Duration::from_secs(20)));
        assert!(!recovery.due((2, 2), start + Duration::from_secs(21)));
        recovery.confirm((2, 2));
        assert!(!recovery.due((2, 2), start + Duration::from_secs(30)));
    }
    #[test]
    fn final_control_in_same_foreground_gets_recovery() {
        let mut recovery = ForegroundRecovery::default();
        let start = Instant::now();
        recovery.confirm((1, 10));
        assert!(!recovery.due((1, 11), start));
        assert!(recovery.due((1, 11), start + Duration::from_millis(250)));
        recovery.confirm((1, 11));
        assert!(!recovery.due((1, 11), start + Duration::from_secs(10)));
        // Even a burst ending at the same HWND can have an incomplete last capture.
        recovery.miss((1, 11), start + Duration::from_secs(10));
        assert!(recovery.due((1, 11), start + Duration::from_millis(10_250)));
        recovery.miss((1, 11), start + Duration::from_millis(10_300));
        assert!(recovery.due((1, 11), start + Duration::from_millis(10_750)));
        assert!(recovery.due((1, 11), start + Duration::from_millis(11_750)));
        recovery.miss((1, 11), start + Duration::from_secs(12));
        assert!(!recovery.due((1, 11), start + Duration::from_secs(30)));
    }
}

#[cfg(test)]
mod live_browser_focus_tests {
    use super::*;

    #[test]
    fn browser_native_edit_metadata_does_not_become_a_landmark() {
        let edit = UiaNode {
            control_type: 50004,
            aria_role: Some("textbox".to_owned()),
            landmark_type: Some(80000),
            value_is_read_only: Some(false),
            ..Default::default()
        };
        let mut native = vec![edit.clone()];
        normalize_native_browser_edit(&mut native, "Chrome_WidgetWin_1");
        let mapped = okur_windows_model::event_trace::focus_event_from_chain(&native, None, None);
        assert!(
            mapped.is_some_and(|focus| focus.role == okur_core::Role::Edit && !focus.in_document)
        );

        let combo = UiaNode {
            control_type: 50003,
            aria_role: Some("combobox".to_owned()),
            ..edit.clone()
        };
        let mut chain = vec![combo];
        normalize_native_browser_edit(&mut chain, "Chrome_WidgetWin_1");
        assert!(
            okur_windows_model::event_trace::focus_event_from_chain(&chain, None, None)
                .is_some_and(|focus| focus.role == okur_core::Role::ComboBox)
        );

        // A provider reporting a custom pane without confirmed native
        // edit type is not upgraded to edit authority or presentation.
        let unknown = UiaNode {
            control_type: 50033,
            ..edit.clone()
        };
        let mut chain = vec![unknown.clone()];
        normalize_native_browser_edit(&mut chain, "Chrome_WidgetWin_1");
        assert_eq!(chain.last(), Some(&unknown));

        let mut page = vec![
            UiaNode {
                control_type: okur_windows_model::event_trace::UIA_DOCUMENT,
                ..Default::default()
            },
            edit.clone(),
        ];
        normalize_native_browser_edit(&mut page, CHROME_PAGE_WINDOW);
        assert_eq!(page.last(), Some(&edit));
        let mut other = vec![edit.clone()];
        normalize_native_browser_edit(&mut other, "NativeApp");
        assert_eq!(other.last(), Some(&edit));
    }

    #[test]
    fn only_confirmed_read_only_document_root_skips_eager_field_text() {
        let mut node = UiaNode {
            control_type: okur_windows_model::event_trace::UIA_DOCUMENT,
            aria_role: Some("document".to_owned()),
            ..Default::default()
        };
        assert!(!read_only_browser_document_focus(
            CHROME_PAGE_WINDOW,
            std::slice::from_ref(&node),
            None
        ));
        node.value_is_read_only = Some(true);
        assert!(read_only_browser_document_focus(
            CHROME_PAGE_WINDOW,
            std::slice::from_ref(&node),
            None
        ));
        assert!(read_only_browser_document_focus(
            "Chrome_WidgetWin_1",
            std::slice::from_ref(&node),
            None
        ));
        assert!(!read_only_browser_document_focus(
            "NativeApp",
            std::slice::from_ref(&node),
            None
        ));
        node.value_is_read_only = Some(false);
        node.aria_properties = Some("readonly=true".to_owned());
        assert!(!read_only_browser_document_focus(
            CHROME_PAGE_WINDOW,
            std::slice::from_ref(&node),
            None
        ));
        assert!(!read_only_browser_document_focus(
            "Chrome_WidgetWin_1",
            std::slice::from_ref(&node),
            None
        ));
        node.value_is_read_only = None;
        assert!(read_only_browser_document_focus(
            CHROME_PAGE_WINDOW,
            std::slice::from_ref(&node),
            None
        ));
        let field = UiaNode {
            control_type: 50004,
            ..Default::default()
        };
        assert!(!read_only_browser_document_focus(
            CHROME_PAGE_WINDOW,
            &[node, field],
            None
        ));
    }
}
