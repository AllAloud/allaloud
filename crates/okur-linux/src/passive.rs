//! Content-free native AT-SPI lifetime observation.
//! Raw event boundaries revoke independently of legacy payload normalization.
//! Observations are not C1 identity, sensitivity or positive authority.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
#[cfg(test)]
use std::sync::Mutex;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use okur_runtime::command_admission::CommandAdmission;
use okur_runtime::events::{EventSink, LiveInvalidation};
use okur_runtime::RuntimeError;
use xa11y_core::RecvStatus;
#[cfg(test)]
use xa11y_core::{EventKind, StateFlag};
use xa11y_linux::{LinuxProvider, RawLifetime};

#[cfg(test)]
const MAX_ADDRESS_BYTES: usize = 1024;
const START_GRACE: Duration = Duration::from_secs(5);
const HEALTH_GRACE: Duration = Duration::from_millis(250);
const STOP_GRACE: Duration = Duration::from_millis(300);
const POLL: Duration = Duration::from_millis(25);

#[cfg(test)]
struct FocusHint {
    sequence: u64,
    bus: String,
    path: String,
}

#[cfg(test)]
type FocusMailbox = Mutex<Option<FocusHint>>;

#[cfg(test)]
fn authority_boundary(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::FocusChanged
            | EventKind::WindowActivated
            | EventKind::WindowDeactivated
            | EventKind::WindowClosed
            | EventKind::WindowOpened
            // Every normalized state transition can invalidate facts or
            // eligibility. Passive observation has no authoritative scope
            // filter yet; conservatively revoke rather than infer that a
            // checked, expanded, selected or busy change is unrelated.
            | EventKind::StateChanged { .. }
            | EventKind::MenuOpened
            | EventKind::MenuClosed
            // A same-root content mutation can invalidate an outstanding
            // observation just as a foreground transition can. This local
            // witness is not a native document revision or a C1 ticket.
            | EventKind::NameChanged
            | EventKind::ValueChanged
            | EventKind::TextChanged
            | EventKind::SelectionChanged
            | EventKind::StructureChanged
            | EventKind::DocumentLoaded
    )
}

#[cfg(test)]
fn capture(
    admission: &CommandAdmission,
    sequence: &AtomicU64,
    mailbox: &FocusMailbox,
    kind: &EventKind,
    bus: &str,
    path: &str,
) -> bool {
    if authority_boundary(kind) {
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
        // GTK's focused=true signal is normalized into both FocusChanged
        // and StateChanged(Focused, true). Both are hints; the latter must
        // not invalidate the former without retaining its target.
        if matches!(
            kind,
            EventKind::FocusChanged
                | EventKind::StateChanged {
                    flag: StateFlag::Focused,
                    value: true
                }
        ) && bus.starts_with(':')
            && path.starts_with('/')
            && bus.len() <= MAX_ADDRESS_BYTES
            && path.len() <= MAX_ADDRESS_BYTES
        {
            // Keep the newest hint rather than querying an already superseded
            // target. Never wait for the owner; sequence still invalidates on
            // contention or a poisoned mailbox.
            if let Ok(mut slot) = mailbox.try_lock() {
                if sequence.load(Ordering::Acquire) == old + 1 {
                    *slot = Some(FocusHint {
                        sequence: old + 1,
                        bus: bus.to_owned(),
                        path: path.to_owned(),
                    });
                }
            }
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
    heartbeat: Arc<AtomicU64>,
    sink: EventSink,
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
        let started = Instant::now();
        let heartbeat = Arc::new(AtomicU64::new(0));
        let thread = {
            let heartbeat = Arc::clone(&heartbeat);
            let sink = sink.clone();
            let stop = Arc::clone(&stop);
            let ready = Arc::clone(&ready);
            let admission = admission.clone();
            thread::Builder::new()
                .name("okur-linux-passive-atspi".into())
                .spawn(move || {
                    let result = run(&sink, &admission, &stop, &ready, started, &heartbeat);
                    admission.disarm();
                    ready.store(false, Ordering::Release);
                    if result.is_err() {
                        retire(&sink, &admission, &stop);
                    }
                })
                .map_err(|_| {
                    RuntimeError::EventSource("Cannot start passive AT-SPI owner".into())
                })?
        };
        Ok(Self {
            stop,
            ready,
            started,
            heartbeat,
            sink,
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
        if self.stop.load(Ordering::Acquire) {
            return false;
        }
        if self.sink.is_closed() {
            self.admission.disarm();
            self.stop.store(true, Ordering::Release);
            return false;
        }
        let age = self.started.elapsed();
        let fresh = if self.is_ready() {
            heartbeat_fresh(age, self.heartbeat.load(Ordering::Acquire))
        } else {
            age < START_GRACE
        };
        if self.is_running() && fresh {
            return true;
        }
        // Host health polling is independent of foreign D-Bus calls. A
        // stalled owner is retired once, even if a late call later succeeds.
        retire(&self.sink, &self.admission, &self.stop);
        false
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

fn retire(sink: &EventSink, admission: &CommandAdmission, stop: &AtomicBool) {
    admission.disarm();
    if !stop.swap(true, Ordering::AcqRel) {
        sink.invalidate_live(LiveInvalidation::ProviderRetired);
    }
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn heartbeat_fresh(age: Duration, heartbeat_ms: u64) -> bool {
    age.saturating_sub(Duration::from_millis(heartbeat_ms)) < HEALTH_GRACE
}

fn run(
    sink: &EventSink,
    admission: &CommandAdmission,
    stop: &Arc<AtomicBool>,
    ready: &AtomicBool,
    started: Instant,
    heartbeat: &AtomicU64,
) -> Result<(), ()> {
    if stop.load(Ordering::Acquire) || sink.is_closed() {
        return Ok(());
    }
    let lost = Arc::new(AtomicBool::new(false));
    let subscription = {
        let admission = admission.clone();
        let lost = Arc::clone(&lost);
        LinuxProvider::subscribe_passive_lifetime(Box::new(move |event| {
            // Independent revocation from the native event owner; no
            // snapshots, target query, foreign call, or queued content.
            // Until scoped registration exists, every observed boundary
            // (including unrelated providers) conservatively disarms.
            admission.disarm();
            if matches!(event, RawLifetime::TransportLost { .. }) {
                lost.store(true, Ordering::Release);
            }
        }))
        .map_err(|_| ())?
    };
    if stop.load(Ordering::Acquire) || sink.is_closed() {
        return Ok(());
    }
    heartbeat.store(elapsed_ms(started), Ordering::Release);
    ready.store(true, Ordering::Release);
    while !sink.is_closed() {
        if lost.load(Ordering::Acquire) {
            retire(sink, admission, stop);
            break;
        }
        if stop.load(Ordering::Acquire) {
            // The callback disarmed before signalling stop. No positive
            // authority can be published by this owner.
            break;
        }
        heartbeat.store(elapsed_ms(started), Ordering::Release);
        match subscription.recv_status(POLL) {
            RecvStatus::Timeout => {}
            RecvStatus::Disconnected | RecvStatus::Event(_) => {
                retire(sink, admission, stop);
                ready.store(false, Ordering::Release);
                return Ok(());
            }
        }
    }
    // The subscription is dropped after this point. A closed
    // ingress cannot be treated as a fresh startup while cleanup is blocked.
    admission.disarm();
    stop.store(true, Ordering::Release);
    ready.store(false, Ordering::Release);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use okur_core::settings::KeyboardSettings;
    use okur_runtime::command_profile::CommandProfile;

    #[test]
    #[ignore = "requires isolated launcher fixture which releases only its own alias"]
    fn native_passive_launcher_changed() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(
            std::env::var("ALLALOUD_ISOLATED_ATSPI_TEST").as_deref(),
            Ok("1")
        );
        assert_eq!(
            std::env::var("ALLALOUD_FIXTURE_LAUNCHER_LOSS").as_deref(),
            Ok("1")
        );
        assert!(
            std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none()
        );
        let result = LinuxProvider::open_passive_observation(Box::new(|_| {}));
        let Err(error) = result else {
            return Err("changed launcher was accepted".into());
        };
        assert!(
            error
                .to_string()
                .contains("Original accessibility launcher disappeared"),
            "{error}"
        );
        eprintln!("PASS: original launcher alias disappeared during GetAddress; no observation owner created");
        Ok(())
    }

    #[test]
    #[ignore = "requires independently supervised private real GTK long-line mutation"]
    fn native_gtk_stall_recovery() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(
            std::env::var("ALLALOUD_ISOLATED_ATSPI_TEST").as_deref(),
            Ok("1")
        );
        assert_eq!(
            std::env::var("ALLALOUD_FIXTURE_STALL_RECOVERY").as_deref(),
            Ok("1")
        );
        assert!(
            std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none()
        );
        let sender = std::env::var("ALLALOUD_FIXTURE_OWNER")?;
        let bus = std::env::var("ALLALOUD_FIXTURE_BUS_ID")?;
        let path = std::env::var("ALLALOUD_FIXTURE_ORDINARY_PATH")?;
        let pid: u32 = std::env::var("ALLALOUD_FIXTURE_PID")?.parse()?;
        let lab = std::path::PathBuf::from(std::env::var("XDG_RUNTIME_DIR")?);
        let events = Arc::new(AtomicU64::new(0));
        let observed = events.clone();
        let mut owner = LinuxProvider::open_passive_observation(Box::new(move |_| {
            observed.fetch_add(1, Ordering::AcqRel);
        }))?;
        // Fixture-only startup settling, no acquisition retries.
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut previous = events.load(Ordering::Acquire);
        let mut quiet = Instant::now();
        while Instant::now() < deadline && quiet.elapsed() < Duration::from_millis(250) {
            thread::sleep(POLL);
            let current = events.load(Ordering::Acquire);
            if current != previous {
                previous = current;
                quiet = Instant::now();
            }
        }
        assert!(quiet.elapsed() >= Duration::from_millis(250));
        let before = owner.observe(&bus, &sender, &path)?;
        assert_eq!(before.pid, pid);
        assert!(before.is_current());
        let _ = before;
        std::fs::write(lab.join("stall-ready"), b"ready")?;
        let start = Instant::now();
        while !lab.join("stall-go").exists() && start.elapsed() < Duration::from_secs(4) {
            thread::sleep(POLL);
        }
        assert!(lab.join("stall-go").exists());
        let started = Instant::now();
        assert!(owner.observe(&bus, &sender, &path).is_err());
        assert!(owner.is_retired());
        // No redispatch allowed on retired owner.
        assert!(owner.observe(&bus, &sender, &path).is_err());
        let elapsed = started.elapsed();
        assert!(elapsed < Duration::from_secs(3));
        drop(owner);
        std::fs::write(lab.join("stall-retired"), b"ready")?;
        eprintln!("PASS: actual GTK mutation failed acquisition retires original owner, no retry; measured local retirement {:?} (not remote drain proof)",elapsed);
        Ok(())
    }

    #[test]
    #[ignore = "requires independently supervised private real GTK/X11 fixture"]
    fn native_gtk_same_owner_foreground() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(
            std::env::var("ALLALOUD_ISOLATED_ATSPI_TEST").as_deref(),
            Ok("1")
        );
        assert_eq!(std::env::var("ALLALOUD_FIXTURE_FOCUS").as_deref(), Ok("1"));
        assert!(
            std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none()
        );
        let sender = std::env::var("ALLALOUD_FIXTURE_OWNER")?;
        let bus = std::env::var("ALLALOUD_FIXTURE_BUS_ID")?;
        let pid: u32 = std::env::var("ALLALOUD_FIXTURE_PID")?.parse()?;
        let uid: u32 = std::env::var("ALLALOUD_FIXTURE_UID")?.parse()?;
        let ordinary = std::env::var("ALLALOUD_FIXTURE_ORDINARY_PATH")?;
        let protected = std::env::var("ALLALOUD_FIXTURE_PROTECTED_PATH")?;
        assert_ne!(ordinary, protected);
        let lab = std::path::PathBuf::from(std::env::var("XDG_RUNTIME_DIR")?);
        let observed = Arc::new(AtomicU64::new(0));
        let all_events = Arc::new(AtomicU64::new(0));
        let callback_events = all_events.clone();
        let source = sender.clone();
        let scope = bus.clone();
        let observed_callback = observed.clone();
        let mut native = LinuxProvider::open_passive_observation(Box::new(move |event| {
            callback_events.fetch_add(1, Ordering::AcqRel);
            if matches!(event, RawLifetime::Boundary {bus_id,sender,..}
                if bus_id == scope && sender == source)
            {
                observed_callback.fetch_add(1, Ordering::AcqRel);
            }
        }))?;
        // Fixture setup only: allow startup and short-lived independent
        // supervisor clients to drain before beginning a NEW observation.
        // Never retry a failed acquisition or change its original epoch.
        let settle = || -> Result<(), &'static str> {
            let deadline = Instant::now() + Duration::from_secs(2);
            let mut previous = all_events.load(Ordering::Acquire);
            let mut quiet = Instant::now();
            while Instant::now() < deadline {
                thread::sleep(POLL);
                let current = all_events.load(Ordering::Acquire);
                if current != previous {
                    previous = current;
                    quiet = Instant::now();
                }
                if quiet.elapsed() >= Duration::from_millis(250) {
                    return Ok(());
                }
            }
            Err("fixture startup notifications did not settle")
        };
        settle()?;
        let facts = native.observe(&bus, &sender, &ordinary)?;
        assert_eq!((facts.pid, facts.uid), (pid, uid));
        assert!(matches!(facts.role, 61 | 79));
        assert_ne!(facts.state & (1 << 12), 0);
        assert!(facts.is_current());
        let baseline = observed.load(Ordering::Acquire);
        std::fs::write(lab.join("scalar-ordinary"), b"ready")?;
        let start = Instant::now();
        while (facts.is_current() || observed.load(Ordering::Acquire) == baseline)
            && start.elapsed() < Duration::from_secs(4)
        {
            thread::sleep(Duration::from_millis(2));
        }
        assert!(!facts.is_current());
        assert!(observed.load(Ordering::Acquire) > baseline);
        std::fs::write(lab.join("scalar-stale"), b"ready")?;
        let _ = facts;
        let start = Instant::now();
        while !lab.join("scalar-protected-go").exists() && start.elapsed() < Duration::from_secs(4)
        {
            thread::sleep(POLL);
        }
        assert!(lab.join("scalar-protected-go").exists());
        settle()?;
        let facts = native.observe(&bus, &sender, &protected)?;
        assert_eq!((facts.pid, facts.uid, facts.role), (pid, uid, 40));
        assert_ne!(facts.state & (1 << 12), 0);
        assert!(facts.is_current());
        std::fs::write(lab.join("scalar-protected"), b"ready")?;
        eprintln!("PASS: real GTK ordinary and protected numeric scalar observations on one raw lifetime owner; original sample revoked by native event, no content acquired");
        Ok(())
    }

    #[test]
    #[ignore = "requires an explicitly isolated dbus-run-session with persistent fixture peer"]
    fn native_same_owner_scalar_observation() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(
            std::env::var("ALLALOUD_ISOLATED_ATSPI_TEST").as_deref(),
            Ok("1")
        );
        assert!(
            std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none()
        );
        let sender = std::env::var("ALLALOUD_FIXTURE_OWNER")?;
        let bus = std::env::var("ALLALOUD_FIXTURE_BUS_ID")?;
        let pid: u32 = std::env::var("ALLALOUD_FIXTURE_PID")?.parse()?;
        let uid: u32 = std::env::var("ALLALOUD_FIXTURE_UID")?.parse()?;
        let path = "/org/allaloud/DocumentFixture";
        let count = Arc::new(AtomicU64::new(0));
        let observer_count = count.clone();
        let mut native = LinuxProvider::open_passive_observation(Box::new(move |event| {
            if matches!(event, RawLifetime::Boundary { .. }) {
                observer_count.fetch_add(1, Ordering::AcqRel);
            }
        }))?;
        assert!(native.observe("wrong-bus", &sender, path).is_err());
        assert!(native
            .observe(&bus, "org.allaloud.DocumentFixture", path)
            .is_err());
        let facts = native.observe(&bus, &sender, path)?;
        assert_eq!((facts.pid, facts.uid, facts.role), (pid, uid, 43));
        assert_eq!(facts.state, (1 << 8) | (1 << 12) | (1 << 24) | (1 << 30));
        assert!(facts.is_current());
        let status = std::process::Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--timeout",
                "2",
                "--dest",
                &sender,
                "--object-path",
                path,
                "--method",
                "org.allaloud.FixtureControl.EmitBoundaries",
            ])
            .stdout(std::process::Stdio::null())
            .status()?;
        assert!(status.success());
        let start = Instant::now();
        while count.load(Ordering::Acquire) < 128 && start.elapsed() < Duration::from_secs(2) {
            thread::sleep(POLL);
        }
        assert_eq!(count.load(Ordering::Acquire), 128);
        assert!(!facts.is_current());
        // End the borrow before beginning a distinct sample; no stale
        // observation can be silently promoted to the next one.
        let _ = facts;
        eprintln!("PASS: same native connection daemon PID/UID and exact role/state; wrong identity rejected, original observation revoked");
        Ok(())
    }

    #[test]
    #[ignore = "requires an explicitly isolated dbus-run-session with persistent fixture peer"]
    fn native_same_owner_scalar_negative_cases() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(
            std::env::var("ALLALOUD_ISOLATED_ATSPI_TEST").as_deref(),
            Ok("1")
        );
        assert!(
            std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none()
        );
        let sender = std::env::var("ALLALOUD_FIXTURE_OWNER")?;
        let bus = std::env::var("ALLALOUD_FIXTURE_BUS_ID")?;
        let path = "/org/allaloud/DocumentFixture";
        let call = |method: &str, args: &[&str]| -> Result<String, String> {
            let result = std::process::Command::new("gdbus")
                .args([
                    "call",
                    "--session",
                    "--timeout",
                    "2",
                    "--dest",
                    &sender,
                    "--object-path",
                    path,
                    "--method",
                    method,
                ])
                .args(args)
                .output()
                .map_err(|e| e.to_string())?;
            if !result.status.success() {
                return Err("fixture call failed".into());
            }
            String::from_utf8(result.stdout)
                .map(|s| s.trim().to_owned())
                .map_err(|e| e.to_string())
        };
        let state_calls = || {
            call(
                "org.freedesktop.DBus.Properties.Get",
                &["org.allaloud.FixtureControl", "StateCalls"],
            )
        };
        for (mode, expected_calls) in [("5", 1), ("8", 1), ("7", 2)] {
            call("org.allaloud.FixtureControl.SetMode", &[mode])?;
            let mut native = LinuxProvider::open_passive_observation(Box::new(|_| {}))?;
            assert!(native.observe(&bus, &sender, path).is_err());
            assert!(native.is_retired());
            assert!(native.observe(&bus, &sender, path).is_err());
            drop(native);
            assert_eq!(state_calls()?, format!("(<uint32 {expected_calls}>,)"));
        }
        call("org.allaloud.FixtureControl.SetMode", &["6"])?;
        let count = Arc::new(AtomicU64::new(0));
        let observer_count = count.clone();
        let original_sender = sender.clone();
        let original_bus = bus.clone();
        let mut native = LinuxProvider::open_passive_observation(Box::new(move |event| {
            if matches!(event, RawLifetime::Boundary {bus_id,sender,path: observed}
                if sender == original_sender && bus_id == original_bus && observed == path)
            {
                observer_count.fetch_add(1, Ordering::AcqRel);
            }
        }))?;
        // The provider holds the actual GetState method reply, and sends
        // one independent raw boundary from the exact original source.
        // No control-client call occurs until the callback confirms that
        // boundary, avoiding an artificial owner-loss before acquisition.
        thread::scope(|threads| -> Result<(), String> {
            let supervisor = threads.spawn(|| -> Result<(), String> {
                let start = Instant::now();
                while count.load(Ordering::Acquire) == 0
                    && start.elapsed() < Duration::from_millis(700)
                {
                    thread::sleep(Duration::from_millis(2));
                }
                if count.load(Ordering::Acquire) != 1 {
                    return Err("missing native boundary".into());
                }
                let pending = || {
                    call(
                        "org.freedesktop.DBus.Properties.Get",
                        &["org.allaloud.FixtureControl", "Pending"],
                    )
                };
                if pending()? != "(<uint32 1>,)" {
                    return Err("native state was not pending".into());
                }
                call("org.allaloud.FixtureControl.Release", &[])?;
                if pending()? != "(<uint32 0>,)" {
                    return Err("native state did not drain".into());
                }
                Ok(())
            });
            assert!(native.observe(&bus, &sender, path).is_err());
            supervisor
                .join()
                .map_err(|_| "supervisor panicked".to_owned())??;
            Ok(())
        })?;
        drop(native);
        assert_eq!(state_calls()?, "(<uint32 1>,)");
        call("org.allaloud.FixtureControl.SetMode", &["0"])?;
        // Fresh, independently opened owner may obtain a new sampled
        // observation, never reusing the stale one.
        let mut fresh = LinuxProvider::open_passive_observation(Box::new(|_| {}))?;
        let facts = fresh.observe(&bus, &sender, path)?;
        assert!(facts.is_current());
        eprintln!("PASS: one/three state words rejected, silent state transition rejected, exact-source boundary during pending GetState rejects old observation; independent remote drain and fresh sample");
        Ok(())
    }

    #[test]
    #[ignore = "requires an explicitly isolated dbus-run-session with persistent fixture peer"]
    fn native_raw_lifetime_boundaries() -> Result<(), Box<dyn std::error::Error>> {
        if std::env::var("ALLALOUD_ISOLATED_ATSPI_TEST").as_deref() != Ok("1")
            || std::env::var_os("DISPLAY").is_some()
            || std::env::var_os("WAYLAND_DISPLAY").is_some()
        {
            return Err("not isolated".into());
        }
        let owner = std::env::var("ALLALOUD_FIXTURE_OWNER")?;
        let bus_id = std::env::var("ALLALOUD_FIXTURE_BUS_ID")?;
        let boundaries = Arc::new(AtomicU64::new(0));
        let losses = Arc::new(AtomicU64::new(0));
        let unexpected = Arc::new(AtomicBool::new(false));
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let sink = EventSink::new(tx);
        let admission = CommandAdmission::new(
            sink,
            CommandProfile::inherited(1, KeyboardSettings::default()).map_err(|_| "profile")?,
        )
        .map_err(|_| "admission")?;
        let sub = {
            let expected = owner.clone();
            let bus_id = bus_id.clone();
            let boundaries = boundaries.clone();
            let losses = losses.clone();
            let unexpected = unexpected.clone();
            let admission = admission.clone();
            LinuxProvider::subscribe_passive_lifetime(Box::new(move |event| {
                admission.disarm();
                match event {
                    RawLifetime::Boundary {
                        bus_id: id,
                        sender,
                        path,
                    } if sender == expected => {
                        if id != bus_id || path != "/org/allaloud/DocumentFixture" {
                            unexpected.store(true, Ordering::Release);
                        }
                        boundaries.fetch_add(1, Ordering::AcqRel);
                    }
                    RawLifetime::ProviderLost { bus_id: id, sender } if sender == expected => {
                        if id != bus_id {
                            unexpected.store(true, Ordering::Release);
                        }
                        losses.fetch_add(1, Ordering::AcqRel);
                    }
                    RawLifetime::TransportLost { .. } | RawLifetime::Uncertain { .. } => {
                        unexpected.store(true, Ordering::Release);
                    }
                    _ => {}
                }
            }))?
        };
        let command = |method: &str, args: &[&str]| {
            let mut cmd = std::process::Command::new("gdbus");
            cmd.args([
                "call",
                "--session",
                "--timeout",
                "2",
                "--dest",
                &owner,
                "--object-path",
                "/org/allaloud/DocumentFixture",
                "--method",
                method,
            ])
            .args(args);
            cmd
        };
        let call = |method: &str, args: &[&str]| -> Result<String, Box<dyn std::error::Error>> {
            let output = command(method, args).output()?;
            if !output.status.success() {
                return Err("fixture call failed".into());
            }
            Ok(String::from_utf8(output.stdout)?.trim().to_owned())
        };
        // Independently held synthetic provider acquisition. The passive
        // receive worker must continue revoking while this call cannot finish.
        call("org.allaloud.FixtureControl.SetMode", &["4"])?;
        let mut delayed = command("org.a11y.atspi.Text.GetText", &["0", "4"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()?;
        let pending = || {
            call(
                "org.freedesktop.DBus.Properties.Get",
                &["org.allaloud.FixtureControl", "Pending"],
            )
        };
        let start = Instant::now();
        while pending()? != "(<uint32 1>,)" && start.elapsed() < Duration::from_secs(1) {
            thread::sleep(POLL);
        }
        assert_eq!(pending()?, "(<uint32 1>,)");
        assert!(delayed.try_wait()?.is_none());
        let wait = |counter: &AtomicU64, n| {
            let start = Instant::now();
            while counter.load(Ordering::Acquire) < n && start.elapsed() < Duration::from_secs(2) {
                thread::sleep(POLL);
            }
            assert_eq!(counter.load(Ordering::Acquire), n);
        };
        call("org.allaloud.FixtureControl.EmitBoundaries", &[])?;
        wait(&boundaries, 128);
        assert_eq!(losses.load(Ordering::Acquire), 0);
        assert_eq!(pending()?, "(<uint32 1>,)");
        assert!(delayed.try_wait()?.is_none());
        call("org.allaloud.FixtureControl.Release", &[])?;
        assert!(delayed.wait()?.success());
        assert_eq!(pending()?, "(<uint32 0>,)");
        call("org.allaloud.FixtureControl.Retire", &[])?;
        wait(&losses, 1);
        assert!(!unexpected.load(Ordering::Acquire));
        assert!(matches!(sub.recv_status(POLL), RecvStatus::Timeout));
        assert_eq!(admission.accounting().committed, 0);
        eprintln!("PASS: 128 content-free raw boundaries during independently pending native call, actual remote drain, exact daemon/bus/sender loss, no normalized event or command");
        drop(sub);
        Ok(())
    }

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
    fn filter_coalesces_latest_hint_without_requesting_snapshot() -> Result<(), &'static str> {
        let (event_tx, _event_rx) = tokio::sync::mpsc::unbounded_channel();
        let sink = EventSink::new(event_tx);
        let profile =
            CommandProfile::inherited(1, KeyboardSettings::default()).map_err(|_| "profile")?;
        let admission = CommandAdmission::new(sink, profile).map_err(|_| "admission")?;
        let sequence = AtomicU64::new(0);
        let mailbox = Arc::new(FocusMailbox::default());
        for path in ["/fixture/a", "/fixture/b"] {
            assert!(!capture(
                &admission,
                &sequence,
                &mailbox,
                &EventKind::FocusChanged,
                ":1.8",
                path
            ));
        }
        let latest = mailbox
            .lock()
            .map_err(|_| "mailbox")?
            .take()
            .ok_or("missing hint")?;
        assert_eq!(latest.sequence, 2);
        assert_eq!(latest.path, "/fixture/b");
        assert_eq!(sequence.load(Ordering::Acquire), 2);
        assert!(!capture(
            &admission,
            &sequence,
            &mailbox,
            &EventKind::TextChanged,
            ":1.8",
            "/fixture/private"
        ));
        assert!(mailbox.lock().map_err(|_| "mailbox")?.is_none());
        assert!(!capture(
            &admission,
            &sequence,
            &mailbox,
            &EventKind::FocusChanged,
            "well.known",
            "/fixture/a"
        ));
        assert!(mailbox.lock().map_err(|_| "mailbox")?.is_none());
        assert_eq!(admission.accounting().committed, 0);
        Ok(())
    }
    #[test]
    fn native_state_and_menu_changes_revoke_previous_focus_hint() -> Result<(), &'static str> {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let sink = EventSink::new(tx);
        let profile =
            CommandProfile::inherited(1, KeyboardSettings::default()).map_err(|_| "profile")?;
        let admission = CommandAdmission::new(sink, profile).map_err(|_| "admission")?;
        let sequence = AtomicU64::new(0);
        let mailbox = FocusMailbox::default();
        for kind in [
            EventKind::StateChanged {
                flag: StateFlag::Busy,
                value: true,
            },
            EventKind::StateChanged {
                flag: StateFlag::Busy,
                value: false,
            },
            EventKind::StateChanged {
                flag: StateFlag::Checked,
                value: true,
            },
            EventKind::StateChanged {
                flag: StateFlag::Expanded,
                value: false,
            },
            EventKind::StateChanged {
                flag: StateFlag::Selected,
                value: true,
            },
            EventKind::StateChanged {
                flag: StateFlag::Required,
                value: true,
            },
            EventKind::MenuOpened,
            EventKind::MenuClosed,
        ] {
            assert!(!capture(
                &admission,
                &sequence,
                &mailbox,
                &EventKind::FocusChanged,
                ":1.8",
                "/fixture/original"
            ));
            let previous = sequence.load(Ordering::Acquire);
            assert!(!capture(
                &admission,
                &sequence,
                &mailbox,
                &kind,
                ":1.8",
                "/fixture/original"
            ));
            assert_eq!(sequence.load(Ordering::Acquire), previous + 1);
            let old = mailbox
                .lock()
                .map_err(|_| "mailbox")?
                .take()
                .ok_or("missing hint")?;
            assert_eq!(old.sequence, previous);
            // No new focus hint, and the worker's sequence check will reject
            // the old one even when the native state call returned success.
            assert_ne!(old.sequence, sequence.load(Ordering::Acquire));
        }
        assert_eq!(admission.accounting().committed, 0);
        Ok(())
    }

    #[test]
    fn heartbeat_deadline_is_bounded() {
        assert!(heartbeat_fresh(Duration::from_millis(349), 100));
        assert!(!heartbeat_fresh(Duration::from_millis(350), 100));
        assert!(!heartbeat_fresh(Duration::from_secs(5), 100));
    }

    #[test]
    fn contended_mailbox_still_invalidates_old_hint() -> Result<(), &'static str> {
        let (event_tx, _event_rx) = tokio::sync::mpsc::unbounded_channel();
        let sink = EventSink::new(event_tx);
        let profile =
            CommandProfile::inherited(1, KeyboardSettings::default()).map_err(|_| "profile")?;
        let admission = CommandAdmission::new(sink, profile).map_err(|_| "admission")?;
        let sequence = AtomicU64::new(0);
        let mailbox = FocusMailbox::default();
        assert!(!capture(
            &admission,
            &sequence,
            &mailbox,
            &EventKind::FocusChanged,
            ":1.8",
            "/fixture/a"
        ));
        let held = mailbox.lock().map_err(|_| "mailbox")?;
        assert!(!capture(
            &admission,
            &sequence,
            &mailbox,
            &EventKind::FocusChanged,
            ":1.8",
            "/fixture/b"
        ));
        assert_eq!(held.as_ref().ok_or("missing hint")?.sequence, 1);
        assert_eq!(sequence.load(Ordering::Acquire), 2);
        assert_eq!(admission.accounting().committed, 0);
        Ok(())
    }
    #[test]
    fn stalled_owner_is_retired_and_late_heartbeat_cannot_revive_it(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let (event_tx, _event_rx) = tokio::sync::mpsc::unbounded_channel();
        let sink = EventSink::new(event_tx);
        let profile =
            CommandProfile::inherited(1, KeyboardSettings::default()).map_err(|_| "profile")?;
        let admission = CommandAdmission::new(sink.clone(), profile).map_err(|_| "admission")?;
        let (release, blocked) = std::sync::mpsc::channel::<()>();
        let mut owner = PassiveAtspi {
            stop: Arc::new(AtomicBool::new(false)),
            ready: Arc::new(AtomicBool::new(true)),
            started: Instant::now() - HEALTH_GRACE,
            heartbeat: Arc::new(AtomicU64::new(0)),
            sink,
            admission,
            thread: Some(thread::spawn(move || {
                let _ = blocked.recv();
            })),
        };
        assert!(!owner.is_active());
        assert!(owner.stop.load(Ordering::Acquire));
        owner
            .heartbeat
            .store(elapsed_ms(owner.started), Ordering::Release);
        assert!(!owner.is_active());
        assert!(owner.stop().is_err());
        assert!(owner.thread.is_some());
        release.send(())?;
        owner.stop()?;
        assert!(owner.thread.is_none());
        assert!(!owner.is_active());
        Ok(())
    }
    #[test]
    fn normalized_focus_pair_retains_target_until_focus_loss() -> Result<(), &'static str> {
        let (event_tx, _event_rx) = tokio::sync::mpsc::unbounded_channel();
        let sink = EventSink::new(event_tx);
        let profile =
            CommandProfile::inherited(1, KeyboardSettings::default()).map_err(|_| "profile")?;
        let admission = CommandAdmission::new(sink, profile).map_err(|_| "admission")?;
        let sequence = AtomicU64::new(0);
        let mailbox = FocusMailbox::default();
        for kind in [
            EventKind::FocusChanged,
            EventKind::StateChanged {
                flag: StateFlag::Focused,
                value: true,
            },
        ] {
            assert!(!capture(
                &admission,
                &sequence,
                &mailbox,
                &kind,
                ":1.8",
                "/fixture/a"
            ));
        }
        let hint = mailbox
            .lock()
            .map_err(|_| "mailbox")?
            .take()
            .ok_or("missing hint")?;
        assert_eq!(hint.sequence, sequence.load(Ordering::Acquire));
        assert_eq!(hint.path, "/fixture/a");
        assert!(!capture(
            &admission,
            &sequence,
            &mailbox,
            &EventKind::StateChanged {
                flag: StateFlag::Focused,
                value: false
            },
            ":1.8",
            "/fixture/a"
        ));
        assert_ne!(hint.sequence, sequence.load(Ordering::Acquire));
        assert_eq!(admission.accounting().committed, 0);
        Ok(())
    }

    /// Real D-Bus transport, synthetic sender; not a provider incarnation or
    /// application-state oracle. No content properties are queried here.
    #[test]
    #[ignore = "requires isolated session and gdbus fixture emitter"]
    fn native_focus_signal_prefilter() -> Result<(), Box<dyn std::error::Error>> {
        use std::process::Command;
        if std::env::var("ALLALOUD_ISOLATED_ATSPI_TEST").as_deref() != Ok("1")
            || std::env::var_os("DISPLAY").is_some()
            || std::env::var_os("WAYLAND_DISPLAY").is_some()
        {
            return Err("isolated AT-SPI test not explicitly enabled".into());
        }
        let (event_tx, _event_rx) = tokio::sync::mpsc::unbounded_channel();
        let sink = EventSink::new(event_tx);
        let profile =
            CommandProfile::inherited(1, KeyboardSettings::default()).map_err(|_| "profile")?;
        let admission = CommandAdmission::new(sink, profile).map_err(|_| "admission")?;
        let sequence = Arc::new(AtomicU64::new(0));
        let mailbox = Arc::new(FocusMailbox::default());
        let provider = LinuxProvider::new()?;
        let subscription = {
            let sequence = Arc::clone(&sequence);
            let mailbox = Arc::clone(&mailbox);
            let admission = admission.clone();
            provider.subscribe_desktop_kinds(Box::new(move |kind, bus, path| {
                if path == "/org/allaloud/fixture/focus" {
                    capture(&admission, &sequence, &mailbox, kind, bus, path)
                } else {
                    false
                }
            }))?
        };
        let output = Command::new("dbus-send")
            .args([
                "--session",
                "--print-reply=literal",
                "--dest=org.a11y.Bus",
                "/org/a11y/bus",
                "org.a11y.Bus.GetAddress",
            ])
            .output()?;
        if !output.status.success() {
            return Err("fixture could not resolve accessibility bus".into());
        }
        let address = String::from_utf8(output.stdout)?;
        let emit =
            |signal: &str, detail: &str, value: &str| -> Result<(), Box<dyn std::error::Error>> {
                let status = Command::new("gdbus")
                    .env("DBUS_SESSION_BUS_ADDRESS", address.trim())
                    .args([
                        "emit",
                        "--session",
                        "--object-path",
                        "/org/allaloud/fixture/focus",
                        "--signal",
                        signal,
                        detail,
                        value,
                        "0",
                        "<0>",
                        "@a{sv} {}",
                    ])
                    .status()?;
                if !status.success() {
                    return Err("synthetic focus signal emission failed".into());
                }
                Ok(())
            };
        let wait_for = |expected| {
            let start = Instant::now();
            while sequence.load(Ordering::Acquire) < expected
                && start.elapsed() < Duration::from_secs(2)
            {
                thread::sleep(POLL);
            }
        };
        emit("org.a11y.atspi.Event.Object.StateChanged", "focused", "1")?;
        wait_for(2);
        let hint = mailbox
            .lock()
            .map_err(|_| "mailbox")?
            .take()
            .ok_or("missing native focus hint")?;
        assert_eq!(hint.sequence, 2);
        assert_eq!(hint.sequence, sequence.load(Ordering::Acquire));
        assert!(hint.bus.starts_with(':'));
        assert_eq!(hint.path, "/org/allaloud/fixture/focus");
        emit("org.a11y.atspi.Event.Object.TextChanged", "insert", "0")?;
        wait_for(3);
        assert_eq!(sequence.load(Ordering::Acquire), 3);
        assert_ne!(hint.sequence, sequence.load(Ordering::Acquire));
        emit("org.a11y.atspi.Event.Object.StateChanged", "focused", "0")?;
        wait_for(4);
        assert_eq!(sequence.load(Ordering::Acquire), 4);
        assert!(matches!(
            subscription.recv_status(POLL),
            RecvStatus::Timeout
        ));
        assert_eq!(admission.accounting().committed, 0);
        Ok(())
    }
    #[test]
    fn same_root_mutation_invalidates_inflight_observation() -> Result<(), &'static str> {
        let (event_tx, _event_rx) = tokio::sync::mpsc::unbounded_channel();
        let sink = EventSink::new(event_tx);
        let profile =
            CommandProfile::inherited(1, KeyboardSettings::default()).map_err(|_| "profile")?;
        let admission = CommandAdmission::new(sink, profile).map_err(|_| "admission")?;
        let sequence = AtomicU64::new(0);
        let mailbox = FocusMailbox::default();
        for mutation in [
            EventKind::NameChanged,
            EventKind::ValueChanged,
            EventKind::TextChanged,
            EventKind::SelectionChanged,
            EventKind::StructureChanged,
        ] {
            assert!(!capture(
                &admission,
                &sequence,
                &mailbox,
                &EventKind::FocusChanged,
                ":1.8",
                "/fixture/a"
            ));
            let original = mailbox
                .lock()
                .map_err(|_| "mailbox")?
                .take()
                .ok_or("hint")?;
            assert!(!capture(
                &admission,
                &sequence,
                &mailbox,
                &mutation,
                ":1.8",
                "/fixture/a"
            ));
            assert_ne!(original.sequence, sequence.load(Ordering::Acquire));
            assert!(mailbox.lock().map_err(|_| "mailbox")?.is_none());
        }
        assert_eq!(admission.accounting().committed, 0);
        Ok(())
    }
    #[test]
    #[ignore = "requires an independently owned disposable bus stopped by its fixture supervisor"]
    fn native_passive_bus_loss_retires_owner() -> Result<(), Box<dyn std::error::Error>> {
        if std::env::var("ALLALOUD_ISOLATED_ATSPI_TEST").as_deref() != Ok("1")
            || std::env::var_os("DISPLAY").is_some()
            || std::env::var_os("WAYLAND_DISPLAY").is_some()
        {
            return Err("isolated bus-loss test not explicitly enabled".into());
        }
        let marker =
            std::env::var_os("ALLALOUD_FIXTURE_BUS_READY").ok_or("missing supervisor marker")?;
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let sink = EventSink::new(tx);
        let profile =
            CommandProfile::inherited(1, KeyboardSettings::default()).map_err(|_| "profile")?;
        let admission = CommandAdmission::new(sink.clone(), profile).map_err(|_| "admission")?;
        let mut owner = PassiveAtspi::start(sink, admission.clone())?;
        let start = Instant::now();
        while owner.is_active() && !owner.is_ready() && start.elapsed() < START_GRACE {
            thread::sleep(POLL);
        }
        assert!(owner.is_ready());
        std::fs::write(marker, "ready")?;
        let loss_start = Instant::now();
        while owner.is_active() && loss_start.elapsed() < Duration::from_secs(2) {
            thread::sleep(POLL);
        }
        assert!(
            !owner.is_active(),
            "native bus loss did not retire passive owner"
        );
        assert!(owner.stop.load(Ordering::Acquire));
        let retirement_ms = loss_start.elapsed().as_millis();
        let drain_start = Instant::now();
        while owner.is_running() && drain_start.elapsed() < Duration::from_secs(2) {
            thread::sleep(POLL);
        }
        owner.stop()?;
        assert!(!owner.is_active());
        assert_eq!(admission.accounting().committed, 0);
        eprintln!("native bus loss: retirement observed after {retirement_ms} ms including supervisor delay; owner drained");
        Ok(())
    }

    #[test]
    fn closed_ingress_cannot_report_healthy_owner() -> Result<(), Box<dyn std::error::Error>> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let sink = EventSink::new(tx);
        let profile =
            CommandProfile::inherited(1, KeyboardSettings::default()).map_err(|_| "profile")?;
        let admission = CommandAdmission::new(sink.clone(), profile).map_err(|_| "admission")?;
        let (release, blocked) = std::sync::mpsc::channel::<()>();
        let mut owner = PassiveAtspi {
            stop: Arc::new(AtomicBool::new(false)),
            ready: Arc::new(AtomicBool::new(true)),
            started: Instant::now(),
            heartbeat: Arc::new(AtomicU64::new(0)),
            sink,
            admission,
            thread: Some(thread::spawn(move || {
                let _ = blocked.recv();
            })),
        };
        assert!(owner.is_active());
        drop(rx);
        assert!(!owner.is_active());
        assert!(owner.stop.load(Ordering::Acquire));
        release.send(())?;
        owner.stop()?;
        Ok(())
    }
}
