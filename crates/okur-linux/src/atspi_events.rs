//! Per-application zero-value metadata-only AT-SPI2 event subscriptions.
//!
//! Privacy & safety contract:
//! - Every subscription owns a dedicated `zbus::blocking::Connection` scoped
//!   strictly to the target application's AT-SPI2 D-Bus unique sender name(s).
//! - Event dispatch NEVER invokes `Accessible.Name`, `Accessible.Description`,
//!   `Text.GetText`, `Value.CurrentValue`, or copies `TextChanged.any_data`.
//! - Only content-free invalidation metadata (`bus_name`, `object_path`,
//!   `element_hash`, `kind`, `sequence`, `timestamp_ms`) is pushed into a
//!   bounded non-blocking `mpsc::SyncSender` channel.
//! - Retirement deregisters AT-SPI2 registry listeners, removes D-Bus match
//!   rules, flips an atomic stop flag, wakes the reader via `Peer.Ping`, and
//!   joins the thread boundedly.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use okur_runtime::lifecycle::LifecycleEventKind;
use zbus::blocking::fdo::DBusProxy;
use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::message::Type as MessageType;
use zbus::zvariant::OwnedValue;
use zbus::MatchRule;

use crate::atspi_bus::{connect_a11y_bus, object_fingerprint, AtspiBusClient};

const EVENT_INTERFACES: &[&str] = &[
    "org.a11y.atspi.Event.Object",
    "org.a11y.atspi.Event.Window",
    "org.a11y.atspi.Event.Focus",
    "org.a11y.atspi.Event.Document",
];

const REGISTERED_EVENTS: &[&str] = &["object:", "window:", "focus:", "document:"];

/// Content-free AT-SPI2 invalidation emitted by [`AtspiMetadataSubscription`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtspiMetadataEvent {
    pub subscription_id: u64,
    pub app_pid: u32,
    pub sender_bus: String,
    pub object_path: String,
    pub element_hash: u64,
    pub kind: LifecycleEventKind,
    pub sequence: u64,
    pub timestamp_ms: u64,
    pub dropped_before: u64,
}

#[derive(Clone, Copy)]
enum RegisterSignature {
    EventOnly,
    WithProperties,
}

struct RegistrationEntry {
    event: &'static str,
    app: Option<String>,
}

struct Registrations {
    entries: Vec<RegistrationEntry>,
    deregister_with_app: bool,
}

fn registry_proxy(conn: &Connection, iface: &str) -> Result<Proxy<'static>, String> {
    Proxy::new(
        conn,
        "org.a11y.atspi.Registry",
        "/org/a11y/atspi/registry",
        iface.to_owned(),
    )
    .map_err(|e| format!("AT-SPI registry proxy failed: {e}"))
}

fn in_arg_count(xml: &str, method: &str) -> Option<usize> {
    let needle = format!("<method name=\"{method}\"");
    let start = xml.find(&needle)?;
    let rest = xml.get(start..)?;
    let end = rest.find("</method>").unwrap_or(rest.len());
    let decl = rest.get(..end)?;
    Some(
        decl.matches("<arg ")
            .count()
            .saturating_sub(decl.matches("direction=\"out\"").count()),
    )
}

fn register_events(conn: &Connection, app_buses: &[String]) -> Result<Registrations, String> {
    let xml: String = registry_proxy(conn, "org.freedesktop.DBus.Introspectable")?
        .call("Introspect", &())
        .map_err(|e| format!("AT-SPI registry introspect failed: {e}"))?;
    let reg_args = in_arg_count(&xml, "RegisterEvent").unwrap_or(1);
    let sig = if reg_args >= 3 {
        RegisterSignature::WithProperties
    } else {
        RegisterSignature::EventOnly
    };
    let deregister_with_app = in_arg_count(&xml, "DeregisterEvent").is_some_and(|n| n >= 2);
    let registry = registry_proxy(conn, "org.a11y.atspi.Registry")?;
    let apps: Vec<Option<&str>> = match sig {
        RegisterSignature::EventOnly => vec![None],
        RegisterSignature::WithProperties => app_buses.iter().map(|b| Some(b.as_str())).collect(),
    };
    let mut done = Registrations {
        entries: Vec::new(),
        deregister_with_app,
    };
    for app in apps {
        for &event in REGISTERED_EVENTS {
            let reply = match app {
                None => registry.call_method("RegisterEvent", &(event,)),
                Some(bus) => {
                    registry.call_method("RegisterEvent", &(event, Vec::<String>::new(), bus))
                }
            };
            if let Err(e) = reply {
                deregister_events(conn, &done);
                return Err(format!("RegisterEvent({event}) failed: {e}"));
            }
            done.entries.push(RegistrationEntry {
                event,
                app: app.map(str::to_owned),
            });
        }
    }
    Ok(done)
}

fn deregister_events(conn: &Connection, regs: &Registrations) {
    let Ok(registry) = registry_proxy(conn, "org.a11y.atspi.Registry") else {
        return;
    };
    for entry in &regs.entries {
        let _ = match (&entry.app, regs.deregister_with_app) {
            (Some(app), true) => registry.call_method("DeregisterEvent", &(entry.event, app)),
            _ => registry.call_method("DeregisterEvent", &(entry.event,)),
        };
    }
}

fn ping_bus(conn: &Connection) {
    let _ = conn.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus.Peer"),
        "Ping",
        &(),
    );
}

/// Extract ONLY the non-content event detail string and `detail1` integer from
/// an AT-SPI2 signal body. Never decodes or retains `any_data` strings.
fn signal_detail_only(msg: &zbus::Message) -> Option<(String, i32)> {
    let body = msg.body();
    let sig = body.signature().to_string_no_parens();
    match sig.as_str() {
        "siiva{sv}" => {
            let (detail, detail1, _d2, _any, _props): (
                String,
                i32,
                i32,
                OwnedValue,
                std::collections::HashMap<String, OwnedValue>,
            ) = body.deserialize().ok()?;
            Some((detail, detail1))
        }
        "siiv(so)" => {
            let (detail, detail1, _d2, _any, _app): (
                String,
                i32,
                i32,
                OwnedValue,
                (String, zbus::zvariant::OwnedObjectPath),
            ) = body.deserialize().ok()?;
            Some((detail, detail1))
        }
        _ => None,
    }
}

/// Map AT-SPI2 signal `(interface, member, detail, detail1)` into AllAloud's
/// metadata invalidation kind without touching any content payload.
pub fn map_atspi_signal_kind(
    iface: &str,
    member: &str,
    detail: &str,
    detail1: i32,
) -> Option<LifecycleEventKind> {
    let d_lower = detail.to_ascii_lowercase();
    match (iface, member) {
        ("org.a11y.atspi.Event.Focus", "Focus") => Some(LifecycleEventKind::FocusChanged),
        ("org.a11y.atspi.Event.Object", "StateChanged") if d_lower == "focused" && detail1 != 0 => {
            Some(LifecycleEventKind::FocusChanged)
        }
        ("org.a11y.atspi.Event.Object", "TextChanged") => Some(LifecycleEventKind::TextChanged),
        ("org.a11y.atspi.Event.Object", "TextCaretMoved") => Some(LifecycleEventKind::TextChanged),
        ("org.a11y.atspi.Event.Object", "TextSelectionChanged") => {
            Some(LifecycleEventKind::SelectionChanged)
        }
        ("org.a11y.atspi.Event.Object", "SelectionChanged") => {
            Some(LifecycleEventKind::SelectionChanged)
        }
        ("org.a11y.atspi.Event.Object", "PropertyChange")
            if d_lower.contains("accessible-name") =>
        {
            Some(LifecycleEventKind::NameChanged)
        }
        ("org.a11y.atspi.Event.Object", "PropertyChange")
            if d_lower.contains("accessible-value") =>
        {
            Some(LifecycleEventKind::ValueChanged)
        }
        ("org.a11y.atspi.Event.Object", "ChildrenChanged") => {
            Some(LifecycleEventKind::StructureChanged)
        }
        ("org.a11y.atspi.Event.Object", "Announcement") => {
            Some(LifecycleEventKind::StructureChanged)
        }
        ("org.a11y.atspi.Event.Window", "Create" | "Activate") => {
            Some(LifecycleEventKind::WindowOpened)
        }
        ("org.a11y.atspi.Event.Window", "Destroy" | "Deactivate") => {
            Some(LifecycleEventKind::WindowClosed)
        }
        ("org.a11y.atspi.Event.Document", "LoadComplete" | "Reload") => {
            Some(LifecycleEventKind::DocumentLoaded)
        }
        _ => None,
    }
}

/// Active per-application metadata-only AT-SPI2 subscription handle.
pub struct AtspiMetadataSubscription {
    conn: Connection,
    rules: Vec<MatchRule<'static>>,
    registrations: Registrations,
    stop: Arc<AtomicBool>,
    disconnected: Arc<AtomicBool>,
    dropped: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
}

impl AtspiMetadataSubscription {
    /// Start a sender-scoped metadata-only AT-SPI2 subscription for `app_pid`.
    pub fn start(
        subscription_id: u64,
        app_pid: u32,
        tx: mpsc::SyncSender<AtspiMetadataEvent>,
    ) -> Result<Self, String> {
        let lookup = AtspiBusClient::connect()?;
        let sender_buses: Vec<String> = lookup
            .find_apps_by_pid(app_pid)?
            .into_iter()
            .map(|a| a.bus_name)
            .collect();
        if sender_buses.is_empty() {
            return Err(format!(
                "no AT-SPI2 application bus found for PID {app_pid}"
            ));
        }

        let conn = connect_a11y_bus()?;
        let dbus = DBusProxy::new(&conn).map_err(|e| format!("DBusProxy failed: {e}"))?;
        let iter = MessageIterator::from(conn.clone());

        let mut rules = Vec::with_capacity(sender_buses.len() * EVENT_INTERFACES.len());
        for sender in &sender_buses {
            for &iface in EVENT_INTERFACES {
                let rule = MatchRule::builder()
                    .msg_type(MessageType::Signal)
                    .sender(sender.clone())
                    .map_err(|e| format!("invalid sender match rule: {e}"))?
                    .interface(iface.to_owned())
                    .map_err(|e| format!("invalid interface match rule: {e}"))?
                    .build();
                if let Err(e) = dbus.add_match_rule(rule.clone()) {
                    for added in &rules {
                        let _ = dbus.remove_match_rule(added.clone());
                    }
                    return Err(format!("add_match_rule failed: {e}"));
                }
                rules.push(rule);
            }
        }

        let registrations = match register_events(&conn, &sender_buses) {
            Ok(regs) => regs,
            Err(e) => {
                for added in &rules {
                    let _ = dbus.remove_match_rule(added.clone());
                }
                return Err(e);
            }
        };

        let stop = Arc::new(AtomicBool::new(false));
        let disconnected = Arc::new(AtomicBool::new(false));
        let dropped = Arc::new(AtomicU64::new(0));

        let stop_t = Arc::clone(&stop);
        let disc_t = Arc::clone(&disconnected);
        let drop_t = Arc::clone(&dropped);
        let started = Instant::now();
        let thread = thread::Builder::new()
            .name(format!("allaloud-atspi-sub-{subscription_id}"))
            .spawn(move || {
                let mut seq = 0u64;
                for msg in iter {
                    if stop_t.load(Ordering::Acquire) {
                        return;
                    }
                    let Ok(msg) = msg else {
                        continue;
                    };
                    let header = msg.header();
                    let Some(sender) = header.sender() else {
                        continue;
                    };
                    if !sender_buses.iter().any(|b| b == sender.as_str()) {
                        continue;
                    }
                    let (Some(iface), Some(member), Some(path)) =
                        (header.interface(), header.member(), header.path())
                    else {
                        continue;
                    };
                    let Some((detail, detail1)) = signal_detail_only(&msg) else {
                        continue;
                    };
                    let Some(kind) =
                        map_atspi_signal_kind(iface.as_str(), member.as_str(), &detail, detail1)
                    else {
                        continue;
                    };
                    seq = seq.saturating_add(1);
                    let path_str = path.to_string();
                    let sender_str = sender.as_str().to_owned();
                    let hash = object_fingerprint(&sender_str, &path_str);
                    let ts_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                    let ev = AtspiMetadataEvent {
                        subscription_id,
                        app_pid,
                        sender_bus: sender_str,
                        object_path: path_str,
                        element_hash: hash,
                        kind,
                        sequence: seq,
                        timestamp_ms: ts_ms,
                        dropped_before: drop_t.load(Ordering::Acquire),
                    };
                    match tx.try_send(ev) {
                        Ok(()) => {}
                        Err(mpsc::TrySendError::Full(_)) => {
                            drop_t.fetch_add(1, Ordering::AcqRel);
                        }
                        Err(mpsc::TrySendError::Disconnected(_)) => {
                            return;
                        }
                    }
                }
                if !stop_t.load(Ordering::Acquire) {
                    disc_t.store(true, Ordering::Release);
                }
            })
            .map_err(|e| format!("failed spawning AT-SPI subscription worker: {e}"))?;

        Ok(Self {
            conn,
            rules,
            registrations,
            stop,
            disconnected,
            dropped,
            thread: Some(thread),
        })
    }

    pub fn is_disconnected(&self) -> bool {
        self.disconnected.load(Ordering::Acquire)
    }

    pub fn dropped_count(&self) -> u64 {
        self.dropped.load(Ordering::Acquire)
    }

    /// Cleanly retire this subscription within bounded time.
    pub fn stop_bounded(&mut self) -> bool {
        self.stop.store(true, Ordering::Release);
        deregister_events(&self.conn, &self.registrations);
        if let Ok(dbus) = DBusProxy::new(&self.conn) {
            for rule in &self.rules {
                let _ = dbus.remove_match_rule(rule.clone());
            }
        }
        ping_bus(&self.conn);
        if let Some(handle) = self.thread.take() {
            let deadline = Instant::now() + Duration::from_millis(800);
            while !handle.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(5));
            }
            if handle.is_finished() {
                let _ = handle.join();
                return true;
            }
            return false;
        }
        true
    }
}

impl Drop for AtspiMetadataSubscription {
    fn drop(&mut self) {
        let _ = self.stop_bounded();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_atspi_signals_without_content_reads() {
        assert_eq!(
            map_atspi_signal_kind("org.a11y.atspi.Event.Object", "StateChanged", "focused", 1),
            Some(LifecycleEventKind::FocusChanged)
        );
        assert_eq!(
            map_atspi_signal_kind("org.a11y.atspi.Event.Object", "StateChanged", "focused", 0),
            None
        );
        assert_eq!(
            map_atspi_signal_kind(
                "org.a11y.atspi.Event.Object",
                "TextChanged",
                "insert:system",
                0
            ),
            Some(LifecycleEventKind::TextChanged)
        );
        assert_eq!(
            map_atspi_signal_kind("org.a11y.atspi.Event.Window", "Activate", "", 0),
            Some(LifecycleEventKind::WindowOpened)
        );
        assert_eq!(
            map_atspi_signal_kind("org.a11y.atspi.Event.Document", "LoadComplete", "", 0),
            Some(LifecycleEventKind::DocumentLoaded)
        );
    }
}
