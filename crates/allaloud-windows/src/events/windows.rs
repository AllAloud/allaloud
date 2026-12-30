//! Windows accessibility events for the live screen reader.
//!
//! Events come from the WinEvent capture that `allaloud-lab trace` records
//! ([`crate::event_capture::run_live`]). They are converted by the converter parity replay uses
//! ([`EventConverter`]), so the live screen reader consumes
//! the event stream the harness records, replays and verifies against JAWS.

use super::readiness::{self, Gate, Owner, StopOnDrop};
use crate::event_capture::run_live;
use allaloud_core::AccessibilityEvent;
use allaloud_runtime::{EventSink, EventSource, RuntimeError};
use allaloud_windows_model::event_trace::{EventConverter, TraceEvent};
use std::sync::Arc;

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
    /// Retire the worker even while its other senders remain alive.
    Stop,
}

/// The longest a new page is waited for while it loads: a page whose last pictures or
/// scripts never finish is read as it is then.
const LOAD_MAX: std::time::Duration = std::time::Duration::from_secs(5);

/// Whether the page in `window` is still loading (Chromium's document busy).
fn page_loading(window: ForegroundWindow) -> bool {
    let hwnd = windows::Win32::Foundation::HWND(window.0 as *mut core::ffi::c_void);
    crate::ia2_bridge::chromium_document_busy(hwnd).unwrap_or(false)
}

/// The objects of the page in front whose children changed since its last capture
/// (`EVENT_OBJECT_REORDER`), so that only those parts are read again.
#[derive(Debug, Default)]
struct ChangedParts {
    objects: Vec<i32>,
    /// More parts changed than are worth reading one by one: the whole page is read.
    whole_page: bool,
}

/// The changes the hook has passed on since the last capture.
static CHANGED_PARTS: std::sync::Mutex<ChangedParts> = std::sync::Mutex::new(ChangedParts {
    objects: Vec::new(),
    whole_page: false,
});

/// The most changed parts read one by one; past it the whole page is read.
const MAX_CHANGED_PARTS: usize = 8;

/// Notes a change the hook passed on. Chromium reorders the parent of every object shown or
/// hidden, and raises IA2's text events on the block whose text changed in place, so these
/// name each changed part; shows and hides alone add nothing to read (old-pc, 2026-10-18).
fn note_page_change(change: crate::event_capture::PageChange) {
    use crate::event_capture::{IA2_EVENT_TEXT_INSERTED, IA2_EVENT_TEXT_REMOVED};
    const EVENT_OBJECT_REORDER: u32 = 0x8004;
    if !matches!(
        change.event,
        EVENT_OBJECT_REORDER | IA2_EVENT_TEXT_INSERTED | IA2_EVENT_TEXT_REMOVED
    ) {
        return;
    }
    if let Ok(mut parts) = CHANGED_PARTS.lock() {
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
fn take_changed_parts() -> Option<Vec<i32>> {
    let parts = CHANGED_PARTS
        .lock()
        .ok()
        .map(|mut parts| std::mem::take(&mut *parts))?;
    (!parts.whole_page && !parts.objects.is_empty()).then_some(parts.objects)
}

/// Reads the changed parts of the page in `window` again, through IA2, and sends them together
/// as [`AccessibilityEvent::PagePartsLoaded`], spliced with one rebuild. False when one cannot be read: the caller reads the
/// whole page.
fn read_changed_parts(
    window: ForegroundWindow,
    objects: &[i32],
    sender: &EventSink,
    gate: &Gate,
) -> bool {
    use windows::Win32::Foundation::HWND;
    let started = std::time::Instant::now();
    let top = HWND(window.0 as *mut core::ffi::c_void);
    let mut parts = Vec::with_capacity(objects.len());
    for &object in objects {
        if !gate.active() {
            return false;
        }
        match crate::ia2_bridge::capture_chromium_object(top, object) {
            Ok(node) => parts.push(allaloud_windows_model::ia2_snapshot::ia2_to_aom(&node)),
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
    if !gate.active() {
        return false;
    }
    let _ = sender.send(AccessibilityEvent::PagePartsLoaded(parts));
    true
}

/// The running listener's page worker, for the engine's page requests.
type PageSender = std::sync::mpsc::Sender<PageRequest>;
static PAGE_REQUESTS: std::sync::Mutex<Option<(PageSender, Arc<Gate>)>> =
    std::sync::Mutex::new(None);

/// Asks the page worker for a capture of the window in front now. False when no listener
/// runs.
fn request_page(request: fn(ForegroundWindow) -> PageRequest) -> bool {
    PAGE_REQUESTS
        .lock()
        .ok()
        .and_then(|pages| {
            pages.as_ref().map(|(tx, gate)| {
                gate.active() && tx.send(request(ForegroundWindow::now())).is_ok()
            })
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
    fn now() -> Self {
        use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
        // SAFETY: plain Win32 call with no preconditions.
        Self(unsafe { GetForegroundWindow() }.0 as isize)
    }
}

const START_WAIT: std::time::Duration = std::time::Duration::from_secs(5);
const STOP_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

pub struct WindowsAccessibilityEventListener {
    gate: Option<Arc<Gate>>,
    owner: Option<Arc<Owner>>,
    thread: Option<std::thread::JoinHandle<()>>,
    page_sender: Option<PageSender>,
    page_thread: Option<std::thread::JoinHandle<()>>,
}

impl WindowsAccessibilityEventListener {
    pub fn new() -> Self {
        Self {
            gate: None,
            owner: None,
            thread: None,
            page_sender: None,
            page_thread: None,
        }
    }

    fn stop_on_error(&mut self, error: RuntimeError) -> Result<(), RuntimeError> {
        if let Err(stop_error) = self.stop() {
            tracing::warn!(%stop_error, "native event startup teardown incomplete");
        }
        Err(error)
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
        if self.owner.is_some() {
            self.stop()?;
        }
        let owner = Owner::claim().ok_or_else(|| {
            RuntimeError::EventSource(
                "native accessibility event owner unavailable (held or restart required)".into(),
            )
        })?;
        let gate = Arc::new(Gate::starting());
        self.owner = Some(Arc::clone(&owner));
        self.gate = Some(Arc::clone(&gate));

        let (pages, page_thread, page_ready) =
            match start_page_worker(sender.clone(), Arc::clone(&gate), Arc::clone(&owner)) {
                Ok(worker) => worker,
                Err(error) => return self.stop_on_error(error),
            };
        self.page_sender = Some(pages.clone());
        self.page_thread = Some(page_thread);
        let page_result = match page_ready.recv_timeout(START_WAIT) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(reason)) => Err(reason),
            Err(_) => Err("page-worker-readiness-timeout-or-loss"),
        };
        if let Err(reason) = page_result {
            return self.stop_on_error(RuntimeError::EventSource(reason.into()));
        }

        // Request routes remain disabled until the native registration commit.
        let published = if let Ok(mut requests) = PAGE_REQUESTS.lock() {
            *requests = Some((pages.clone(), Arc::clone(&gate)));
            true
        } else {
            false
        };
        if !published {
            return self.stop_on_error(RuntimeError::EventSource(
                "page worker route unavailable".into(),
            ));
        }

        let (ready, native_ready) = readiness::handshake(Arc::clone(&gate));
        let native_gate = Arc::clone(&gate);
        let thread = std::thread::Builder::new()
            .name("allaloud-winevents".to_owned())
            .spawn(move || {
                // Keep the global native owner until this thread really exits.
                let _owner = owner;
                let _retire = StopOnDrop(Arc::clone(&native_gate));
                let mut page: Option<String> = None;
                let mut converter = EventConverter::default();
                let changes = sender.clone();
                let change_gate = Arc::clone(&native_gate);
                let page_changed = move |change: crate::event_capture::PageChange| {
                    if !change_gate.active() {
                        return;
                    }
                    note_page_change(change);
                    if change.notify {
                        let _ = changes.send(AccessibilityEvent::PageChanged);
                    }
                };
                let event_gate = Arc::clone(&native_gate);
                let sink = move |event: TraceEvent| {
                    if event_gate.active() {
                        deliver(
                            &event,
                            &mut converter,
                            &mut page,
                            &sender,
                            &pages,
                            &event_gate,
                        )
                    }
                };
                let count = run_live(
                    Box::new(sink),
                    Box::new(page_changed),
                    native_gate,
                    native_ready,
                );
                tracing::debug!(count, "WinEvent listener stopped");
            });
        let thread = match thread {
            Ok(thread) => thread,
            Err(e) => return self.stop_on_error(RuntimeError::EventSource(e.to_string())),
        };
        self.thread = Some(thread);
        if let Err(reason) = ready.await_ready(START_WAIT) {
            return self.stop_on_error(RuntimeError::EventSource(reason.into()));
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<(), RuntimeError> {
        if self.owner.is_none() {
            return Ok(());
        }
        if let Some(gate) = &self.gate {
            gate.stop();
        }
        if let Ok(mut requests) = PAGE_REQUESTS.lock() {
            requests.take();
        }
        if let Some(pages) = self.page_sender.take() {
            let _ = pages.send(PageRequest::Stop);
        }

        // Do not detach a still-live worker and mint another owner. The
        // object and both worker threads each hold the claim until retirement.
        let deadline = std::time::Instant::now() + STOP_WAIT;
        while self
            .thread
            .as_ref()
            .is_some_and(|thread| !thread.is_finished())
            || self
                .page_thread
                .as_ref()
                .is_some_and(|thread| !thread.is_finished())
        {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                return Err(RuntimeError::EventSource(
                    "native event owner teardown incomplete".into(),
                ));
            }
            std::thread::sleep(remaining.min(std::time::Duration::from_millis(10)));
        }
        let event_joined = self
            .thread
            .take()
            .is_none_or(|thread| thread.join().is_ok());
        let page_joined = self
            .page_thread
            .take()
            .is_none_or(|thread| thread.join().is_ok());
        if let Ok(mut parts) = CHANGED_PARTS.lock() {
            *parts = ChangedParts::default();
        }
        let registration_retired = self.gate.as_ref().is_none_or(|gate| !gate.faulted());
        self.gate.take();
        self.owner.take();
        if !registration_retired {
            return Err(RuntimeError::EventSource(
                "native event unregistration failed; restart required".into(),
            ));
        }
        if !(event_joined && page_joined) {
            return Err(RuntimeError::EventSource(
                "native event owner panicked".into(),
            ));
        }
        Ok(())
    }

    fn is_active(&self) -> bool {
        self.gate.as_ref().is_some_and(|gate| gate.active())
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
    page: &mut Option<String>,
    sender: &EventSink,
    pages: &std::sync::mpsc::Sender<PageRequest>,
    gate: &Gate,
) {
    if !gate.active() {
        return;
    }
    let events = converter.convert(event);
    if events.is_empty() && allaloud_windows_model::event_trace::is_focus(event) {
        tracing::debug!(class = ?event.window_class, "focus event without a usable focus chain");
    }
    for converted in events {
        if !gate.active() {
            break;
        }
        // The page after a live region change is captured off this thread.
        if matches!(converted, AccessibilityEvent::LiveRegion(_)) {
            let _ = pages.send(PageRequest::Refresh(ForegroundWindow::now()));
        }
        deliver_one(event, converted, page, sender, pages, gate);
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
    requests: &std::sync::mpsc::Receiver<PageRequest>,
    quiet: std::time::Duration,
    max: std::time::Duration,
) -> Result<Option<PageRequest>, ()> {
    use std::sync::mpsc::RecvTimeoutError;
    let first = std::time::Instant::now();
    loop {
        let left = max.saturating_sub(first.elapsed());
        if left.is_zero() {
            return Ok(None);
        }
        match requests.recv_timeout(quiet.min(left)) {
            Ok(PageRequest::Refresh(_)) => {}
            Ok(other) => {
                let strongest = requests
                    .try_iter()
                    .chain(std::iter::once(other))
                    .max_by_key(PageRequest::strength);
                return Ok(strongest);
            }
            Err(RecvTimeoutError::Timeout) => return Ok(None),
            Err(RecvTimeoutError::Disconnected) => return Err(()),
        }
    }
}

impl PageRequest {
    /// Which of two requests serves the other: a focus's capture (quick, then full) serves
    /// every other, the changes at once a refresh and a refinement, a refinement (a full
    /// capture) a refresh.
    fn strength(&self) -> u8 {
        match self {
            PageRequest::Refresh(_) => 0,
            PageRequest::Refine(_) => 1,
            PageRequest::Changes(_) => 2,
            PageRequest::Focus(_) | PageRequest::Load(_) => 3,
            PageRequest::Stop => 4,
        }
    }
}

type PageWorker = (
    PageSender,
    std::thread::JoinHandle<()>,
    std::sync::mpsc::Receiver<Result<(), &'static str>>,
);

fn start_page_worker(
    sender: EventSink,
    gate: Arc<Gate>,
    owner: Arc<Owner>,
) -> Result<PageWorker, RuntimeError> {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    let (tx, rx) = std::sync::mpsc::channel::<PageRequest>();
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
    let thread = std::thread::Builder::new()
        .name("allaloud-page-refresh".to_owned())
        .spawn(move || {
            let _owner = owner;
            let _retire = StopOnDrop(Arc::clone(&gate));
            // SAFETY: fresh owner thread, no reserved pointer.
            if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
                let _ = ready_tx.send(Err("page-worker-com-initialization"));
                return;
            }
            struct Apartment;
            impl Drop for Apartment {
                fn drop(&mut self) {
                    // SAFETY: balance successful initialization on this thread.
                    unsafe { CoUninitialize() };
                }
            }
            let _apartment = Apartment;
            if ready_tx.send(Ok(())).is_err() {
                return;
            }
            while !gate.stopped() {
                let Ok(mut request) = rx.recv() else {
                    break;
                };
                if gate.stopped() || request == PageRequest::Stop {
                    break;
                }
                if !gate.active() {
                    continue;
                }
                if matches!(request, PageRequest::Refresh(_)) {
                    match settle(&rx, REFRESH_QUIET, REFRESH_MAX_DELAY) {
                        Ok(Some(other)) => request = other,
                        Ok(None) => {}
                        Err(()) => break,
                    }
                }
                if gate.stopped() || request == PageRequest::Stop {
                    break;
                }
                if let PageRequest::Load(window) = request {
                    let started = std::time::Instant::now();
                    while gate.active() && page_loading(window) && started.elapsed() < LOAD_MAX {
                        std::thread::sleep(std::time::Duration::from_millis(100));
                    }
                    tracing::debug!(
                        ms = started.elapsed().as_millis(),
                        "page waited for while it loaded"
                    );
                    request = PageRequest::Focus(window);
                }
                if !gate.active() {
                    break;
                }
                let window = match request {
                    PageRequest::Refresh(window)
                    | PageRequest::Refine(window)
                    | PageRequest::Focus(window)
                    | PageRequest::Changes(window)
                    | PageRequest::Load(window) => window,
                    PageRequest::Stop => break,
                };
                // Each request in a panic guard: a dead page worker would leave pages unread
                // for the session (performance review 2026-10-24, 5).
                let served = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if !gate.active() || ForegroundWindow::now() != window {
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
                    let changed = take_changed_parts();
                    if matches!(
                        request,
                        PageRequest::Refresh(_) | PageRequest::Changes(_) | PageRequest::Focus(_)
                    ) {
                        if let Some(objects) = changed {
                            if gate.active() && read_changed_parts(window, &objects, &sender, &gate)
                            {
                                return;
                            }
                        }
                    }
                    if !gate.active() {
                        return;
                    }
                    let started = std::time::Instant::now();
                    if matches!(request, PageRequest::Focus(_)) {
                        // The full capture below serves every request queued meanwhile.
                        rx.try_iter().for_each(drop);
                        match crate::actions::capture_foreground_page_quick() {
                            Ok(root) => {
                                let title = root.name.clone().unwrap_or_default();
                                let ms = started.elapsed().as_millis();
                                tracing::debug!(ms, "page read again for the focus");
                                if gate.active() {
                                    let _ = sender
                                        .send(AccessibilityEvent::DocumentLoaded { title, root });
                                }
                            }
                            Err(e) => {
                                tracing::debug!("quick page capture for the focus failed: {e}")
                            }
                        }
                    }
                    if !gate.active() {
                        return;
                    }
                    match crate::actions::capture_foreground_page() {
                        Ok(root) => {
                            let title = root.name.clone().unwrap_or_default();
                            let ms = started.elapsed().as_millis();
                            match request {
                                PageRequest::Refresh(_) | PageRequest::Changes(_) => {
                                    tracing::debug!(ms, "page refreshed")
                                }
                                PageRequest::Refine(_)
                                | PageRequest::Focus(_)
                                | PageRequest::Load(_) => {
                                    tracing::debug!(ms, "page refined")
                                }
                                PageRequest::Stop => return,
                            }
                            if gate.active() {
                                let _ =
                                    sender.send(AccessibilityEvent::DocumentLoaded { title, root });
                            }
                        }
                        Err(e) => tracing::warn!("page refresh failed: {e}"),
                    }
                }));
                if served.is_err() {
                    tracing::error!(?request, "a page read panicked; the next goes on");
                }
            }
        })
        .map_err(|e| RuntimeError::EventSource(e.to_string()))?;
    Ok((tx, thread, ready_rx))
}

fn deliver_one(
    event: &TraceEvent,
    converted: AccessibilityEvent,
    page: &mut Option<String>,
    sender: &EventSink,
    pages: &std::sync::mpsc::Sender<PageRequest>,
    gate: &Gate,
) {
    if !gate.active() {
        return;
    }
    match &converted {
        AccessibilityEvent::Focus(focus) => {
            tracing::debug!(
                role = ?std::mem::discriminant(&focus.role),
                in_document = focus.in_document,
                groups = focus.groups.len(),
                "focus event"
            );
            if focus.in_document {
                load_page_if_new(event, page, sender, pages, gate);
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
        other => tracing::debug!(kind = allaloud_runtime::logging::event_kind(other), "event"),
    }
    if gate.active() {
        let _ = sender.send(converted);
    }
}

/// Loads a page new to the buffer. Events wait while it is captured, so it is read quickly
/// through UIA first, and the page worker captures it in full through IA2 right after
/// (GitHub's repository page: 3 s through IA2, 160 ms through UIA). The engine takes the full
/// capture as the same page again, keeping the virtual cursor's place.
fn load_page_if_new(
    event: &TraceEvent,
    page: &mut Option<String>,
    sender: &EventSink,
    pages: &std::sync::mpsc::Sender<PageRequest>,
    gate: &Gate,
) {
    if !gate.active() {
        return;
    }
    let document = event
        .focus_chain
        .iter()
        .find(|n| n.control_type == UIA_DOCUMENT);
    // A page is known by its address (its title can change on it: WhatsApp's counts unread
    // chats), by its title when it has none.
    let key = document.map(|d| match d.value.as_deref().filter(|url| !url.is_empty()) {
        Some(url) => url.to_owned(),
        None => d.name.clone().unwrap_or_default(),
    });
    if key == *page {
        return;
    }
    *page = key;
    let title = document.and_then(|d| d.name.clone()).unwrap_or_default();
    // Chromium gives a new page the focus before the page has loaded (GitHub's repository
    // page: 6 lines read of its 596, "Page has 1 Region, 1 heading and 2 links", old-pc,
    // 2026-11-02); the page worker reads it once it has.
    let window = ForegroundWindow::now();
    let loading = page_loading(window);
    if !gate.active() {
        return;
    }
    tracing::debug!(loading, "new page focused");
    if loading {
        tracing::debug!("page still loading: the page worker reads it once loaded");
        let _ = pages.send(PageRequest::Load(window));
        return;
    }
    let started = std::time::Instant::now();
    match crate::actions::capture_foreground_page_quick() {
        Ok(root) => {
            let ms = started.elapsed().as_millis();
            tracing::debug!(ms, "page loaded");
            if gate.active() {
                let _ = sender.send(AccessibilityEvent::DocumentLoaded { title, root });
                let _ = pages.send(PageRequest::Refine(ForegroundWindow::now()));
            }
        }
        // The page in full through IA2 takes seconds on a big page (3 s on GitHub's): the page
        // worker reads it, and this thread goes on with the focus and the events behind it,
        // which a read here held up (performance review, 2026-10-20, P4). The page then comes
        // after its focus, as a refresh does.
        Err(e) => {
            tracing::debug!("quick page capture failed ({e}); the page worker reads it");
            if gate.active() {
                let _ = pages.send(PageRequest::Refine(ForegroundWindow::now()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{settle, ForegroundWindow, PageRequest};
    use std::time::{Duration, Instant};

    const WINDOW: ForegroundWindow = ForegroundWindow(1);

    #[test]
    fn a_burst_of_refresh_requests_settles_into_one() {
        let (tx, rx) = std::sync::mpsc::channel();
        for _ in 0..5 {
            let _ = tx.send(PageRequest::Refresh(WINDOW));
        }
        let started = Instant::now();
        assert_eq!(
            settle(&rx, Duration::from_millis(20), Duration::from_secs(2)),
            Ok(None)
        );
        // The burst was taken, and the wait ended on quiet, long before the limit.
        assert!(rx.try_recv().is_err());
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    /// A focus or a refinement asked for while refreshes settle ends the wait and is served
    /// in their place, the strongest first; none is lost.
    #[test]
    fn another_request_ends_the_wait_and_is_served() {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = tx.send(PageRequest::Refresh(WINDOW));
        let _ = tx.send(PageRequest::Refine(WINDOW));
        let _ = tx.send(PageRequest::Focus(WINDOW));
        let _ = tx.send(PageRequest::Refresh(WINDOW));
        let started = Instant::now();
        let served = settle(&rx, Duration::from_secs(1), Duration::from_secs(3));
        assert!(
            matches!(served, Ok(Some(PageRequest::Focus(_)))),
            "{served:?}"
        );
        assert!(started.elapsed() < Duration::from_millis(500));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_closed_request_channel_ends_the_wait() {
        let (tx, rx) = std::sync::mpsc::channel::<PageRequest>();
        drop(tx);
        assert_eq!(
            settle(&rx, Duration::from_millis(20), Duration::from_secs(2)),
            Err(())
        );
    }
}
