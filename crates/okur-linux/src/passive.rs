//! Structural AT-SPI acquisition for the shared passive migration.
//!
//! The inherited desktop subscription's pre-snapshot filter sees the native
//! sender/path before any Name, Value or Text property acquisition. Returning
//! false unconditionally prevents the legacy snapshot and event conversion.
//! Observations here are hints, never C1 identity, sensitivity or authority.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use okur_runtime::command_admission::CommandAdmission;
use okur_runtime::events::{EventSink, LiveInvalidation};
use okur_runtime::RuntimeError;
use xa11y_core::{EventKind, RecvStatus, StateFlag};
use xa11y_linux::LinuxProvider;

const MAX_ADDRESS_BYTES: usize = 1024;
const START_GRACE: Duration = Duration::from_secs(5);
const STOP_GRACE: Duration = Duration::from_millis(300);
const POLL: Duration = Duration::from_millis(25);

struct FocusHint {
    sequence: u64,
    bus: String,
    path: String,
}

fn focus_boundary(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::FocusChanged
            | EventKind::WindowActivated
            | EventKind::WindowDeactivated
            | EventKind::WindowClosed
            | EventKind::StateChanged {
                flag: StateFlag::Focused,
                value: false
            }
            | EventKind::StateChanged {
                flag: StateFlag::Editable,
                ..
            }
            | EventKind::StructureChanged
            | EventKind::DocumentLoaded
    )
}

fn capture(
    admission: &CommandAdmission,
    sequence: &AtomicU64,
    tx: &SyncSender<FocusHint>,
    kind: &EventKind,
    bus: &str,
    path: &str,
) -> bool {
    if focus_boundary(kind) {
        // Content-free revocation precedes the bounded observation mailbox.
        admission.disarm();
        let Ok(old) = sequence.try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
            old.checked_add(1)
        }) else {
            admission.emergency_stop();
            return false;
        };
        // Only unique bus names are eligible even for the independent state
        // probe. A path/name does not by itself establish object incarnation.
        if *kind == EventKind::FocusChanged
            && bus.starts_with(':')
            && path.starts_with('/')
            && bus.len() <= MAX_ADDRESS_BYTES
            && path.len() <= MAX_ADDRESS_BYTES
        {
            let _ = tx.try_send(FocusHint {
                sequence: old + 1,
                bus: bus.to_owned(),
                path: path.to_owned(),
            });
        }
    }
    // Never request the inherited snapshot, which can read protected values.
    false
}

/// The actual native acquisition loop owns its provider and subscription.
/// No semantic commands, legacy events, private text or output are submitted.
pub(crate) struct PassiveAtspi {
    stop: Arc<AtomicBool>,
    ready: Arc<AtomicBool>,
    started: Instant,
    admission: CommandAdmission,
    thread: Option<JoinHandle<()>>,
}

impl PassiveAtspi {
    pub(crate) fn start(
        sink: EventSink,
        admission: CommandAdmission,
    ) -> Result<Self, RuntimeError> {
        admission.disarm();
        let stop = Arc::new(AtomicBool::new(false));
        let ready = Arc::new(AtomicBool::new(false));
        let thread = {
            let stop = Arc::clone(&stop);
            let ready = Arc::clone(&ready);
            let admission = admission.clone();
            thread::Builder::new()
                .name("okur-linux-passive-atspi".into())
                .spawn(move || {
                    let result = run(&sink, &admission, &stop, &ready);
                    ready.store(false, Ordering::Release);
                    if result.is_err() && !stop.load(Ordering::Acquire) {
                        sink.invalidate_live(LiveInvalidation::ProviderRetired);
                    }
                })
                .map_err(|_| {
                    RuntimeError::EventSource("Cannot start passive AT-SPI owner".into())
                })?
        };
        Ok(Self {
            stop,
            ready,
            started: Instant::now(),
            admission,
            thread: Some(thread),
        })
    }

    fn is_running(&self) -> bool {
        self.thread
            .as_ref()
            .is_some_and(|thread| !thread.is_finished())
    }

    /// The host health check may tolerate bounded startup, not a permanently
    /// blocked bus connection. Readiness alone grants no native authority.
    pub(crate) fn is_active(&self) -> bool {
        self.is_running() && (self.is_ready() || self.started.elapsed() < START_GRACE)
    }

    fn is_ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }

    /// No native input has been acquired. Never block shutdown indefinitely
    /// waiting on foreign provider/registry calls or replace an old owner.
    pub(crate) fn stop(&mut self) -> Result<(), RuntimeError> {
        self.admission.disarm();
        self.stop.store(true, Ordering::Release);
        let started = Instant::now();
        while self.is_running() && started.elapsed() < STOP_GRACE {
            thread::sleep(POLL);
        }
        if self.is_running() {
            return Err(RuntimeError::EventSource(
                "Passive AT-SPI owner has not retired; do not replace it before retirement".into(),
            ));
        }
        if let Some(thread) = self.thread.take() {
            thread
                .join()
                .map_err(|_| RuntimeError::EventSource("Passive AT-SPI owner panicked".into()))?;
        }
        Ok(())
    }
}

fn run(
    sink: &EventSink,
    admission: &CommandAdmission,
    stop: &Arc<AtomicBool>,
    ready: &AtomicBool,
) -> Result<(), ()> {
    let provider = LinuxProvider::new().map_err(|_| ())?;
    if stop.load(Ordering::Acquire) || sink.is_closed() {
        return Ok(());
    }
    let sequence = Arc::new(AtomicU64::new(0));
    let (tx, rx) = sync_channel(1);
    let subscription = {
        let admission = admission.clone();
        let sequence = Arc::clone(&sequence);
        let stop = Arc::clone(stop);
        provider
            .subscribe_desktop_kinds(Box::new(move |kind, bus, path| {
                if stop.load(Ordering::Acquire) {
                    return false;
                }
                capture(&admission, &sequence, &tx, kind, bus, path)
            }))
            .map_err(|_| ())?
    };
    if stop.load(Ordering::Acquire) || sink.is_closed() {
        return Ok(());
    }
    ready.store(true, Ordering::Release);
    while !stop.load(Ordering::Acquire) && !sink.is_closed() {
        // The subscription does not emit content; this wait also observes
        // its underlying connection ending, independently of mailbox traffic.
        match subscription.recv_status(POLL) {
            RecvStatus::Timeout => {}
            RecvStatus::Disconnected | RecvStatus::Event(_) => {
                // Revoke before foreign subscription cleanup, which can block.
                admission.disarm();
                sink.invalidate_live(LiveInvalidation::ProviderRetired);
                ready.store(false, Ordering::Release);
                return Ok(());
            }
        }
        if stop.load(Ordering::Acquire) || sink.is_closed() {
            break;
        }
        if let Ok(hint) = rx.try_recv() {
            if sequence.load(Ordering::Acquire) != hint.sequence {
                continue;
            }
            // Actual GetState, not the signal's claimed focus. This is only
            // diagnostic native acquisition: separate bus connections and
            // missing lifetime/role/privacy evidence prohibit C1 publication.
            let state = provider.atspi_state_bits(&hint.bus, &hint.path);
            if !stop.load(Ordering::Acquire)
                && !sink.is_closed()
                && sequence.load(Ordering::Acquire) == hint.sequence
            {
                tracing::trace!(
                    state_read = state.is_ok(),
                    focused = state.is_ok_and(|bits| bits & (1 << 12) != 0 && bits & (1 << 6) == 0),
                    "passive AT-SPI structural probe"
                );
            }
        }
    }
    ready.store(false, Ordering::Release);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use okur_core::settings::KeyboardSettings;
    use okur_runtime::command_profile::CommandProfile;

    #[test]
    #[ignore = "requires an explicitly isolated dbus-run-session"]
    fn native_passive_subscription_lifecycle() -> Result<(), Box<dyn std::error::Error>> {
        if std::env::var("ALLALOUD_ISOLATED_ATSPI_TEST").as_deref() != Ok("1") {
            return Err("isolated AT-SPI test not explicitly enabled".into());
        }
        let (event_tx, _event_rx) = tokio::sync::mpsc::unbounded_channel();
        let sink = EventSink::new(event_tx);
        let profile =
            CommandProfile::inherited(1, KeyboardSettings::default()).map_err(|_| "profile")?;
        let admission = CommandAdmission::new(sink.clone(), profile).map_err(|_| "admission")?;
        let mut passive = PassiveAtspi::start(sink, admission.clone())?;
        let started = Instant::now();
        while passive.is_active()
            && !passive.is_ready()
            && started.elapsed() < Duration::from_secs(5)
        {
            thread::sleep(POLL);
        }
        let ready = passive.is_ready();
        passive.stop()?;
        assert!(ready, "native subscription did not become ready");
        assert!(!passive.is_active());
        assert_eq!(admission.accounting().committed, 0);
        Ok(())
    }

    #[test]
    fn filter_never_requests_snapshot_even_when_mailbox_is_full() -> Result<(), &'static str> {
        let (event_tx, _event_rx) = tokio::sync::mpsc::unbounded_channel();
        let sink = EventSink::new(event_tx);
        let profile =
            CommandProfile::inherited(1, KeyboardSettings::default()).map_err(|_| "profile")?;
        let admission = CommandAdmission::new(sink, profile).map_err(|_| "admission")?;
        let sequence = AtomicU64::new(0);
        let (tx, rx) = sync_channel(1);
        for path in ["/fixture/a", "/fixture/b"] {
            assert!(!capture(
                &admission,
                &sequence,
                &tx,
                &EventKind::FocusChanged,
                ":1.8",
                path
            ));
        }
        let old = rx.try_recv().map_err(|_| "missing hint")?;
        assert_eq!(old.sequence, 1);
        assert_eq!(sequence.load(Ordering::Acquire), 2);
        assert!(!capture(
            &admission,
            &sequence,
            &tx,
            &EventKind::TextChanged,
            ":1.8",
            "/fixture/private"
        ));
        assert!(rx.try_recv().is_err());
        assert!(!capture(
            &admission,
            &sequence,
            &tx,
            &EventKind::FocusChanged,
            "well.known",
            "/fixture/a"
        ));
        assert!(rx.try_recv().is_err());
        assert_eq!(admission.accounting().committed, 0);
        Ok(())
    }
}
