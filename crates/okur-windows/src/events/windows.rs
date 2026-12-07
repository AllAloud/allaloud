//! Windows accessibility events for the live screen reader.
//!
//! Events come from the WinEvent capture that `okur-lab trace` records
//! ([`crate::event_capture::run_live`]). They are converted by the converter parity replay uses
//! ([`EventConverter`]), so the live screen reader consumes
//! the event stream the harness records, replays and verifies against JAWS.

use crate::event_capture::run_live;
use okur_core::AccessibilityEvent;
use okur_runtime::{EventSink, EventSource, RuntimeError};
use okur_windows_model::event_trace::{EventConverter, TraceEvent};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// UIA `Document` control type.
const UIA_DOCUMENT: i32 = 50030;

/// What the page worker is asked to capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PageRequest {
    /// The page after live region changes or other page changes, once they settle.
    Refresh(ForegroundWindow),
    /// The page in full through IA2, at once: just read quickly through UIA, or changed
    /// while the engine was not reading it (forms mode).
    Refine(ForegroundWindow),
    /// The page quickly through UIA, then in full through IA2: for a focus the engine's
    /// buffer does not hold (content a web application added).
    Focus(ForegroundWindow),
    /// The page's changes at once, now that they are over (they came while forms mode was on):
    /// the changed parts when they are known, else the whole page.
    Changes(ForegroundWindow),
    /// A new page focused while it still loads: read as a focus's once Chromium no longer
    /// marks it busy, so that its summary and reading are the whole page's.
    Load(ForegroundWindow),
}

/// The longest a new page is waited for while it loads: a page whose last pictures or
/// scripts never finish is read as it is then.
const LOAD_MAX: std::time::Duration = std::time::Duration::from_secs(5);

/// Whether the page in `window` is still loading (Chromium's document busy).
fn page_loading(window: ForegroundWindow) -> bool {
    let hwnd = windows::Win32::Foundation::HWND(window.0 as *mut core::ffi::c_void);
    xa11y_windows::ia2::chromium_document_busy(hwnd).unwrap_or(false)
}

/// The objects of the page in front whose children changed since its last capture
/// (`EVENT_OBJECT_REORDER`), so that only those parts are read again.
#[derive(Debug, Default)]
struct ChangedParts {
    window: Option<ForegroundWindow>,
    epoch: u64,
    objects: Vec<i32>,
    /// More parts changed than are worth reading one by one: the whole page is read.
    whole_page: bool,
}

/// The most changed parts read one by one; past it the whole page is read.
const MAX_CHANGED_PARTS: usize = 8;

/// Notes a change the hook passed on. Chromium reorders the parent of every object shown or
/// hidden, and raises IA2's text events on the block whose text changed in place, so these
/// name each changed part; shows and hides alone add nothing to read (old-pc, 2026-10-18).
fn note_page_change(
    changed: &Mutex<ChangedParts>,
    epoch: u64,
    change: crate::event_capture::PageChange,
) {
    use crate::event_capture::{IA2_EVENT_TEXT_INSERTED, IA2_EVENT_TEXT_REMOVED};
    const EVENT_OBJECT_REORDER: u32 = 0x8004;
    if !matches!(
        change.event,
        EVENT_OBJECT_REORDER | IA2_EVENT_TEXT_INSERTED | IA2_EVENT_TEXT_REMOVED
    ) {
        return;
    }
    if let Ok(mut parts) = changed.lock() {
        let window = ForegroundWindow(change.foreground);
        if parts.window != Some(window) || parts.epoch != epoch {
            *parts = ChangedParts {
                window: Some(window),
                epoch,
                ..ChangedParts::default()
            };
        }
        if parts.objects.contains(&change.object) {
            return;
        }
        if parts.objects.len() >= MAX_CHANGED_PARTS {
            parts.whole_page = true;
        } else {
            parts.objects.push(change.object);
        }
    }
}

/// The parts changed since the last capture, forgotten as they are taken: `None` when the
/// whole page is to be read (too many parts, or none named).
fn take_changed_parts(
    changed: &Mutex<ChangedParts>,
    window: ForegroundWindow,
    epoch: u64,
) -> Option<Vec<i32>> {
    let mut pending = changed.lock().ok()?;
    // A stale worker must not take another document's queued changes.
    if pending.window != Some(window) || pending.epoch != epoch {
        return None;
    }
    let parts = std::mem::take(&mut *pending);
    (!parts.whole_page && !parts.objects.is_empty()).then_some(parts.objects)
}

/// Reads the changed parts of the page in `window` again, through IA2, and sends them together
/// as [`AccessibilityEvent::PagePartsLoaded`], spliced with one rebuild. False when one cannot be read: the caller reads the
/// whole page.
fn read_changed_parts(
    window: ForegroundWindow,
    objects: &[i32],
    sender: &EventSink,
    current: impl Fn() -> bool,
    scope: u64,
) -> bool {
    use windows::Win32::Foundation::HWND;
    let started = std::time::Instant::now();
    let top = HWND(window.0 as *mut core::ffi::c_void);
    let mut parts = Vec::with_capacity(objects.len());
    for &object in objects {
        if !current() {
            return true;
        }
        match xa11y_windows::ia2::capture_chromium_object(top, object) {
            Ok(node) => parts.push(okur_windows_model::ia2_snapshot::ia2_to_aom(&node)),
            Err(e) => {
                tracing::debug!(object, "page part not read again ({e}): the whole page is");
                return false;
            }
        }
    }
    tracing::debug!(
        parts = parts.len(),
        ms = started.elapsed().as_millis(),
        "page parts read again"
    );
    if !current() {
        tracing::debug!("discarding superseded page parts");
        return true;
    }
    sender.send_scoped(AccessibilityEvent::PagePartsLoaded(parts), Some(scope))
}

/// One pending capture, plus the one being processed. Requests describe the
/// current page, not independent commands: a stronger request for that page
/// covers weaker ones; a new page invalidates all older requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct QueuedPage {
    request: PageRequest,
    epoch: u64,
}

#[derive(Default)]
struct PendingPage {
    next: Option<QueuedPage>,
    window: Option<ForegroundWindow>,
    epoch: u64,
    closed: bool,
}

#[derive(Default)]
struct PageRequests {
    state: Mutex<PendingPage>,
    ready: Condvar,
    document: okur_runtime::events::DocumentEpoch,
    changed: Mutex<ChangedParts>,
    // Sticky failure of actual owner cleanup. The closed process slot
    // is deliberately retained; retrying stop cannot erase this fact.
    cleanup_failed: AtomicBool,
}

impl PageRequests {
    fn send(&self, request: PageRequest) -> bool {
        let Ok(mut state) = self.state.lock() else {
            return false;
        };
        if state.closed {
            return false;
        }
        let window = request.window();
        if state.window != Some(window) {
            state.epoch = self.document.advance();
            state.next = None;
            state.window = Some(window);
        }
        let incoming = QueuedPage {
            request,
            epoch: state.epoch,
        };
        state.next = Some(match state.next {
            Some(old) if old.request.strength() > request.strength() => old,
            _ => incoming,
        });
        self.ready.notify_one();
        true
    }

    /// Follow-up work must retain the original scope, never rebind to a
    /// new document in the same HWND or revive an old foreground window.
    fn send_original(&self, request: PageRequest, epoch: u64) -> bool {
        let Ok(mut state) = self.state.lock() else {
            return false;
        };
        if state.closed
            || state.window != Some(request.window())
            || state.epoch != epoch
            || !self.document.accepts(Some(epoch))
        {
            return false;
        }
        let incoming = QueuedPage { request, epoch };
        state.next = Some(match state.next {
            Some(old) if old.request.strength() > request.strength() => old,
            _ => incoming,
        });
        self.ready.notify_one();
        true
    }

    fn observe_window(&self, window: ForegroundWindow) {
        if let Ok(mut state) = self.state.lock() {
            if state.closed || state.window == Some(window) {
                return;
            }
            state.epoch = self.document.advance();
            state.next = None;
            state.window = Some(window);
        }
    }

    fn invalidate(&self, window: ForegroundWindow) -> u64 {
        if let Ok(mut state) = self.state.lock() {
            if state.closed {
                return state.epoch;
            }
            state.epoch = self.document.advance();
            state.window = Some(window);
            state.next = None;
            return state.epoch;
        }
        self.document.current()
    }

    fn current_scope(&self, window: ForegroundWindow) -> Option<u64> {
        let state = self.state.lock().ok()?;
        (!state.closed && state.window == Some(window) && self.document.accepts(Some(state.epoch)))
            .then_some(state.epoch)
    }

    fn is_current(&self, job: QueuedPage) -> bool {
        self.state.lock().is_ok_and(|state| {
            !state.closed
                && state.epoch == job.epoch
                && state.window == Some(job.request.window())
                && self.document.accepts(Some(job.epoch))
        })
    }

    fn recv_timeout(&self, timeout: Duration) -> Result<QueuedPage, RecvTimeoutError> {
        let state = self
            .state
            .lock()
            .map_err(|_| RecvTimeoutError::Disconnected)?;
        let (mut state, _) = self
            .ready
            .wait_timeout_while(state, timeout, |s| !s.closed && s.next.is_none())
            .map_err(|_| RecvTimeoutError::Disconnected)?;
        if state.closed {
            Err(RecvTimeoutError::Disconnected)
        } else {
            state.next.take().ok_or(RecvTimeoutError::Timeout)
        }
    }

    fn close(&self) {
        if let Ok(mut state) = self.state.lock() {
            if !state.closed {
                self.document.advance();
            }
            state.closed = true;
            state.next = None;
            self.ready.notify_all();
        }
    }
}

static PAGE_REQUESTS: Mutex<Option<Arc<PageRequests>>> = Mutex::new(None);

/// The native window that supplied an accepted source epoch. Do not infer
/// it from a later foreground read (the engine may be behind the producer).
pub(crate) fn source_window(epoch: u64) -> Option<isize> {
    let requests = PAGE_REQUESTS.lock().ok()?;
    let pages = requests.as_ref()?;
    let state = pages.state.lock().ok()?;
    (!state.closed && state.epoch == epoch && pages.document.accepts(Some(epoch)))
        .then_some(state.window)
        .flatten()
        .map(|window| window.0)
        .filter(|window| *window != 0)
}

/// Asks the page worker for a capture of the window in front now.
fn request_page(request: fn(ForegroundWindow) -> PageRequest) -> bool {
    PAGE_REQUESTS
        .lock()
        .ok()
        .and_then(|pages| {
            pages
                .as_ref()
                .map(|tx| tx.send(request(ForegroundWindow::now())))
        })
        .unwrap_or(false)
}

/// Asks the page worker to read the page in front again, for a focus the engine's buffer
/// does not hold. False when no listener runs.
pub fn refresh_page_for_focus() -> bool {
    request_page(PageRequest::Focus)
}

/// Asks the page worker to read the page in front again after it changed: once the changes
/// settle, or at once (`now`) when they are over. False when no listener runs.
pub fn refresh_changed_page(now: bool) -> bool {
    request_page(if now {
        PageRequest::Changes
    } else {
        PageRequest::Refresh
    })
}

/// The top-level window a page request is for, as a plain handle value: the page is captured
/// only while that window is still in front, never some other application's document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ForegroundWindow(isize);

impl ForegroundWindow {
    fn hwnd(self) -> windows::Win32::Foundation::HWND {
        windows::Win32::Foundation::HWND(self.0 as *mut core::ffi::c_void)
    }

    fn now() -> Self {
        use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
        // SAFETY: plain Win32 call with no preconditions.
        Self(unsafe { GetForegroundWindow() }.0 as isize)
    }
}

/// Legacy page cache key. A native runtime ID distinguishes a new document
/// at the same address/title; missing IDs retain the old compatibility
/// behavior, but never replace a previously observed ID. This is not C1
/// revision authority: runtime IDs alone cannot attest content mutations.
#[derive(Debug, PartialEq, Eq)]
struct PageIdentity {
    window: ForegroundWindow,
    address_or_title: String,
    runtime_id: Option<Vec<i32>>,
}

impl PageIdentity {
    fn same_page(&self, other: &Self) -> bool {
        self.window == other.window
            && self.address_or_title == other.address_or_title
            && match (&self.runtime_id, &other.runtime_id) {
                (Some(previous), Some(current)) => previous == current,
                _ => true,
            }
    }

    fn learn_identity(&mut self, observation: Self) {
        if self.runtime_id.is_none() {
            self.runtime_id = observation.runtime_id;
        }
    }
}

fn event_root(event: &TraceEvent) -> Option<ForegroundWindow> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GA_ROOT};
    // SAFETY: read-only Win32 query; invalid/stale HWNDs do not establish a root.
    let root = unsafe { GetAncestor(HWND(event.hwnd as *mut core::ffi::c_void), GA_ROOT) };
    (!root.is_invalid()).then_some(ForegroundWindow(root.0 as isize))
}

pub struct WindowsAccessibilityEventListener {
    stop: Arc<AtomicBool>,
    observation: Option<crate::native_context::NativeObservationLifetime>,
    thread: Option<std::thread::JoinHandle<()>>,
    pages: Option<Arc<PageRequests>>,
    page_thread: Option<std::thread::JoinHandle<()>>,
}

impl WindowsAccessibilityEventListener {
    pub fn new() -> Self {
        Self {
            stop: Arc::new(AtomicBool::new(false)),
            observation: None,
            thread: None,
            pages: None,
            page_thread: None,
        }
    }
}

impl WindowsAccessibilityEventListener {
    /// The exact current registration's content-free observation lifetime.
    /// Not a C1 context/lease, and not evidence of complete native coverage.
    pub fn observation_lifetime(&self) -> Option<crate::native_context::NativeObservationLifetime> {
        self.observation.clone()
    }
}

impl Default for WindowsAccessibilityEventListener {
    fn default() -> Self {
        Self::new()
    }
}

impl EventSource for WindowsAccessibilityEventListener {
    fn start(&mut self, sender: EventSink) -> Result<(), RuntimeError> {
        if self.is_active() {
            return Ok(());
        }
        // Do not revive an old stop flag or overlap an unresolved worker.
        // A failed native teardown is not readiness for another session.
        if self.thread.is_some() || self.page_thread.is_some() || self.pages.is_some() {
            self.stop()?;
        }
        self.stop = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&self.stop);
        let (pages, page_thread) = start_page_worker(sender.clone())?;
        self.pages = Some(pages.clone());
        self.page_thread = Some(page_thread);
        let published = PAGE_REQUESTS.lock().is_ok_and(|mut requests| {
            if requests.is_some() {
                return false;
            }
            *requests = Some(pages.clone());
            true
        });
        if !published {
            let _ = self.stop();
            return Err(RuntimeError::EventSource(
                "Windows page owner already registered".into(),
            ));
        }
        let observation =
            crate::native_context::NativeObservationLifetime::new(stop.clone(), sender.clone());
        self.observation = Some(observation.clone());
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("okur-winevents".to_owned())
            .spawn(move || {
                let mut page: Option<PageIdentity> = None;
                let mut converter = EventConverter::default();
                let changes = sender.clone();
                let health = sender.clone();
                let change_stop = stop.clone();
                let capture_stop = stop.clone();
                let change_pages = pages.clone();
                let page_changed = move |change: crate::event_capture::PageChange| {
                    // Do not attach a late object id to another session or foreground page.
                    if change_stop.load(Ordering::Acquire)
                        || change.foreground != ForegroundWindow::now().0
                    {
                        return;
                    }
                    if let Some(epoch) =
                        change_pages.current_scope(ForegroundWindow(change.foreground))
                    {
                        note_page_change(&change_pages.changed, epoch, change);
                        if change.notify {
                            let _ =
                                changes.send_scoped(AccessibilityEvent::PageChanged, Some(epoch));
                        }
                    }
                };
                let cleanup_pages = pages.clone();
                let sink = move |event: TraceEvent,
                                 receipt: Option<
                    crate::event_capture::NativeNotificationEvidence,
                >| {
                    if !capture_stop.load(Ordering::Acquire) && !sender.is_closed() {
                        if let Some(receipt) = receipt {
                            // Receipt provenance is not a C1 grant or cross-provider
                            // causal proof. Keep compatibility conversion until the
                            // scoped notification/output route is qualified.
                            // Original scope evidence is checked again on
                            // the capture owner. A changed native receipt is
                            // not renewed to match the latest foreground.
                            let original_origin =
                                receipt.origin.as_ref().map(|origin| origin.validate());
                            // The exact decision is computed by the same
                            // historical predicate used by convert(), before
                            // converter mutation. No new text or causal ID
                            // is exposed in diagnostics.
                            let compatibility =
                                converter.notification_compatibility_decision(&event);
                            tracing::debug!(
                                ?compatibility,
                                original_origin = ?original_origin,
                                ordinal = receipt.ordinal,
                                kind = receipt.kind,
                                processing = receipt.processing,
                                has_activity = receipt.has_activity,
                                foreground_source = receipt.foreground_source,
                                sender_known = receipt.sender_pid != 0,
                                original_front_current =
                                    ForegroundWindow::now().0 == receipt.original_foreground,
                                "native notification receipt"
                            );
                        }
                        deliver(&event, &mut converter, &mut page, &sender, &pages);
                    }
                };
                let report = run_live(
                    Box::new(sink),
                    Box::new(page_changed),
                    &stop,
                    ready_tx,
                    health,
                    observation,
                );
                if !report.cleanup_ok {
                    cleanup_pages.cleanup_failed.store(true, Ordering::Release);
                }
                tracing::debug!(
                    count = report.count,
                    cleanup_ok = report.cleanup_ok,
                    "WinEvent listener stopped"
                );
            })
            .map_err(|e| RuntimeError::EventSource(e.to_string()));
        let thread = match thread {
            Ok(thread) => thread,
            Err(error) => {
                let _ = self.stop();
                return Err(error);
            }
        };
        self.thread = Some(thread);
        let result = match ready_rx.recv_timeout(std::time::Duration::from_secs(10)) {
            Ok(result) => result.map_err(RuntimeError::EventSource),
            Err(_) => Err(RuntimeError::EventSource(
                "Windows event registration did not become ready within ten seconds".into(),
            )),
        };
        if result.is_err() {
            let _ = self.stop();
        }
        result
    }

    fn stop(&mut self) -> Result<(), RuntimeError> {
        if let Some(lifetime) = self.observation.take() {
            lifetime.retire();
        }
        if self.thread.is_none() && self.pages.is_none() && self.page_thread.is_none() {
            return Ok(());
        }
        self.stop.store(true, Ordering::Release);
        if let Some(pages) = &self.pages {
            pages.close();
        }
        // Share one deadline, retaining unfinished handles instead of
        // silently declaring the native provider stopped.
        let deadline = Instant::now() + Duration::from_secs(2);
        let capture_stopped = finish_worker(&mut self.thread, deadline);
        let pages_stopped = finish_worker(&mut self.page_thread, deadline);
        if let Some(pages) = &self.pages {
            if matches!(capture_stopped, WorkerFinish::Panicked)
                || matches!(pages_stopped, WorkerFinish::Panicked)
            {
                pages.cleanup_failed.store(true, Ordering::Release);
            }
        }
        if capture_stopped != WorkerFinish::Drained || pages_stopped != WorkerFinish::Drained {
            return Err(RuntimeError::EventSource(
                "Windows native provider teardown incomplete".into(),
            ));
        }
        if self
            .pages
            .as_ref()
            .is_some_and(|pages| pages.cleanup_failed.load(Ordering::Acquire))
        {
            return Err(RuntimeError::EventSource(
                "Windows native registration cleanup failed; restart the reader process".into(),
            ));
        }
        if let Some(pages) = self.pages.take() {
            if let Ok(mut requests) = PAGE_REQUESTS.lock() {
                if requests
                    .as_ref()
                    .is_some_and(|owner| Arc::ptr_eq(owner, &pages))
                {
                    *requests = None;
                }
            }
        }
        Ok(())
    }

    fn is_active(&self) -> bool {
        !self.stop.load(Ordering::Acquire)
            && self
                .thread
                .as_ref()
                .is_some_and(|thread| !thread.is_finished())
            && self
                .page_thread
                .as_ref()
                .is_some_and(|thread| !thread.is_finished())
    }
}

/// Keep a timed-out worker's handle for a later stop. A caller may never
/// interpret a detached, still-running native worker as successful teardown.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WorkerFinish {
    Drained,
    Pending,
    Panicked,
}

fn finish_worker(
    worker: &mut Option<std::thread::JoinHandle<()>>,
    deadline: Instant,
) -> WorkerFinish {
    while worker.as_ref().is_some_and(|thread| !thread.is_finished()) {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return WorkerFinish::Pending;
        }
        std::thread::sleep(remaining.min(Duration::from_millis(10)));
    }
    match worker.take() {
        Some(thread) => {
            if thread.join().is_ok() {
                WorkerFinish::Drained
            } else {
                WorkerFinish::Panicked
            }
        }
        None => WorkerFinish::Drained,
    }
}

impl Drop for WindowsAccessibilityEventListener {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

/// Converts one captured event for the engine, through the [`EventConverter`] parity replay
/// uses. A focus landing in a page that differs from the last one (by its document's title
/// and URL) first loads that page into the buffer.
fn deliver(
    event: &TraceEvent,
    converter: &mut EventConverter,
    page: &mut Option<PageIdentity>,
    sender: &EventSink,
    pages: &PageRequests,
) {
    let window = ForegroundWindow::now();
    // Reject a retired callback before mutating the compatibility converter.
    if event.event == "uia_focus" && event_root(event) != Some(window) {
        return;
    }
    pages.observe_window(window);
    if page
        .as_ref()
        .is_some_and(|previous| previous.window != window)
    {
        *page = None;
    }
    // A queued web focus whose source window left the foreground cannot
    // establish a new document in the replacement window. Reject before
    // updating the stateful compatibility converter.
    if okur_windows_model::event_trace::is_focus(event)
        && event
            .focus_chain
            .iter()
            .any(|node| node.control_type == UIA_DOCUMENT)
        && event_root(event) != Some(window)
    {
        tracing::debug!("stale document focus dropped before conversion");
        return;
    }
    let events = converter.convert(event);
    if events.is_empty() && okur_windows_model::event_trace::is_focus(event) {
        tracing::debug!(class = ?event.window_class, "focus event without a usable focus chain");
    }
    for converted in events {
        // The page after a live region change is captured off this thread.
        if matches!(converted, AccessibilityEvent::LiveRegion(_))
            && page.is_some()
            && event.region.is_some()
        {
            let _ = pages.send(PageRequest::Refresh(window));
        }
        deliver_one(event, converted, page, sender, pages, window);
    }
}

/// Captures the foreground page off the event thread, for refreshes after live region
/// changes: on a big page a capture takes long, and focus and caret events must keep
/// flowing meanwhile. Requests that arrive during a capture become one more capture.
/// How long live regions must be quiet before the page is captured again.
const REFRESH_QUIET: std::time::Duration = std::time::Duration::from_millis(700);
/// The longest a refresh waits for quiet: a reply streamed for a minute still refreshes.
const REFRESH_MAX_DELAY: std::time::Duration = std::time::Duration::from_secs(3);

/// Waits until no refresh request has come for `quiet`, or `max` has passed since the first:
/// a streamed chat reply changes its live region many times a second, and each change used
/// to start a capture of the whole page. Announcements do not wait for it; they compare
/// with the region's last text.
///
/// A request of another kind ends the wait, and the strongest of those queued is returned, to
/// be served in the refresh's place: a focus the buffer lacks, or the full capture after a
/// quick one, waited out a stream (up to 3 s) and was then dropped (responsiveness review,
/// 2026-10-19). Any of them reads the page as a refresh would. `Err` when the requests'
/// sender is gone.
fn settle(
    requests: &PageRequests,
    mut job: QueuedPage,
    quiet: Duration,
    max: Duration,
) -> Result<QueuedPage, ()> {
    let first = Instant::now();
    loop {
        let left = max.saturating_sub(first.elapsed());
        if left.is_zero() {
            return Ok(job);
        }
        match requests.recv_timeout(quiet.min(left)) {
            Ok(newer) => {
                job = newer;
                if !matches!(job.request, PageRequest::Refresh(_)) {
                    return Ok(job);
                }
            }
            Err(RecvTimeoutError::Timeout) => return Ok(job),
            Err(RecvTimeoutError::Disconnected) => return Err(()),
        }
    }
}

impl PageRequest {
    fn window(self) -> ForegroundWindow {
        match self {
            Self::Refresh(w)
            | Self::Refine(w)
            | Self::Changes(w)
            | Self::Focus(w)
            | Self::Load(w) => w,
        }
    }

    /// Which of two requests serves the other: a focus's capture (quick, then full) serves
    /// every other, the changes at once a refresh and a refinement, a refinement (a full
    /// capture) a refresh.
    fn strength(&self) -> u8 {
        match self {
            PageRequest::Refresh(_) => 0,
            PageRequest::Refine(_) => 1,
            PageRequest::Changes(_) => 2,
            PageRequest::Focus(_) | PageRequest::Load(_) => 3,
        }
    }
}

fn start_page_worker(
    sender: EventSink,
) -> Result<(Arc<PageRequests>, std::thread::JoinHandle<()>), RuntimeError> {
    let tx = Arc::new(PageRequests {
        document: sender.document_epoch(),
        ..PageRequests::default()
    });
    let rx = tx.clone();
    let watch = sender.watch_worker("Windows page capture deadline", Duration::from_secs(30));
    let thread = std::thread::Builder::new()
        .name("okur-page-refresh".to_owned())
        .spawn(move || {
            let _apartment = match crate::com::Mta::enter() {
                Ok(apartment) => apartment,
                Err(error) => {
                    tracing::error!(%error, "page worker COM initialization failed");
                    sender.fault("Windows page worker COM");
                    return;
                }
            };
            loop {
                let mut job = match rx.recv_timeout(Duration::from_secs(1)) {
                    Ok(job) => job,
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => break,
                };
                if matches!(job.request, PageRequest::Refresh(_)) {
                    match settle(&rx, job, REFRESH_QUIET, REFRESH_MAX_DELAY) {
                        Ok(newer) => job = newer,
                        Err(()) => break,
                    }
                }
                let _work = watch.as_ref().map(|watch| watch.begin());
                let mut request = job.request;
                let current = || {
                    !sender.is_closed()
                        && rx.is_current(job)
                        && ForegroundWindow::now() == job.request.window()
                };
                if !current() {
                    continue;
                }
                if let PageRequest::Load(window) = request {
                    let started = std::time::Instant::now();
                    while current() && page_loading(window) && started.elapsed() < LOAD_MAX {
                        std::thread::sleep(std::time::Duration::from_millis(100));
                    }
                    tracing::debug!(
                        ms = started.elapsed().as_millis(),
                        "page waited for while it loaded"
                    );
                    // Read as a focus's: quickly first, then in full.
                    request = PageRequest::Focus(window);
                }
                let (PageRequest::Refresh(window)
                | PageRequest::Refine(window)
                | PageRequest::Focus(window)
                | PageRequest::Changes(window)
                | PageRequest::Load(window)) = request;
                // Each request in a panic guard: a dead page worker would leave pages unread
                // for the session (performance review 2026-10-24, 5).
                let served = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if !current() {
                        tracing::debug!(
                            ?request,
                            "page request skipped: its window left the front"
                        );
                        return;
                    }
                    // After changes, only the changed parts when they are known; a whole-page read
                    // covers every change noted so far. A focus the buffer lacks is in a part that
                    // changed (WhatsApp's options button, shown with its message's focus): reading
                    // that part takes tens of milliseconds, the whole chat 2 s.
                    let changed = take_changed_parts(&rx.changed, window, job.epoch);
                    if matches!(
                        request,
                        PageRequest::Refresh(_) | PageRequest::Changes(_) | PageRequest::Focus(_)
                    ) {
                        if let Some(objects) = changed {
                            if read_changed_parts(window, &objects, &sender, current, job.epoch) {
                                return;
                            }
                        }
                    }
                    if !current() {
                        return;
                    }
                    let started = std::time::Instant::now();
                    if matches!(request, PageRequest::Focus(_)) {
                        // A new request may be for a different foreground window.
                        // Do not discard it on the assumption this capture serves it.
                        match crate::actions::capture_window_page_quick(window.hwnd()) {
                            Ok(root) => {
                                if !current() {
                                    tracing::debug!(
                                        "discarding quick page capture after foreground changed"
                                    );
                                    return;
                                }
                                let title = root.name.clone().unwrap_or_default();
                                let ms = started.elapsed().as_millis();
                                tracing::debug!(%title, ms, "page read again for the focus");
                                if !super::document_metrics::publish(
                                    &sender,
                                    title,
                                    root,
                                    job.epoch,
                                    "worker-quick",
                                ) {
                                    return;
                                }
                            }
                            Err(e) => {
                                tracing::debug!("quick page capture for the focus failed: {e}")
                            }
                        }
                    }
                    if !current() {
                        return;
                    }
                    match crate::actions::capture_window_page(window.hwnd(), current) {
                        Ok(mut root) => {
                            if !current() {
                                tracing::debug!(
                                    "discarding full page capture after foreground changed"
                                );
                                return;
                            }
                            let title = root.name.clone().unwrap_or_default();
                            let ms = started.elapsed().as_millis();
                            match request {
                                PageRequest::Refresh(_) | PageRequest::Changes(_) => {
                                    root.attributes.insert(
                                        okur_core::aom::REFRESH_ONLY_ATTR.to_owned(),
                                        "true".to_owned(),
                                    );
                                    tracing::debug!(%title, ms, "page refreshed")
                                }
                                PageRequest::Refine(_)
                                | PageRequest::Focus(_)
                                | PageRequest::Load(_) => {
                                    tracing::debug!(%title, ms, "page refined")
                                }
                            }
                            let _ = super::document_metrics::publish(
                                &sender,
                                title,
                                root,
                                job.epoch,
                                "worker-full",
                            );
                        }
                        Err(e) => tracing::warn!("page refresh failed: {e}"),
                    }
                }));
                if served.is_err() {
                    sender.fault("Windows page capture panic");
                    return;
                }
            }
        })
        .map_err(|e| RuntimeError::EventSource(e.to_string()))?;
    Ok((tx, thread))
}

fn deliver_one(
    event: &TraceEvent,
    mut converted: AccessibilityEvent,
    page: &mut Option<PageIdentity>,
    sender: &EventSink,
    pages: &PageRequests,
    window: ForegroundWindow,
) {
    if let AccessibilityEvent::Focus(focus) | AccessibilityEvent::Change { control: focus, .. } =
        &mut converted
    {
        // Bind the focus or change to its actual top-level window, not a later
        // foreground read. Only stamp a window confirmed in front.
        if event_root(event) == Some(window) && ForegroundWindow::now() == window {
            focus.platform.window_id = Some(window.0.to_string());
        }
    }
    let mut focus_scope = None;
    match &converted {
        AccessibilityEvent::Focus(focus) => {
            tracing::debug!(
                role = ?focus.role,
                name = ?focus.name,
                in_document = focus.in_document,
                class = ?focus.platform.window_class,
                container = ?focus.container_role.as_ref().zip(focus.container_name.as_ref()),
                groups = ?focus.groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
                "focus event"
            );
            if focus.in_document {
                if event_root(event) != Some(window) || ForegroundWindow::now() != window {
                    tracing::debug!("stale document focus dropped before page capture");
                    return;
                }
                let Some(original_scope) = load_page_if_new(event, page, sender, pages, window)
                else {
                    return;
                };
                // Use the scope actually observed by the capture, never
                // reacquire a newer same-window epoch after blocking.
                if sender.is_closed()
                    || ForegroundWindow::now() != window
                    || pages.current_scope(window) != Some(original_scope)
                {
                    tracing::debug!("stale document focus dropped after page capture");
                    return;
                }
                focus_scope = Some(original_scope);
            }
        }
        // The mouse moves many times a second: its moves stay out of the debug log.
        AccessibilityEvent::MouseMoved { .. } => {}
        // By its kind: formatted whole, a text context held a document's whole text, and the
        // log of a measured run grew with it (second review, 2026-11-03).
        AccessibilityEvent::TextContext(context) => tracing::debug!(
            chars = context.text.chars().count(),
            caret = context.caret,
            "event: text context"
        ),
        other => tracing::debug!(kind = okur_runtime::logging::event_kind(other), "event"),
    }
    let _ = sender.send_scoped(converted, focus_scope);
}

/// Loads a page new to the buffer. Events wait while it is captured, so it is read quickly
/// through UIA first, and the page worker captures it in full through IA2 right after
/// (GitHub's repository page: 3 s through IA2, 160 ms through UIA). The engine takes the full
/// capture as the same page again, keeping the virtual cursor's place.
fn load_page_if_new(
    event: &TraceEvent,
    page: &mut Option<PageIdentity>,
    sender: &EventSink,
    pages: &PageRequests,
    window: ForegroundWindow,
) -> Option<u64> {
    let document = event
        .focus_chain
        .iter()
        .find(|n| n.control_type == UIA_DOCUMENT);
    // Keep the event's original window and native document identity. The
    // legacy address/title fallback cannot detect same-root revisions.
    if ForegroundWindow::now() != window || event_root(event) != Some(window) {
        return None;
    }
    let key = document.map(|d| PageIdentity {
        window,
        address_or_title: match d.value.as_deref().filter(|url| !url.is_empty()) {
            Some(url) => url.to_owned(),
            None => d.name.clone().unwrap_or_default(),
        },
        runtime_id: d.runtime_id.clone(),
    });
    if let (Some(previous), Some(observation)) = (page.as_mut(), key.as_ref()) {
        if previous.same_page(observation) {
            if let Some(observation) = key {
                previous.learn_identity(observation);
            }
            return pages.current_scope(window);
        }
    } else if page.is_none() && key.is_none() {
        return pages.current_scope(window);
    }
    *page = key;
    let scope = pages.invalidate(window);
    // Changed object IDs from another document must not be spliced into this one.
    if let Ok(mut parts) = pages.changed.lock() {
        *parts = ChangedParts::default();
    }
    let title = document.and_then(|d| d.name.clone()).unwrap_or_default();
    // Chromium gives a new page the focus before the page has loaded (GitHub's repository
    // page: 6 lines read of its 596, "Page has 1 Region, 1 heading and 2 links", old-pc,
    // 2026-11-02); the page worker reads it once it has.
    let loading = page_loading(window);
    if ForegroundWindow::now() != window
        || pages.current_scope(window) != Some(scope)
        || sender.is_closed()
    {
        return None;
    }
    tracing::debug!(%title, loading, "new page focused");
    if loading {
        tracing::debug!(%title, "page still loading: the page worker reads it once loaded");
        return pages
            .send_original(PageRequest::Load(window), scope)
            .then_some(scope);
    }
    let started = std::time::Instant::now();
    match crate::actions::capture_window_page_quick(window.hwnd()) {
        Ok(root) => {
            if ForegroundWindow::now() != window
                || !pages.is_current(QueuedPage {
                    request: PageRequest::Focus(window),
                    epoch: scope,
                })
                || !pages.document.accepts(Some(scope))
            {
                return None;
            }
            let ms = started.elapsed().as_millis();
            tracing::debug!(%title, ms, "page loaded");
            if super::document_metrics::publish(sender, title, root, scope, "focus-quick") {
                let _ = pages.send_original(PageRequest::Refine(window), scope);
            }
        }
        // The page in full through IA2 takes seconds on a big page (3 s on GitHub's): the page
        // worker reads it, and this thread goes on with the focus and the events behind it,
        // which a read here held up (performance review, 2026-10-20, P4). The page then comes
        // after its focus, as a refresh does.
        Err(e) => {
            tracing::debug!("quick page capture failed ({e}); the page worker reads it");
            let _ = pages.send_original(PageRequest::Refine(window), scope);
        }
    }
    (!sender.is_closed()
        && pages.current_scope(window) == Some(scope)
        && ForegroundWindow::now() == window)
        .then_some(scope)
}

#[cfg(test)]
mod tests {
    use super::*;
    const WINDOW: ForegroundWindow = ForegroundWindow(1);

    fn identity(window: ForegroundWindow, runtime_id: Option<Vec<i32>>) -> PageIdentity {
        PageIdentity {
            window,
            address_or_title: "same synthetic document".to_owned(),
            runtime_id,
        }
    }

    #[test]
    fn same_address_different_native_document_is_not_the_same_page() {
        let first = identity(WINDOW, Some(vec![42, 1]));
        let replacement = identity(WINDOW, Some(vec![42, 2]));
        assert!(!first.same_page(&replacement));
        assert!(first.same_page(&identity(WINDOW, Some(vec![42, 1]))));
        assert!(!first.same_page(&identity(ForegroundWindow(2), Some(vec![42, 1]))));
    }

    #[test]
    fn missing_runtime_id_does_not_erase_observed_identity() {
        let mut page = identity(WINDOW, None);
        let observed = identity(WINDOW, Some(vec![42, 1]));
        assert!(page.same_page(&observed));
        page.learn_identity(observed);
        let missing = identity(WINDOW, None);
        assert!(page.same_page(&missing));
        page.learn_identity(missing);
        assert_eq!(page.runtime_id, Some(vec![42, 1]));
        assert!(!page.same_page(&identity(WINDOW, Some(vec![42, 2]))));
    }

    #[test]
    fn retired_page_owner_cannot_advance_document_epoch() {
        let requests = PageRequests::default();
        assert!(requests.send(PageRequest::Focus(WINDOW)));
        let active = requests.document.current();
        requests.close();
        let original = requests.document.current();
        assert_ne!(active, original);
        requests.observe_window(ForegroundWindow(2));
        requests.invalidate(ForegroundWindow(3));
        assert_eq!(requests.document.current(), original);
        assert!(!requests.send(PageRequest::Focus(ForegroundWindow(4))));
    }

    #[test]
    fn unfinished_native_worker_is_retained_after_deadline() {
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let mut worker = Some(std::thread::spawn(move || {
            let _ = rx.recv();
        }));
        assert_eq!(
            finish_worker(&mut worker, Instant::now()),
            WorkerFinish::Pending
        );
        assert!(worker.is_some());
        drop(tx);
        assert_eq!(
            finish_worker(&mut worker, Instant::now() + Duration::from_secs(2)),
            WorkerFinish::Drained
        );
        assert!(worker.is_none());
    }

    #[test]
    fn failed_owner_cleanup_is_not_erased_on_second_stop() {
        let pages = Arc::new(PageRequests::default());
        let mut listener = WindowsAccessibilityEventListener::new();
        listener.pages = Some(pages.clone());
        // Deliberately simulate a failed cleanup report without introducing
        // a panicking source path (the workspace's panic gate is strict).
        pages.cleanup_failed.store(true, Ordering::Release);
        listener.thread = Some(std::thread::spawn(|| {}));
        assert!(listener.stop().is_err());
        assert!(pages.cleanup_failed.load(Ordering::Acquire));
        assert!(listener.thread.is_none());
        assert!(listener.stop().is_err());
        assert!(listener.pages.is_some());
        assert!(!listener.is_active());
    }

    #[test]
    fn retired_same_window_capture_cannot_enqueue_refinement() {
        let requests = PageRequests::default();
        let old = requests.invalidate(WINDOW);
        let new = requests.invalidate(WINDOW);
        assert_ne!(old, new);
        assert!(!requests.send_original(PageRequest::Refine(WINDOW), old));
        assert!(requests.send_original(PageRequest::Refine(WINDOW), new));
        assert_eq!(
            requests.recv_timeout(Duration::ZERO),
            Ok(QueuedPage {
                request: PageRequest::Refine(WINDOW),
                epoch: new
            })
        );
        requests.close();
        assert!(!requests.document.accepts(Some(new)));
        assert!(!requests.send_original(PageRequest::Refine(WINDOW), new));
    }

    #[test]
    fn stale_worker_cannot_take_new_document_changes() {
        let changed = Mutex::new(ChangedParts {
            window: Some(WINDOW),
            epoch: 2,
            objects: vec![7],
            whole_page: false,
        });
        assert_eq!(take_changed_parts(&changed, WINDOW, 1), None);
        assert_eq!(take_changed_parts(&changed, WINDOW, 2), Some(vec![7]));
    }

    #[test]
    fn a_burst_of_refresh_requests_settles_into_one() {
        let requests = PageRequests::default();
        for _ in 0..10_000 {
            assert!(requests.send(PageRequest::Refresh(WINDOW)));
        }
        let first = requests.recv_timeout(Duration::ZERO);
        assert!(first.is_ok());
        let Ok(first) = first else {
            return;
        };
        let started = Instant::now();
        assert_eq!(
            settle(
                &requests,
                first,
                Duration::from_millis(20),
                Duration::from_secs(2)
            ),
            Ok(first)
        );
        assert_eq!(
            requests.recv_timeout(Duration::ZERO),
            Err(RecvTimeoutError::Timeout)
        );
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn another_request_ends_the_wait_and_is_served() {
        let requests = PageRequests::default();
        assert!(requests.send(PageRequest::Refresh(WINDOW)));
        let first = requests.recv_timeout(Duration::ZERO);
        assert!(first.is_ok());
        let Ok(first) = first else {
            return;
        };
        for req in [
            PageRequest::Refine(WINDOW),
            PageRequest::Focus(WINDOW),
            PageRequest::Refresh(WINDOW),
        ] {
            assert!(requests.send(req));
        }
        let served = settle(
            &requests,
            first,
            Duration::from_secs(1),
            Duration::from_secs(3),
        );
        assert!(matches!(
            served,
            Ok(QueuedPage {
                request: PageRequest::Focus(_),
                ..
            })
        ));
        assert_eq!(
            requests.recv_timeout(Duration::ZERO),
            Err(RecvTimeoutError::Timeout)
        );
    }

    #[test]
    fn a_closed_request_channel_ends_the_wait() {
        let requests = PageRequests::default();
        assert!(requests.send(PageRequest::Refresh(WINDOW)));
        let first = requests.recv_timeout(Duration::ZERO);
        assert!(first.is_ok());
        let Ok(first) = first else {
            return;
        };
        requests.close();
        assert_eq!(
            settle(
                &requests,
                first,
                Duration::from_millis(20),
                Duration::from_secs(2)
            ),
            Err(())
        );
        assert!(!requests.send(PageRequest::Focus(WINDOW)));
    }

    #[test]
    fn new_window_and_same_window_document_invalidate_inflight_work() {
        let requests = PageRequests::default();
        assert!(requests.send(PageRequest::Focus(WINDOW)));
        let first = requests.recv_timeout(Duration::ZERO);
        assert!(first.is_ok());
        let Ok(first) = first else {
            return;
        };
        assert!(requests.is_current(first));
        let other = ForegroundWindow(2);
        assert!(requests.send(PageRequest::Refresh(other)));
        assert!(!requests.is_current(first));
        let next = requests.recv_timeout(Duration::ZERO);
        assert!(
            matches!(next, Ok(QueuedPage { request: PageRequest::Refresh(w), .. }) if w == other)
        );
        let Ok(next) = next else {
            return;
        };
        requests.invalidate(other);
        assert!(!requests.is_current(next));
        assert_eq!(
            requests.recv_timeout(Duration::ZERO),
            Err(RecvTimeoutError::Timeout)
        );
    }
}
