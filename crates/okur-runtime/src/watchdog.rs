//! Monotonic work deadlines. No provider call or engine lock is needed to inspect
//! a worker. Idle workers are not considered stalled.
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

struct WorkState {
    boundary: &'static str,
    limit: Duration,
    since: Mutex<Option<Instant>>,
}

#[derive(Clone, Default)]
pub(crate) struct Registry(Arc<Mutex<Vec<Weak<WorkState>>>>);

impl Registry {
    pub(crate) fn register(&self, boundary: &'static str, limit: Duration) -> Option<WorkerWatch> {
        let state = Arc::new(WorkState {
            boundary,
            limit,
            since: Mutex::new(None),
        });
        let mut workers = self.0.lock().ok()?;
        workers.retain(|worker| worker.strong_count() != 0);
        if workers.len() >= 64 {
            return None;
        }
        workers.push(Arc::downgrade(&state));
        Some(WorkerWatch(state))
    }

    pub(crate) fn expired(&self) -> Option<&'static str> {
        let mut workers = self.0.lock().ok()?;
        workers.retain(|worker| worker.strong_count() != 0);
        workers.iter().filter_map(Weak::upgrade).find_map(|worker| {
            worker
                .since
                .try_lock()
                .ok()
                .filter(|since| since.is_some_and(|start| start.elapsed() >= worker.limit))
                .map(|_| worker.boundary)
        })
    }
}

/// Register once per worker/lane, and scope busy periods with a guard.
/// Do not nest guards on a single watch.
pub struct WorkerWatch(Arc<WorkState>);

impl WorkerWatch {
    pub fn begin(&self) -> WorkGuard<'_> {
        if let Ok(mut since) = self.0.since.lock() {
            *since = Some(Instant::now());
        }
        WorkGuard(self)
    }
}

pub struct WorkGuard<'a>(&'a WorkerWatch);

impl Drop for WorkGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut since) = self.0 .0.since.lock() {
            *since = None;
        }
    }
}

/// Separate OS thread, so a blocked async executor cannot prevent fault signaling.
pub(crate) struct Supervisor {
    stop: std::sync::mpsc::SyncSender<()>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Supervisor {
    pub(crate) fn start(
        mut inspect: impl FnMut() -> bool + Send + 'static,
    ) -> std::io::Result<Self> {
        let (stop, stopped) = std::sync::mpsc::sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("okur-watchdog".into())
            .spawn(move || loop {
                if !inspect() {
                    break;
                }
                match stopped.recv_timeout(Duration::from_millis(100)) {
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    _ => break,
                }
            })?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        let _ = self.stop.try_send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_and_completed_work_do_not_expire() {
        let registry = Registry::default();
        let watch = registry.register("fixture", Duration::ZERO);
        assert!(watch.is_some());
        let Some(watch) = watch else {
            return;
        };
        assert_eq!(registry.expired(), None);
        {
            let _work = watch.begin();
            assert_eq!(registry.expired(), Some("fixture"));
        }
        assert_eq!(registry.expired(), None);
        drop(watch);
        assert_eq!(registry.expired(), None);
    }

    #[test]
    fn independent_supervisor_observes_busy_worker() {
        let registry = Registry::default();
        let watch = registry.register("blocked provider", Duration::ZERO);
        assert!(watch.is_some());
        let Some(watch) = watch else {
            return;
        };
        let _work = watch.begin();
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let supervisor = Supervisor::start(move || {
            if let Some(boundary) = registry.expired() {
                let _ = tx.try_send(boundary);
                return false;
            }
            true
        });
        assert!(supervisor.is_ok());
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)),
            Ok("blocked provider")
        );
    }
}
