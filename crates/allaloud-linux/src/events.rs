//! Pre-read-private AT-SPI2 event source compatibility facade for `allaloud run`
//! and `allaloud-ui` trace helpers, backed directly by [`crate::atspi_bus`] and
//! [`crate::atspi_events`] without any obsolete vendored `xa11y` APIs.
//!
//! For the unified single-session runtime used by AllAloud Control Center and
//! private-beta qualification, see [`crate::runtime_adapter`].

use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use allaloud_core::event::AccessibilityEvent;
use allaloud_linux_model::convert::AtspiRecord;
use allaloud_linux_model::privacy::AtspiSensitivity;
use allaloud_runtime::events::{EventSink, EventSource};
use allaloud_runtime::RuntimeError;

use crate::atspi_bus::{AtspiBusClient, SafeAtspiSnapshot};
use crate::atspi_events::{AtspiMetadataEvent, AtspiMetadataSubscription};
use crate::x11_safety::query_x11_foreground;

/// Maps page/tree unique IDs to `(bus_name, object_path, pid, launch_epoch_ms)`
/// so [`crate::actions::LinuxActions`] can dispatch semantic AT-SPI2 actions.
pub type PageObjects = Arc<Mutex<PageIds>>;

/// Optional JSONL trace output writer shared with `allaloud-ui` [`crate::ui::TracedSpawner`].
pub type TraceOut = Arc<Mutex<Option<std::io::BufWriter<std::fs::File>>>>;

/// Last positively verified focused AT-SPI2 target (never stores protected text).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusedTarget {
    pub bus_name: String,
    pub object_path: String,
    pub pid: u32,
    pub launch_epoch_ms: u64,
    pub sensitivity: AtspiSensitivity,
}

pub type FocusedObject = Arc<Mutex<Option<FocusedTarget>>>;

#[derive(Debug, Default)]
pub struct PageIds {
    last: i32,
    ids: HashMap<(String, String), i32>,
    pub by_id: BTreeMap<i32, (String, String, u32, u64)>,
}

impl PageIds {
    pub fn intern(&mut self, bus: &str, path: &str, pid: u32, launch_epoch_ms: u64) -> i32 {
        let key = (bus.to_owned(), path.to_owned());
        if let Some(&id) = self.ids.get(&key) {
            return id;
        }
        self.last = if self.last >= i32::MAX - 1 {
            1
        } else {
            self.last + 1
        };
        self.ids.insert(key, self.last);
        self.by_id.insert(
            self.last,
            (bus.to_owned(), path.to_owned(), pid, launch_epoch_ms),
        );
        self.last
    }

    pub fn clear(&mut self) {
        self.ids.clear();
        self.by_id.clear();
    }
}

/// Shared coordination state between [`AtspiEventSource`] and [`crate::actions::LinuxActions`].
#[derive(Clone, Default)]
pub struct DriverShared {
    pub trace: TraceOut,
    pub focused: FocusedObject,
    pub dialog_focus: Arc<Mutex<Option<String>>>,
}

impl DriverShared {
    pub fn hand(
        &self,
        record: AtspiRecord,
        said: Vec<AccessibilityEvent>,
        sink: &EventSink,
    ) -> bool {
        trace_only(&self.trace, record);
        said.into_iter().all(|event| sink.send(event))
    }
}

pub fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

pub(crate) fn trace_only(trace: &TraceOut, mut record: AtspiRecord) {
    let mut out = trace
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(writer) = out.as_mut() {
        record.delivered_ms = Some(unix_ms());
        if let Ok(line) = serde_json::to_string(&record) {
            if writeln!(writer, "{line}").is_err() || writer.flush().is_err() {
                *out = None;
            }
        }
    }
}

struct Running {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

/// Pre-read-private per-application AT-SPI2 [`EventSource`] for `allaloud run`.
pub struct AtspiEventSource {
    objects: PageObjects,
    shared: DriverShared,
    trace_path: Option<PathBuf>,
    running: Option<Running>,
}

impl Default for AtspiEventSource {
    fn default() -> Self {
        Self::new()
    }
}

impl AtspiEventSource {
    pub fn new() -> Self {
        Self {
            objects: Arc::default(),
            shared: DriverShared::default(),
            trace_path: None,
            running: None,
        }
    }

    pub fn with_trace(path: PathBuf) -> Self {
        Self {
            objects: Arc::default(),
            shared: DriverShared::default(),
            trace_path: Some(path),
            running: None,
        }
    }

    pub fn objects(&self) -> PageObjects {
        Arc::clone(&self.objects)
    }

    pub fn shared(&self) -> DriverShared {
        self.shared.clone()
    }
}

fn deliver_snapshot(shared: &DriverShared, snap: &SafeAtspiSnapshot, sink: &EventSink) -> bool {
    if let Ok(mut guard) = shared.focused.lock() {
        *guard = Some(FocusedTarget {
            bus_name: snap.bus_name.clone(),
            object_path: snap.object_path.clone(),
            pid: snap.pid,
            launch_epoch_ms: snap.launch_epoch_ms,
            sensitivity: snap.sensitivity,
        });
    }
    sink.send(AccessibilityEvent::Focus(snap.to_focus_event()))
}

impl EventSource for AtspiEventSource {
    fn start(&mut self, sink: EventSink) -> Result<(), RuntimeError> {
        if self.running.is_some() {
            return Ok(());
        }
        if let Some(ref path) = self.trace_path {
            if let Ok(file) = std::fs::File::create(path) {
                if let Ok(mut out) = self.shared.trace.lock() {
                    *out = Some(std::io::BufWriter::new(file));
                }
            }
        }
        // Verify accessibility bus connectivity before spawning worker.
        let bus = AtspiBusClient::connect()
            .map_err(|e| RuntimeError::EventSource(format!("AT-SPI2 connect failed: {e}")))?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_t = Arc::clone(&stop);
        let shared = self.shared.clone();
        let thread = thread::Builder::new()
            .name("allaloud-linux-events".into())
            .spawn(move || {
                let mut bus = bus;
                let (ev_tx, ev_rx) = mpsc::sync_channel::<AtspiMetadataEvent>(128);
                let mut active_sub: Option<(u32, u64, AtspiMetadataSubscription)> = None;
                let mut next_sub_id = 1u64;
                let mut last_focus_hash = 0u64;
                while !stop_t.load(Ordering::Acquire) {
                    if let Ok(Some(fg)) = query_x11_foreground() {
                        let switched = active_sub.as_ref().is_none_or(|(p, e, sub)| {
                            *p != fg.pid || *e != fg.launch_epoch_ms || sub.is_disconnected()
                        });
                        if switched {
                            if let Some((_, _, mut old)) = active_sub.take() {
                                let _ = old.stop_bounded();
                            }
                            let sid = next_sub_id;
                            next_sub_id = next_sub_id.saturating_add(1).max(1);
                            if let Ok(sub) =
                                AtspiMetadataSubscription::start(sid, fg.pid, ev_tx.clone())
                            {
                                active_sub = Some((fg.pid, fg.launch_epoch_ms, sub));
                            }
                            last_focus_hash = 0;
                        }
                    }
                    let mut saw_invalidation = false;
                    while ev_rx.try_recv().is_ok() {
                        saw_invalidation = true;
                    }
                    if let Some((pid, epoch, _)) = active_sub.as_ref() {
                        if saw_invalidation || last_focus_hash == 0 {
                            match bus.find_focused_in_pid(*pid, *epoch, 512) {
                                Ok(Some(snap)) if snap.element_hash != last_focus_hash => {
                                    last_focus_hash = snap.element_hash;
                                    if !deliver_snapshot(&shared, &snap, &sink) {
                                        break;
                                    }
                                }
                                Err(_) => {
                                    let _ = bus.reconnect();
                                }
                                _ => {}
                            }
                        }
                    }
                    thread::sleep(Duration::from_millis(30));
                }
                if let Some((_, _, mut sub)) = active_sub.take() {
                    let _ = sub.stop_bounded();
                }
            })
            .map_err(|e| RuntimeError::EventSource(format!("AT-SPI2 worker spawn failed: {e}")))?;

        self.running = Some(Running { stop, thread });
        Ok(())
    }

    fn stop(&mut self) -> Result<(), RuntimeError> {
        if let Some(running) = self.running.take() {
            running.stop.store(true, Ordering::Release);
            let _ = running.thread.join();
        }
        Ok(())
    }

    fn is_active(&self) -> bool {
        self.running.is_some()
    }
}

impl Drop for AtspiEventSource {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
