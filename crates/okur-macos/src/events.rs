//! AX focus and state events; one owner, no AX calls on the keyboard hook.
use okur_core::event::AccessibilityEvent;
use okur_runtime::host::{ExitReason, ExitSender};
use okur_runtime::{EventSink, EventSource, RuntimeError};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::thread::JoinHandle;
use std::time::Duration;
use xa11y_macos::ReaderSession;

pub struct MacEvents {
    active: Arc<AtomicBool>,
    fresh: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    exit: ExitSender,
}

impl MacEvents {
    pub fn new(exit: ExitSender, fresh: Arc<AtomicBool>) -> Self {
        Self {
            active: Arc::new(AtomicBool::new(false)),
            fresh,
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
            while active.load(Ordering::Acquire) && !sink.is_closed() {
                if !xa11y_macos::reader_accessibility_trusted() {
                    break;
                }
                // Do not allow cached-focus read commands while AX is querying an unknown
                // provider. A failed sample invalidates the cached command target.
                fresh.store(false, Ordering::Release);
                if let Some(sample) = session.snapshot() {
                    let focus = crate::model::focus(
                        &sample.element,
                        sample.application_pid,
                        sample.application_name,
                        sample.window_title,
                        sample.window_generation,
                        sample.password,
                    );
                    let current = (sample.focus_generation, focus);
                    if last.as_ref() != Some(&current) {
                        if !active.load(Ordering::Acquire)
                            || !sink.send(AccessibilityEvent::Focus(current.1.clone()))
                        {
                            break;
                        }
                        last = Some(current);
                    }
                    if active.load(Ordering::Acquire) {
                        fresh.store(true, Ordering::Release);
                    }
                } else {
                    last = None;
                }
                session.wait(Duration::from_millis(180));
            }
            fresh.store(false, Ordering::Release);
            if active.swap(false, Ordering::AcqRel) && !sink.is_closed() {
                exit.send(ExitReason::Interrupted);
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
        self.active.store(false, Ordering::Release);
        self.fresh.store(false, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            // Never wait indefinitely on a remote provider. The worker owns its own AX objects.
            let deadline = std::time::Instant::now() + Duration::from_millis(400);
            while !worker.is_finished() && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            if worker.is_finished() {
                let _ = worker.join();
            } else {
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
