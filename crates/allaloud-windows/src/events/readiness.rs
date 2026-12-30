//! Two-phase, native-independent event-listener admission.
//! A thread launch is not registration, and registration is not activation.
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

const STARTING: u8 = 0;
const ACTIVE: u8 = 1;
const STOPPED: u8 = 2;
const FAULTED: u8 = 3;

pub(crate) struct Gate(AtomicU8);

impl Gate {
    pub(crate) const fn starting() -> Self {
        Self(AtomicU8::new(STARTING))
    }

    pub(crate) const fn recording() -> Self {
        Self(AtomicU8::new(ACTIVE))
    }

    fn commit(&self) -> bool {
        self.0
            .compare_exchange(STARTING, ACTIVE, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    pub(crate) fn active(&self) -> bool {
        self.0.load(Ordering::Acquire) == ACTIVE
    }

    pub(crate) fn stopped(&self) -> bool {
        self.0.load(Ordering::Acquire) >= STOPPED
    }

    pub(crate) fn stop(&self) {
        self.0.fetch_max(STOPPED, Ordering::AcqRel);
    }

    pub(crate) fn faulted(&self) -> bool {
        self.0.load(Ordering::Acquire) == FAULTED
    }

    pub(crate) fn retirement_fault(&self) {
        self.0.store(FAULTED, Ordering::Release);
    }
}

// Native WinEvent/UIA callback queues are process-global. No second live
// listener (or its page worker) may claim them until the old owners retire.
const OWNER_FREE: u8 = 0;
const OWNER_HELD: u8 = 1;
const OWNER_FAULT: u8 = 2;
struct OwnerSlot(AtomicU8);
impl OwnerSlot {
    const fn new() -> Self {
        Self(AtomicU8::new(OWNER_FREE))
    }
    fn claim(&self) -> bool {
        self.0
            .compare_exchange(OWNER_FREE, OWNER_HELD, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
    fn release(&self) {
        let _ =
            self.0
                .compare_exchange(OWNER_HELD, OWNER_FREE, Ordering::AcqRel, Ordering::Acquire);
    }
    fn fault(&self) {
        self.0.store(OWNER_FAULT, Ordering::Release);
    }
}
static OWNERSHIP: OwnerSlot = OwnerSlot::new();

/// Retire admission even when a native worker unwinds unexpectedly.
pub(crate) struct StopOnDrop(pub(crate) Arc<Gate>);
impl Drop for StopOnDrop {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.retirement_fault();
            Owner::retirement_fault();
        } else {
            self.0.stop();
        }
    }
}

pub(crate) struct Owner;

impl Owner {
    pub(crate) fn claim() -> Option<Arc<Self>> {
        OWNERSHIP.claim().then(|| Arc::new(Self))
    }

    /// Uncertain native unregistration never grants a fresh owner in this
    /// process. Stale callbacks remain gated; restoration requires restart.
    pub(crate) fn retirement_fault() {
        OWNERSHIP.fault();
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        OWNERSHIP.release();
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Registrations {
    pub win_events: bool,
    pub uia_focus: bool,
    pub uia_selection: bool,
    pub uia_live_region: bool,
    pub uia_window_opened: bool,
    pub uia_notification: bool,
}

impl Registrations {
    fn validate(self) -> Result<(), &'static str> {
        for (registered, reason) in [
            (self.win_events, "winevent-registration"),
            (self.uia_focus, "uia-focus-registration"),
            (self.uia_selection, "uia-selection-registration"),
            (self.uia_live_region, "uia-live-region-registration"),
            (self.uia_window_opened, "uia-window-opened-registration"),
            (self.uia_notification, "uia-notification-registration"),
        ] {
            if !registered {
                return Err(reason);
            }
        }
        Ok(())
    }
}

pub(crate) struct Caller {
    gate: Arc<Gate>,
    report: mpsc::Receiver<Result<(), &'static str>>,
    commit: mpsc::SyncSender<()>,
}

pub(crate) struct Worker {
    gate: Arc<Gate>,
    report: mpsc::SyncSender<Result<(), &'static str>>,
    commit: mpsc::Receiver<()>,
}

pub(crate) fn handshake(gate: Arc<Gate>) -> (Caller, Worker) {
    let (report_tx, report_rx) = mpsc::sync_channel(1);
    let (commit_tx, commit_rx) = mpsc::sync_channel(1);
    (
        Caller {
            gate: Arc::clone(&gate),
            report: report_rx,
            commit: commit_tx,
        },
        Worker {
            gate,
            report: report_tx,
            commit: commit_rx,
        },
    )
}

impl Caller {
    /// No native callback may acquire content before all registrations
    /// succeed and the caller commits. Timeout or refusal is irreversible.
    pub(crate) fn await_ready(self, timeout: Duration) -> Result<(), &'static str> {
        use mpsc::RecvTimeoutError;
        let result = match self.report.recv_timeout(timeout) {
            Ok(Err(reason)) => Err(reason),
            Ok(Ok(())) if !self.gate.commit() => Err("registration-cancelled"),
            Ok(Ok(())) if self.commit.send(()).is_err() => Err("registration-worker-lost"),
            Ok(Ok(())) => Ok(()),
            Err(RecvTimeoutError::Timeout) => Err("registration-timeout"),
            Err(RecvTimeoutError::Disconnected) => Err("registration-worker-lost"),
        };
        if result.is_err() {
            self.gate.stop();
        }
        result
    }
}

impl Worker {
    pub(crate) fn failed(self, reason: &'static str) {
        self.gate.stop();
        let _ = self.report.send(Err(reason));
    }

    pub(crate) fn registered(self, report: Registrations, timeout: Duration) -> bool {
        if let Err(reason) = report.validate() {
            self.failed(reason);
            return false;
        }
        if self.gate.stopped()
            || self.report.send(Ok(())).is_err()
            || self.commit.recv_timeout(timeout).is_err()
            || !self.gate.active()
        {
            self.gate.stop();
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHORT: Duration = Duration::from_millis(10);
    const WAIT: Duration = Duration::from_secs(2);

    fn complete() -> Registrations {
        Registrations {
            win_events: true,
            uia_focus: true,
            uia_selection: true,
            uia_live_region: true,
            uia_window_opened: true,
            uia_notification: true,
        }
    }

    #[test]
    fn every_missing_registration_is_explicit_and_never_admitted() {
        let full = complete();
        for (report, reason) in [
            (
                Registrations {
                    win_events: false,
                    ..full
                },
                "winevent-registration",
            ),
            (
                Registrations {
                    uia_focus: false,
                    ..full
                },
                "uia-focus-registration",
            ),
            (
                Registrations {
                    uia_selection: false,
                    ..full
                },
                "uia-selection-registration",
            ),
            (
                Registrations {
                    uia_live_region: false,
                    ..full
                },
                "uia-live-region-registration",
            ),
            (
                Registrations {
                    uia_window_opened: false,
                    ..full
                },
                "uia-window-opened-registration",
            ),
            (
                Registrations {
                    uia_notification: false,
                    ..full
                },
                "uia-notification-registration",
            ),
        ] {
            let gate = Arc::new(Gate::starting());
            let (caller, worker) = handshake(Arc::clone(&gate));
            assert!(!worker.registered(report, WAIT));
            assert_eq!(caller.await_ready(WAIT), Err(reason));
            assert!(!gate.active());
            assert!(gate.stopped());
        }
    }

    #[test]
    fn registered_worker_only_captures_after_caller_commit() {
        let gate = Arc::new(Gate::starting());
        let (caller, worker) = handshake(Arc::clone(&gate));
        let native_gate = Arc::clone(&gate);
        let (progress, registered) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            assert!(!native_gate.active());
            let _ = progress.send(());
            worker.registered(complete(), WAIT)
        });
        assert_eq!(registered.recv_timeout(WAIT), Ok(()));
        assert!(!gate.active());
        assert_eq!(caller.await_ready(WAIT), Ok(()));
        assert!(thread.join().is_ok_and(|granted| granted));
        assert!(gate.active());
        gate.stop();
        assert!(!gate.active());
        assert!(gate.stopped());
    }

    #[test]
    fn timeout_and_late_native_registration_cannot_activate() {
        let gate = Arc::new(Gate::starting());
        let (caller, worker) = handshake(Arc::clone(&gate));
        assert_eq!(caller.await_ready(SHORT), Err("registration-timeout"));
        assert!(!worker.registered(complete(), WAIT));
        assert!(gate.stopped());
        assert!(!gate.active());
    }

    #[test]
    fn missing_worker_and_cancelled_owner_are_fail_closed() {
        let gate = Arc::new(Gate::starting());
        let (caller, worker) = handshake(Arc::clone(&gate));
        drop(worker);
        assert_eq!(caller.await_ready(WAIT), Err("registration-worker-lost"));
        assert!(gate.stopped());

        let gate = Arc::new(Gate::starting());
        let (caller, worker) = handshake(Arc::clone(&gate));
        gate.stop();
        assert!(!worker.registered(complete(), WAIT));
        assert!(caller.await_ready(WAIT).is_err());
        assert!(!gate.active());
    }

    #[test]
    fn recording_gate_and_worker_drop_are_explicit() {
        let gate = Arc::new(Gate::recording());
        assert!(gate.active());
        drop(StopOnDrop(Arc::clone(&gate)));
        assert!(!gate.active());
        assert!(gate.stopped());
    }

    #[test]
    fn uncertain_native_retirement_requires_restart() {
        let gate = Gate::recording();
        gate.retirement_fault();
        gate.stop();
        assert!(gate.faulted());
        assert!(!gate.active());
        assert!(gate.stopped());
        let owner = OwnerSlot::new();
        assert!(owner.claim());
        owner.fault();
        owner.release();
        assert!(!owner.claim());
    }

    #[test]
    fn live_owner_claim_survives_dropped_controller_until_worker_retires() {
        let owner = Owner::claim();
        assert!(owner.is_some());
        let worker = owner.clone();
        drop(owner);
        assert!(Owner::claim().is_none());
        drop(worker);
        assert!(Owner::claim().is_some());
    }
}
