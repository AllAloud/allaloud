//! AX focus, controlled text and state events; one owner, no AX calls on the keyboard hook.
use crate::actions::CaretRequest;
use okur_core::event::{AccessibilityEvent, TextContext};
use okur_runtime::events::LiveInvalidation;
use okur_runtime::host::{ExitReason, ExitSender};
use okur_runtime::{EventSink, EventSource, RuntimeError};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc::Receiver,
    Arc, Mutex,
};
use std::thread::JoinHandle;
use std::time::Duration;
use xa11y_macos::ReaderSession;

pub struct MacEvents {
    active: Arc<AtomicBool>,
    fresh: Arc<AtomicBool>,
    epoch: Arc<AtomicU64>,
    requests: Arc<Mutex<Receiver<CaretRequest>>>,
    text_pilot: bool,
    window: Arc<crate::window::WindowRequests>,
    worker: Option<JoinHandle<()>>,
    exit: ExitSender,
}

impl MacEvents {
    pub fn new(
        exit: ExitSender,
        fresh: Arc<AtomicBool>,
        epoch: Arc<AtomicU64>,
        requests: Receiver<CaretRequest>,
        text_pilot: bool,
        window: Arc<crate::window::WindowRequests>,
    ) -> Self {
        Self {
            active: Arc::new(AtomicBool::new(false)),
            fresh,
            epoch,
            requests: Arc::new(Mutex::new(requests)),
            text_pilot,
            window,
            worker: None,
            exit,
        }
    }
}

impl EventSource for MacEvents {
    fn start(&mut self, sink: EventSink) -> Result<(), RuntimeError> {
        self.stop()?;
        self.active = Arc::new(AtomicBool::new(true));
        let active = Arc::clone(&self.active);
        let fresh = Arc::clone(&self.fresh);
        let epoch = Arc::clone(&self.epoch);
        let requests = Arc::clone(&self.requests);
        let text_pilot = self.text_pilot;
        let window = Arc::clone(&self.window);
        let exit = self.exit.clone();
        let (ready, result) = std::sync::mpsc::sync_channel(1);
        self.worker = Some(std::thread::spawn(move || {
            let Ok(mut session) = ReaderSession::new() else {
                active.store(false, Ordering::Release);
                let _ = ready.send(false);
                exit.send(ExitReason::Interrupted);
                return;
            };
            let _ = ready.send(true);
            let mut last = None;
            let mut last_text: Option<TextContext> = None;
            let mut pending: Option<CaretRequest> = None;
            let mut next_epoch = 0u64;
            // The compatibility path stays passive. Stop and shared host
            // retirement must also gate every native content acquisition.
            let owner_live = || active.load(Ordering::Acquire) && !sink.is_closed();
            let content_allowed = || {
                owner_live()
                    && xa11y_macos::reader_accessibility_trusted()
                    && !crate::secure_input_active()
            };
            while owner_live() {
                fresh.store(false, Ordering::Release);
                if !xa11y_macos::reader_accessibility_trusted() {
                    sink.invalidate_live(LiveInvalidation::PermissionLost);
                    break;
                }
                // Fail closed on content acquisition, never on application keys.
                // Secure input may become active before the next AX notification.
                if crate::secure_input_active() {
                    sink.invalidate_live(LiveInvalidation::ProtectedFocus);
                    break;
                }
                if let Ok(rx) = requests.lock() {
                    for request in rx.try_iter().take(8) {
                        pending = Some(request);
                    }
                }
                if let Some(sample) = session.snapshot_guarded(content_allowed) {
                    if !owner_live() {
                        break;
                    }
                    if sample.password || crate::secure_input_active() {
                        sink.invalidate_live(LiveInvalidation::ProtectedFocus);
                        break;
                    }
                    let mut focus = crate::model::focus(
                        &sample.element,
                        sample.application_pid,
                        sample.application_name,
                        sample.window_title,
                        sample.window_generation,
                        sample.password,
                    );
                    let generation = sample.focus_generation;
                    let window_generation = sample.window_generation;
                    // Only AXTextArea is supported by this bounded pilot. Avoid
                    // extra identity and text IPC on buttons, menus and fields.
                    let attempted_text = text_pilot
                        && !sample.password
                        && sample.element.role == xa11y_core::Role::TextArea
                        && crate::lab_text_allowed(sample.application_pid);
                    let text = if attempted_text {
                        session
                            .read_text_guarded(generation, crate::text::MAX_TEXT_UNITS, || {
                                content_allowed()
                                    && crate::lab_text_allowed(sample.application_pid)
                                    && owner_live()
                            })
                            .and_then(|raw| {
                                crate::text::context_with_line(
                                    raw.text, raw.start, raw.length, raw.line,
                                )
                            })
                    } else {
                        None
                    };
                    if !owner_live() {
                        break;
                    }
                    let text = text.filter(|_| {
                        content_allowed() && crate::lab_text_allowed(sample.application_pid)
                    });
                    // Text sampling may span several native IPC calls. Recheck
                    // foreground before publishing the sample, not just before
                    // the original focus acquisition.
                    if !xa11y_macos::reader_accessibility_trusted() {
                        sink.invalidate_live(LiveInvalidation::PermissionLost);
                        break;
                    }
                    if crate::secure_input_active() {
                        sink.invalidate_live(LiveInvalidation::ProtectedFocus);
                        break;
                    }
                    if session.focused_pid() != Some(sample.application_pid)
                        || (attempted_text
                            && !session.focus_is_current(generation, window_generation))
                    {
                        window.publish(0);
                        last = None;
                        last_text = None;
                        pending = None;
                        epoch.store(0, Ordering::Release);
                        session.wait(Duration::from_millis(20));
                        continue;
                    }
                    if !content_allowed() {
                        break;
                    }
                    if let Ok(rx) = requests.lock() {
                        for request in rx.try_iter().take(8) {
                            pending = Some(request);
                        }
                    }
                    // Focus identity and text availability, not document edits, determine a new focus event.
                    let old_epoch = epoch.load(Ordering::Acquire);
                    let mut text_epoch = if text.is_some() { old_epoch } else { 0 };
                    focus.multi_line = text.is_some();
                    let current = (generation, focus.clone());
                    let changed =
                        last.as_ref() != Some(&current) || (text.is_some() != (old_epoch != 0));
                    if changed && text.is_some() {
                        let Some(next) = next_epoch.checked_add(1) else {
                            break;
                        };
                        next_epoch = next;
                        text_epoch = next_epoch;
                    }
                    if changed {
                        epoch.store(0, Ordering::Release);
                        pending = None;
                        focus.text = text.clone();
                        if !content_allowed() || !sink.send(AccessibilityEvent::Focus(focus)) {
                            break;
                        }
                        last = Some(current);
                        last_text = text;
                    } else if let Some(request) = pending.as_ref() {
                        if request.epoch != text_epoch || text_epoch == 0 {
                            pending = None;
                        } else if let Some(ref text) = text {
                            // Wait briefly for the native app to handle the passed-through key.
                            let age = request.requested.elapsed();
                            if age >= Duration::from_millis(25)
                                && (request.before.as_ref() != Some(text)
                                    || age >= Duration::from_millis(250))
                            {
                                if !content_allowed()
                                    || !sink.send(AccessibilityEvent::TextContext(text.clone()))
                                {
                                    break;
                                }
                                last_text = Some(text.clone());
                                pending = None;
                            }
                        }
                    } else if text != last_text {
                        if let Some(ref text) = text {
                            if !content_allowed()
                                || !sink.send(AccessibilityEvent::FieldText(text.clone()))
                            {
                                break;
                            }
                        }
                        last_text = text;
                    }
                    if !content_allowed() {
                        break;
                    }
                    epoch.store(text_epoch, Ordering::Release);
                    window.publish(if sample.password || crate::secure_input_active() {
                        0
                    } else {
                        window_generation
                    });
                    if content_allowed() && window.take(window_generation) {
                        if let Some(elements) =
                            session.read_window_guarded(window_generation, content_allowed)
                        {
                            if !content_allowed()
                                || !sink.send(AccessibilityEvent::WindowControls(
                                    crate::window::controls(&elements),
                                ))
                            {
                                break;
                            }
                        }
                    }
                    if !content_allowed() {
                        break;
                    }
                    fresh.store(true, Ordering::Release);
                } else {
                    if !owner_live() {
                        break;
                    }
                    if !xa11y_macos::reader_accessibility_trusted() {
                        sink.invalidate_live(LiveInvalidation::PermissionLost);
                        break;
                    }
                    if crate::secure_input_active() {
                        sink.invalidate_live(LiveInvalidation::ProtectedFocus);
                        break;
                    }
                    window.publish(0);
                    last = None;
                    last_text = None;
                    pending = None;
                    epoch.store(0, Ordering::Release);
                }
                if owner_live() {
                    session.wait(Duration::from_millis(if text_pilot { 80 } else { 180 }));
                }
            }
            window.publish(0);
            fresh.store(false, Ordering::Release);
            epoch.store(0, Ordering::Release);
            if active.swap(false, Ordering::AcqRel) && !sink.is_closed() {
                // An unexpected privacy/permission or worker loss must
                // retire shared state, not report healthy completion.
                sink.invalidate_live(if !xa11y_macos::reader_accessibility_trusted() {
                    LiveInvalidation::PermissionLost
                } else if crate::secure_input_active() {
                    LiveInvalidation::ProtectedFocus
                } else {
                    LiveInvalidation::CriticalWorkerFailure
                });
                exit.send(ExitReason::RuntimeFault);
            }
        }));
        if result.recv_timeout(Duration::from_secs(2)) != Ok(true) {
            self.stop()?;
            self.exit.send(ExitReason::Interrupted);
            return Err(RuntimeError::EventSource(
                "AX reader initialization failed".into(),
            ));
        }
        Ok(())
    }
    fn stop(&mut self) -> Result<(), RuntimeError> {
        self.window.publish(0);
        self.active.store(false, Ordering::Release);
        self.fresh.store(false, Ordering::Release);
        self.epoch.store(0, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let deadline = std::time::Instant::now() + Duration::from_millis(400);
            while !worker.is_finished() && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            if worker.is_finished() {
                if worker.join().is_err() {
                    return Err(RuntimeError::EventSource("AX worker panicked".into()));
                }
            } else {
                // Retain the old owner; start() must not create a replacement lane.
                self.worker = Some(worker);
                return Err(RuntimeError::EventSource(
                    "AX worker still completing a bounded provider request".into(),
                ));
            }
        }
        Ok(())
    }
    fn is_active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
}

impl Drop for MacEvents {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
