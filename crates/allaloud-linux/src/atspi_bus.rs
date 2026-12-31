//! Direct in-process AT-SPI2 D-Bus adapter with strict two-phase pre-read
//! privacy classification, kernel `/proc/<pid>/stat` process incarnation,
//! bounded document/tree reading, semantic platform actions, and published
//! `xa11y-linux 0.17.2` compatibility verification.
//!
//! Why a minimal local adapter exists alongside unmodified `xa11y-linux 0.17.2`
//! (ADR 001): audit of published `xa11y-linux-0.17.2/src/events.rs:1524-1553`
//! and `src/atspi.rs:1562-1615` proved that upstream reads `Name` and
//! `Text.GetText(0, char_count)` even on password fields or when `GetState`
//! fails. This adapter strictly classifies `GetRole` + `GetState` (+ non-value
//! object attributes when text-like) BEFORE ever invoking `Name`,
//! `Description`, `Text`, or `Value`.

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::time::Duration;

use allaloud_core::aom::{AomNode, Role as AomRole};
use allaloud_core::event::{FocusEvent, TextContext};
use allaloud_linux_model::page::{atspi_to_web, state, AtspiNode};
pub use allaloud_linux_model::privacy::AtspiSensitivity;
use allaloud_linux_model::privacy::{
    classify_atspi_pre_read, resolve_role_name, should_check_privacy_attributes,
};
use allaloud_model::web::web_to_aom;
use serde::Serialize;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::OwnedObjectPath;

/// Bounded per-call timeout on D-Bus session and AT-SPI2 connections so a
/// hung application never wedges the reader or emergency stop path.
pub const ATSPI_METHOD_TIMEOUT: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, PartialEq, Eq)]
struct FocusCandidate {
    bus: String,
    path: String,
    sensitivity: AtspiSensitivity,
}

/// A selected deepest child can replace its focused ancestor, never a
/// different focused sibling. Ambiguous branches are not keyboard authority.
fn merge_focused_branches(
    selected: &mut Option<FocusCandidate>,
    other: Option<FocusCandidate>,
) -> Result<(), String> {
    if let Some(other) = other {
        if selected.is_some() {
            return Err("ambiguous focused AT-SPI branches".into());
        }
        *selected = Some(other);
    }
    Ok(())
}

/// Default node cap for bounded AT-SPI2 subtree and document reads.
pub const DEFAULT_MAX_TREE_NODES: usize = 2_500;

/// Root path of an AT-SPI2 application object.
pub const APP_ROOT_PATH: &str = "/org/a11y/atspi/accessible/root";

/// Read kernel process start time (`starttime`, field 22 of `/proc/<pid>/stat`)
/// as a non-zero incarnation identity to prevent PID-reuse aliasing.
pub fn process_launch_epoch_ms(pid: u32) -> Option<u64> {
    if pid == 0 {
        return None;
    }
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let close_paren = stat.rfind(')')?;
    let after = stat.get(close_paren + 1..)?.trim();
    // After `comm)`, field 3 is `state` (index 0 here), so field 22 (`starttime`)
    // is index 19.
    let start_ticks: u64 = after.split_whitespace().nth(19)?.parse().ok()?;
    if start_ticks == 0 {
        // Ensure a live PID always gets a non-zero epoch token (boot tick 0 -> 1).
        Some(1)
    } else {
        Some(start_ticks)
    }
}

/// Deterministic non-zero 64-bit fingerprint for an AT-SPI2 `(bus_name, path)` pair.
pub fn object_fingerprint(bus_name: &str, object_path: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bus_name
        .as_bytes()
        .iter()
        .chain(std::iter::once(&0xff))
        .chain(object_path.as_bytes())
    {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash.max(1)
}

/// Identified AT-SPI2 application on the accessibility bus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtspiAppHandle {
    pub pid: u32,
    pub launch_epoch_ms: u64,
    pub bus_name: String,
    pub app_name: String,
}

/// Pre-read-classified snapshot of one AT-SPI2 accessible object.
///
/// Whenever `sensitivity != AtspiSensitivity::Ordinary`, every content-bearing
/// field (`name`, `description`, `text`, `value`, `caret_offset`, `selection`)
/// is guaranteed `None` and was NEVER queried over D-Bus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafeAtspiSnapshot {
    pub bus_name: String,
    pub object_path: String,
    pub element_hash: u64,
    pub pid: u32,
    pub launch_epoch_ms: u64,
    pub sensitivity: AtspiSensitivity,
    pub role_num: u32,
    pub role_name: String,
    pub aom_role: AomRole,
    pub state_bits: u64,
    pub name: Option<String>,
    pub description: Option<String>,
    pub text: Option<String>,
    pub value: Option<String>,
    pub caret_offset: Option<usize>,
    pub selection: Option<(usize, usize)>,
    pub actions: Vec<String>,
}

impl SafeAtspiSnapshot {
    /// Convert into a shared [`FocusEvent`], guaranteeing zero content leakage
    /// when protected or unknown.
    pub fn to_focus_event(&self) -> FocusEvent {
        let mut fe = FocusEvent::new(self.aom_role.clone());
        if self.sensitivity.should_withhold_content() {
            fe.password = self.sensitivity == AtspiSensitivity::Protected;
            fe.content_denied = true;
            return fe;
        }
        fe.name = self.name.clone();
        fe.description = self.description.clone();
        fe.value = self.value.clone();
        fe.read_only = Some(has_bit(self.state_bits, state::READ_ONLY));
        fe.multi_line = has_bit(self.state_bits, state::MULTI_LINE);
        fe.states.focused = has_bit(self.state_bits, state::FOCUSED);
        fe.states.focusable = Some(has_bit(self.state_bits, state::FOCUSABLE));
        fe.states.pressed = has_bit(self.state_bits, state::PRESSED);
        fe.states.checked = matches!(self.aom_role, AomRole::CheckBox | AomRole::RadioButton)
            .then(|| has_bit(self.state_bits, state::CHECKED));
        fe.states.selected = has_bit(self.state_bits, state::SELECTABLE)
            .then(|| has_bit(self.state_bits, state::SELECTED));
        fe.states.expanded = has_bit(self.state_bits, state::EXPANDABLE)
            .then(|| has_bit(self.state_bits, state::EXPANDED));
        if let Some(ref text) = self.text {
            let caret = self.caret_offset.unwrap_or(0).min(text.chars().count());
            fe.text = Some(TextContext {
                text: text.clone(),
                caret,
                selection: self.selection,
                font: None,
                word: None,
                misspelled: Vec::new(),
                structure: None,
                line: None,
            });
        }
        fe
    }
}

/// Truthful outcome for a semantic AT-SPI2 platform action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionOutcome {
    Delivered,
    NotSupported,
    StaleTarget,
    RefusedProtected,
    Uncertain(String),
}

/// Result of exercising unmodified published crates.io `xa11y-linux = 0.17.2`
/// directly on a non-sensitive owned synthetic fixture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Xa11yUpstreamProbeReport {
    pub provider_connected: bool,
    pub total_apps_seen: usize,
    pub target_app_found: bool,
    pub target_children_count: usize,
    pub subscription_started_and_retired: bool,
    pub error: Option<String>,
}

fn has_bit(bits: u64, bit: u32) -> bool {
    1u64.checked_shl(bit).is_some_and(|m| (bits & m) != 0)
}

fn bits_from_words(words: &[u32]) -> u64 {
    let low = u64::from(words.first().copied().unwrap_or(0));
    let high = u64::from(words.get(1).copied().unwrap_or(0));
    low | (high << 32)
}

fn map_atspi_role_to_aom(role_name: &str) -> AomRole {
    match role_name.trim().to_ascii_lowercase().as_str() {
        "password text" | "entry" | "text" | "editbar" => AomRole::Edit,
        "push button" | "button" | "push button menu" | "toggle button" => AomRole::Button,
        "check box" | "check menu item" | "switch" => AomRole::CheckBox,
        "radio button" | "radio menu item" => AomRole::RadioButton,
        "combo box" | "spin button" => AomRole::ComboBox,
        "list" | "list box" => AomRole::List,
        "list item" => AomRole::ListItem,
        "menu" | "menu bar" => AomRole::MenuBar,
        "menu item" => AomRole::MenuItem,
        "table" => AomRole::Table,
        "table cell"
        | "table column header"
        | "column header"
        | "table row header"
        | "row header" => AomRole::TableCell,
        "table row" => AomRole::TableRow,
        "tree" | "tree table" => AomRole::Tree,
        "tree item" => AomRole::TreeItem,
        "heading" => AomRole::Heading { level: 2 },
        "link" => AomRole::Link { href: None },
        "document web" | "document frame" | "document text" | "document email" => AomRole::Document,
        "dialog" | "alert" => AomRole::Dialog,
        "slider" => AomRole::Slider,
        "progress bar" => AomRole::ProgressBar,
        "page tab" => AomRole::Tab,
        "page tab list" => AomRole::TabList,
        "label" | "static" | "paragraph" => AomRole::Text,
        _ => AomRole::Generic,
    }
}

/// Resolve the AT-SPI2 accessibility bus address from `AT_SPI_BUS_ADDRESS` (if
/// set in an isolated test environment) or from `org.a11y.Bus.GetAddress` on
/// the current D-Bus session bus.
pub fn resolve_a11y_bus_address() -> Result<String, String> {
    if let Ok(addr) = std::env::var("AT_SPI_BUS_ADDRESS") {
        if !addr.trim().is_empty() {
            return Ok(addr);
        }
    }
    let session = zbus::blocking::connection::Builder::session()
        .map(|b| b.method_timeout(ATSPI_METHOD_TIMEOUT))
        .and_then(|b| b.build())
        .map_err(|e| format!("session bus unavailable: {e}"))?;
    let reply = session
        .call_method(
            Some("org.a11y.Bus"),
            "/org/a11y/bus",
            Some("org.a11y.Bus"),
            "GetAddress",
            &(),
        )
        .map_err(|e| format!("org.a11y.Bus.GetAddress failed: {e}"))?;
    let addr: String = reply
        .body()
        .deserialize()
        .map_err(|e| format!("invalid AT-SPI bus address reply: {e}"))?;
    if addr.trim().is_empty() {
        return Err("org.a11y.Bus returned empty address".into());
    }
    Ok(addr)
}

/// Open a dedicated bounded-timeout blocking connection to the AT-SPI2 bus.
pub fn connect_a11y_bus() -> Result<Connection, String> {
    let address = resolve_a11y_bus_address()?;
    let parsed = zbus::Address::try_from(address.as_str())
        .map_err(|e| format!("invalid AT-SPI bus address: {e}"))?;
    zbus::blocking::connection::Builder::address(parsed)
        .map(|b| b.method_timeout(ATSPI_METHOD_TIMEOUT))
        .and_then(|b| b.build())
        .map_err(|e| format!("failed connecting to AT-SPI bus: {e}"))
}

/// Direct in-process AT-SPI2 client enforcing AllAloud's pre-read privacy and
/// PID-incarnation contracts.
pub struct AtspiBusClient {
    conn: Connection,
}

impl AtspiBusClient {
    pub fn connect() -> Result<Self, String> {
        Ok(Self {
            conn: connect_a11y_bus()?,
        })
    }

    pub fn reconnect(&mut self) -> Result<(), String> {
        self.conn = connect_a11y_bus()?;
        Ok(())
    }

    pub fn ping(&self) -> bool {
        self.conn
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus.Peer"),
                "Ping",
                &(),
            )
            .is_ok()
    }

    fn proxy(&self, bus: &str, path: &str, iface: &str) -> Result<Proxy<'_>, String> {
        zbus::blocking::proxy::Builder::<Proxy<'_>>::new(&self.conn)
            .destination(bus.to_owned())
            .and_then(|b| b.path(path.to_owned()))
            .and_then(|b| b.interface(iface.to_owned()))
            .map(|b| b.cache_properties(zbus::proxy::CacheProperties::No))
            .and_then(|b| b.build())
            .map_err(|e| format!("proxy {iface} on {bus}{path}: {e}"))
    }

    /// Resolve the Unix PID owning `bus_name` on the AT-SPI2 bus.
    pub fn bus_pid(&self, bus_name: &str) -> Option<u32> {
        let reply = self
            .conn
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "GetConnectionUnixProcessID",
                &(bus_name,),
            )
            .ok()?;
        reply.body().deserialize::<u32>().ok()
    }

    /// List accessible applications currently registered with `org.a11y.atspi.Registry`.
    pub fn list_apps(&self) -> Result<Vec<AtspiAppHandle>, String> {
        let registry = self.proxy(
            "org.a11y.atspi.Registry",
            APP_ROOT_PATH,
            "org.a11y.atspi.Accessible",
        )?;
        let reply = registry
            .call_method("GetChildren", &())
            .map_err(|e| format!("Registry.GetChildren failed: {e}"))?;
        let children: Vec<(String, OwnedObjectPath)> = reply
            .body()
            .deserialize()
            .map_err(|e| format!("Registry.GetChildren decode failed: {e}"))?;
        let mut apps = Vec::new();
        for (bus_name, path) in children {
            if bus_name.is_empty() {
                continue;
            }
            let Some(pid) = self.bus_pid(&bus_name) else {
                continue;
            };
            let Some(launch_epoch_ms) = process_launch_epoch_ms(pid) else {
                continue;
            };
            let app_name = self
                .proxy(&bus_name, path.as_str(), "org.a11y.atspi.Accessible")
                .ok()
                .and_then(|p| p.get_property::<String>("Name").ok())
                .unwrap_or_default();
            apps.push(AtspiAppHandle {
                pid,
                launch_epoch_ms,
                bus_name,
                app_name,
            });
        }
        Ok(apps)
    }

    /// Find all AT-SPI2 bus endpoints belonging to `pid` (and verify live incarnation).
    pub fn find_apps_by_pid(&self, pid: u32) -> Result<Vec<AtspiAppHandle>, String> {
        let Some(live_epoch) = process_launch_epoch_ms(pid) else {
            return Ok(Vec::new());
        };
        let apps = self.list_apps()?;
        Ok(apps
            .into_iter()
            .filter(|a| a.pid == pid && a.launch_epoch_ms == live_epoch)
            .collect())
    }

    fn get_role(&self, bus: &str, path: &str) -> Option<u32> {
        let proxy = self.proxy(bus, path, "org.a11y.atspi.Accessible").ok()?;
        let reply = proxy.call_method("GetRole", &()).ok()?;
        reply.body().deserialize::<u32>().ok()
    }

    fn get_role_name(&self, bus: &str, path: &str, role: Option<u32>) -> Option<String> {
        resolve_role_name(role, || {
            let proxy = self.proxy(bus, path, "org.a11y.atspi.Accessible").ok()?;
            let reply = proxy.call_method("GetRoleName", &()).ok()?;
            reply.body().deserialize::<String>().ok()
        })
    }

    fn get_state_bits(&self, bus: &str, path: &str) -> Option<u64> {
        let proxy = self.proxy(bus, path, "org.a11y.atspi.Accessible").ok()?;
        let reply = proxy.call_method("GetState", &()).ok()?;
        let words: Vec<u32> = reply.body().deserialize().ok()?;
        if words.is_empty() {
            return None;
        }
        Some(bits_from_words(&words))
    }

    fn get_attributes(&self, bus: &str, path: &str) -> Option<BTreeMap<String, String>> {
        let proxy = self.proxy(bus, path, "org.a11y.atspi.Accessible").ok()?;
        let reply = proxy.call_method("GetAttributes", &()).ok()?;
        reply.body().deserialize::<BTreeMap<String, String>>().ok()
    }

    fn get_interfaces(&self, bus: &str, path: &str) -> Vec<String> {
        self.proxy(bus, path, "org.a11y.atspi.Accessible")
            .ok()
            .and_then(|p| p.call_method("GetInterfaces", &()).ok())
            .and_then(|r| r.body().deserialize::<Vec<String>>().ok())
            .unwrap_or_default()
    }

    fn try_get_children(&self, bus: &str, path: &str) -> Option<Vec<(String, String)>> {
        let proxy = self.proxy(bus, path, "org.a11y.atspi.Accessible").ok()?;
        let reply = proxy.call_method("GetChildren", &()).ok()?;
        let raw = reply
            .body()
            .deserialize::<Vec<(String, OwnedObjectPath)>>()
            .ok()?;
        Some(
            raw.into_iter()
                .map(|(b, p)| (if b.is_empty() { bus.to_owned() } else { b }, p.to_string()))
                .collect(),
        )
    }

    fn get_children(&self, bus: &str, path: &str) -> Vec<(String, String)> {
        self.try_get_children(bus, path).unwrap_or_default()
    }

    /// Strict two-phase pre-read inspection of a single AT-SPI2 object.
    ///
    /// Phase 1 reads ONLY non-content metadata (`GetRole`, `GetState`, optional
    /// `GetRoleName`, and `GetAttributes` if text-like) and classifies sensitivity
    /// BEFORE any content getter (`Name`, `Description`, `Text`, `Value`) runs.
    pub fn inspect_object_pre_read(
        &self,
        bus: &str,
        path: &str,
        pid: u32,
        launch_epoch_ms: u64,
    ) -> Result<SafeAtspiSnapshot, String> {
        let Some(live_epoch) = process_launch_epoch_ms(pid) else {
            return Err("target process exited".into());
        };
        if live_epoch != launch_epoch_ms {
            return Err("target PID was reused (incarnation mismatch)".into());
        }

        // Phase 1: non-content metadata ONLY.
        let role_num = self.get_role(bus, path);
        let role_name = self.get_role_name(bus, path, role_num).unwrap_or_default();
        let state_bits = self.get_state_bits(bus, path);
        let attrs = if should_check_privacy_attributes(role_num, Some(&role_name))
            || state_bits.is_some_and(|bits| has_bit(bits, state::EDITABLE))
        {
            self.get_attributes(bus, path)
        } else {
            None
        };
        let sensitivity =
            classify_atspi_pre_read(role_num, Some(&role_name), state_bits, attrs.as_ref());
        let rn = role_num.unwrap_or(0);
        let aom_role = map_atspi_role_to_aom(&role_name);
        let element_hash = object_fingerprint(bus, path);

        // HARD PRIVACY BOUNDARY: protected or unknown controls NEVER touch
        // Name, Description, Text, Value, Caret, Selection, or Action getters.
        if sensitivity.should_withhold_content() {
            return Ok(SafeAtspiSnapshot {
                bus_name: bus.to_owned(),
                object_path: path.to_owned(),
                element_hash,
                pid,
                launch_epoch_ms,
                sensitivity,
                role_num: rn,
                role_name,
                aom_role,
                state_bits: state_bits.unwrap_or(0),
                name: None,
                description: None,
                text: None,
                value: None,
                caret_offset: None,
                selection: None,
                actions: Vec::new(),
            });
        }

        // Phase 2: positively verified Ordinary target only.
        let acc = self.proxy(bus, path, "org.a11y.atspi.Accessible")?;
        let name = acc
            .get_property::<String>("Name")
            .ok()
            .filter(|s| !s.is_empty());
        let description = acc
            .get_property::<String>("Description")
            .ok()
            .filter(|s| !s.is_empty());
        let ifaces = self.get_interfaces(bus, path);

        let mut text = None;
        let mut caret_offset = None;
        let mut selection = None;
        if ifaces.iter().any(|i| i == "org.a11y.atspi.Text") {
            if let Ok(tp) = self.proxy(bus, path, "org.a11y.atspi.Text") {
                if let Ok(count) = tp.get_property::<i32>("CharacterCount") {
                    let bounded = count.clamp(0, 65_536);
                    if bounded > 0 {
                        if let Ok(reply) = tp.call_method("GetText", &(0i32, bounded)) {
                            if let Ok(s) = reply.body().deserialize::<String>() {
                                text = Some(s);
                            }
                        }
                    } else {
                        text = Some(String::new());
                    }
                }
                if let Ok(c) = tp.get_property::<i32>("CaretOffset") {
                    caret_offset = usize::try_from(c).ok();
                }
                if let Ok(nsel) = tp
                    .call_method("GetNSelections", &())
                    .and_then(|r| r.body().deserialize::<i32>())
                {
                    if nsel > 0 {
                        if let Ok(reply) = tp.call_method("GetSelection", &(0i32,)) {
                            if let Ok((s, e)) = reply.body().deserialize::<(i32, i32)>() {
                                if let (Ok(su), Ok(eu)) = (usize::try_from(s), usize::try_from(e)) {
                                    if su < eu {
                                        selection = Some((su, eu));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let mut value = None;
        if ifaces.iter().any(|i| i == "org.a11y.atspi.Value") {
            if let Ok(vp) = self.proxy(bus, path, "org.a11y.atspi.Value") {
                if let Ok(v) = vp.get_property::<f64>("CurrentValue") {
                    value = Some(v.to_string());
                }
            }
        }

        let mut actions = Vec::new();
        if ifaces.iter().any(|i| i == "org.a11y.atspi.Action") {
            if let Ok(ap) = self.proxy(bus, path, "org.a11y.atspi.Action") {
                if let Ok(reply) = ap.call_method("GetActions", &()) {
                    if let Ok(rows) = reply.body().deserialize::<Vec<(String, String, String)>>() {
                        actions = rows.into_iter().map(|(act_name, _, _)| act_name).collect();
                    }
                }
            }
        }

        Ok(SafeAtspiSnapshot {
            bus_name: bus.to_owned(),
            object_path: path.to_owned(),
            element_hash,
            pid,
            launch_epoch_ms,
            sensitivity,
            role_num: rn,
            role_name,
            aom_role,
            state_bits: state_bits.unwrap_or(0),
            name,
            description,
            text,
            value,
            caret_offset,
            selection,
            actions,
        })
    }

    /// Resolve the same deepest, unambiguous focused object using only
    /// metadata before consuming a key. A focused ancestor is insufficient:
    /// WebKit can mark the scroll pane, document and password simultaneously.
    pub fn still_ordinary_focused(&self, bus: &str, path: &str, pid: u32, epoch: u64) -> bool {
        self.find_focus_candidate(pid, epoch, 256)
            .ok()
            .flatten()
            .is_some_and(|f| {
                f.bus == bus && f.path == path && f.sensitivity == AtspiSensitivity::Ordinary
            })
    }

    /// Find an actual document ancestor of the admitted focused object using
    /// only role and parent metadata. No arbitrary first document in another tab.
    pub fn document_ancestor(&self, focus: &SafeAtspiSnapshot) -> Option<(String, String)> {
        if focus.sensitivity != AtspiSensitivity::Ordinary
            || process_launch_epoch_ms(focus.pid) != Some(focus.launch_epoch_ms)
        {
            return None;
        }
        let mut bus = focus.bus_name.clone();
        let mut path = focus.object_path.clone();
        let mut document = None;
        for _ in 0..32 {
            let role = self.get_role_name(&bus, &path, self.get_role(&bus, &path))?;
            if matches!(
                role.to_ascii_lowercase().as_str(),
                "document web" | "document frame" | "document text"
            ) {
                document = Some((bus.clone(), path.clone()));
                break;
            }
            if path == APP_ROOT_PATH {
                break;
            }
            let proxy = self.proxy(&bus, &path, "org.a11y.atspi.Accessible").ok()?;
            let Ok((parent_bus, parent_path)) =
                proxy.get_property::<(String, OwnedObjectPath)>("Parent")
            else {
                break;
            };
            let parent_bus = if parent_bus.is_empty() {
                bus.clone()
            } else {
                parent_bus
            };
            let parent_path = parent_path.to_string();
            if parent_path == path
                || parent_path == "/org/a11y/atspi/null"
                || parent_bus != focus.bus_name
            {
                break;
            }
            bus = parent_bus;
            path = parent_path;
        }
        document
    }

    /// Traverse only metadata, bounded by nodes and depth. A provider may
    /// mark both a document and its actual focused child. The unique deepest
    /// child is authoritative, including a protected child. No content is read
    /// until the entire visited focus tree establishes a unique candidate.
    fn scan_focus_branch(
        &self,
        bus: &str,
        path: &str,
        remaining: &mut usize,
        depth: usize,
        seen: &mut HashSet<(String, String)>,
    ) -> Result<Option<FocusCandidate>, String> {
        if *remaining == 0 || depth > 64 || !seen.insert((bus.to_owned(), path.to_owned())) {
            return Err("focus tree exceeds bounds or repeats an object".into());
        }
        *remaining -= 1;
        let bits = self
            .get_state_bits(bus, path)
            .ok_or("missing focus state")?;
        // Child-list and state are metadata. A confirmed unfocused leaf
        // cannot be a focus candidate or conceal another focus, so avoid
        // redundant role/attribute round trips there. Never descend until
        // the parent's ordinary sensitivity has been established.
        let focused = has_bit(bits, state::FOCUSED);
        let children = if focused {
            None
        } else {
            let children = self
                .try_get_children(bus, path)
                .ok_or("unreadable focus children")?;
            if children.is_empty() {
                return Ok(None);
            }
            Some(children)
        };
        let role = self.get_role(bus, path);
        let name = self.get_role_name(bus, path, role).unwrap_or_default();
        let attrs = (should_check_privacy_attributes(role, Some(&name))
            || has_bit(bits, state::EDITABLE))
        .then(|| self.get_attributes(bus, path))
        .flatten();
        let sensitivity = classify_atspi_pre_read(role, Some(&name), Some(bits), attrs.as_ref());
        let own = has_bit(bits, state::FOCUSED).then(|| FocusCandidate {
            bus: bus.to_owned(),
            path: path.to_owned(),
            sensitivity,
        });
        // Never descend into protected or ambiguous content. Unknown ancestry
        // cannot establish unambiguous focus, even if another node is marked.
        if sensitivity == AtspiSensitivity::Unknown {
            return Err("unknown focus ancestry".into());
        }
        if sensitivity == AtspiSensitivity::Protected {
            // An unfocused protected container can conceal a focused
            // descendant. Do not descend, and do not let a different ordinary
            // ancestor/sibling become keyboard authority on that uncertainty.
            // Unfocused childless nodes already returned above.
            return own
                .map(Some)
                .ok_or_else(|| "protected focus ancestry".into());
        }
        let children = match children {
            Some(children) => children,
            None => self
                .try_get_children(bus, path)
                .ok_or("unreadable focus children")?,
        };
        let mut descendant = None;
        for (cbus, cpath) in children {
            merge_focused_branches(
                &mut descendant,
                self.scan_focus_branch(&cbus, &cpath, remaining, depth + 1, seen)?,
            )?;
        }
        Ok(descendant.or(own))
    }

    fn find_focus_candidate(
        &self,
        pid: u32,
        epoch: u64,
        max_nodes: usize,
    ) -> Result<Option<FocusCandidate>, String> {
        if process_launch_epoch_ms(pid) != Some(epoch) {
            return Err("target process incarnation mismatch".into());
        }
        let mut remaining = max_nodes.clamp(1, 5_000);
        let mut seen = HashSet::new();
        let mut candidate = None;
        for app in self.find_apps_by_pid(pid)? {
            merge_focused_branches(
                &mut candidate,
                self.scan_focus_branch(&app.bus_name, APP_ROOT_PATH, &mut remaining, 0, &mut seen)?,
            )?;
        }
        if process_launch_epoch_ms(pid) != Some(epoch) {
            return Err("target process incarnation changed".into());
        }
        Ok(candidate)
    }

    /// Locate actual deepest focused native control, then run the strict
    /// two-phase content admission only for that verified candidate.
    pub fn find_focused_in_pid(
        &self,
        pid: u32,
        launch_epoch_ms: u64,
        max_nodes: usize,
    ) -> Result<Option<SafeAtspiSnapshot>, String> {
        let Some(found) = self.find_focus_candidate(pid, launch_epoch_ms, max_nodes)? else {
            return Ok(None);
        };
        let snap = self.inspect_object_pre_read(&found.bus, &found.path, pid, launch_epoch_ms)?;
        if !has_bit(snap.state_bits, state::FOCUSED) || snap.sensitivity != found.sensitivity {
            return Ok(None);
        }
        Ok(Some(snap))
    }

    /// Locate the first AT-SPI2 object in `pid` matching any role number in
    /// `target_roles` using strictly non-content `GetRole` metadata calls.
    pub fn find_first_object_by_role_in_pid(
        &self,
        pid: u32,
        target_roles: &[u32],
        max_nodes: usize,
    ) -> Result<Option<(String, String)>, String> {
        let apps = self.find_apps_by_pid(pid)?;
        if apps.is_empty() {
            return Ok(None);
        }
        let limit = max_nodes.clamp(1, 5_000);
        let mut visited = 0usize;
        let mut queue = VecDeque::new();
        for app in apps {
            queue.push_back((app.bus_name, APP_ROOT_PATH.to_owned()));
        }
        while let Some((bus, path)) = queue.pop_front() {
            if visited >= limit {
                break;
            }
            visited += 1;
            if let Some(role) = self.get_role(&bus, &path) {
                if target_roles.contains(&role) {
                    return Ok(Some((bus, path)));
                }
            }
            for child in self.get_children(&bus, &path) {
                queue.push_back(child);
            }
        }
        Ok(None)
    }

    /// Read a bounded AT-SPI2 subtree into an [`AtspiNode`] while enforcing
    /// pre-read privacy on EVERY node (password/unknown nodes never read Name,
    /// Description, Text, or Value), then convert to shared [`AomNode`].
    pub fn read_bounded_aom_tree(
        &self,
        bus: &str,
        root_path: &str,
        pid: u32,
        launch_epoch_ms: u64,
        max_nodes: usize,
    ) -> Result<(AomNode, usize, usize), String> {
        let Some(live_epoch) = process_launch_epoch_ms(pid) else {
            return Err("target process exited".into());
        };
        if live_epoch != launch_epoch_ms {
            return Err("target PID incarnation mismatch".into());
        }
        let mut visited = 0usize;
        let mut protected_count = 0usize;
        let limit = max_nodes.clamp(1, 5_000);
        let tree = self.read_node_recursive(
            bus,
            root_path,
            0,
            40,
            limit,
            &mut visited,
            &mut protected_count,
        );
        let web = atspi_to_web(&tree);
        let aom = web_to_aom(&web);
        Ok((aom, visited, protected_count))
    }

    #[allow(clippy::too_many_arguments)]
    fn read_node_recursive(
        &self,
        bus: &str,
        path: &str,
        depth: usize,
        max_depth: usize,
        max_nodes: usize,
        visited: &mut usize,
        protected_count: &mut usize,
    ) -> AtspiNode {
        if *visited >= max_nodes || depth > max_depth {
            return AtspiNode::default();
        }
        *visited += 1;

        let role_num = self.get_role(bus, path);
        let role_name = self.get_role_name(bus, path, role_num).unwrap_or_default();
        let state_bits = self.get_state_bits(bus, path);
        let attrs = if should_check_privacy_attributes(role_num, Some(&role_name))
            || state_bits.is_some_and(|bits| has_bit(bits, state::EDITABLE))
        {
            self.get_attributes(bus, path)
        } else {
            None
        };
        let sens = classify_atspi_pre_read(role_num, Some(&role_name), state_bits, attrs.as_ref());
        if sens.should_withhold_content() {
            *protected_count += 1;
            return AtspiNode {
                role: if sens == AtspiSensitivity::Protected {
                    "password text".to_owned()
                } else {
                    "unknown".to_owned()
                },
                name: String::new(),
                attributes: BTreeMap::new(),
                states: state_bits.unwrap_or(0),
                text: None,
                text_attributes: BTreeMap::new(),
                description: None,
                path: path.to_owned(),
                relations: Vec::new(),
                uri: None,
                default_action: None,
                id: None,
                children: Vec::new(),
            };
        }

        let acc = self.proxy(bus, path, "org.a11y.atspi.Accessible").ok();
        let name = acc
            .as_ref()
            .and_then(|p| p.get_property::<String>("Name").ok())
            .unwrap_or_default();
        let description = acc
            .as_ref()
            .and_then(|p| p.get_property::<String>("Description").ok())
            .filter(|s| !s.is_empty());
        let mut attributes =
            attrs.unwrap_or_else(|| self.get_attributes(bus, path).unwrap_or_default());
        let ifaces = self.get_interfaces(bus, path);
        attributes.retain(|key, _| !key.starts_with("allaloud_atspi_"));
        attributes.insert(
            "allaloud_atspi_runtime_id".to_owned(),
            format!("atspi|{bus}|{path}"),
        );
        // Pre-read-safe AT-SPI2 semantic table metadata (queried ONLY on admitted
        // Ordinary nodes; never queried on Protected/Unknown controls).
        if ifaces.iter().any(|i| i == "org.a11y.atspi.Table") {
            if let Ok(tp) = self.proxy(bus, path, "org.a11y.atspi.Table") {
                if let Ok(rows) = tp.get_property::<i32>("NRows") {
                    if rows > 0 {
                        attributes
                            .entry("allaloud_atspi_rowcount".to_owned())
                            .or_insert_with(|| rows.to_string());
                    }
                }
                if let Ok(cols) = tp.get_property::<i32>("NColumns") {
                    if cols > 0 {
                        attributes
                            .entry("allaloud_atspi_colcount".to_owned())
                            .or_insert_with(|| cols.to_string());
                    }
                }
            }
        }
        if ifaces.iter().any(|i| i == "org.a11y.atspi.TableCell") {
            if let Ok(cp) = self.proxy(bus, path, "org.a11y.atspi.TableCell") {
                if let Ok((r, c)) = cp.get_property::<(i32, i32)>("Position") {
                    if let Some(r) = r.checked_add(1).filter(|&n| n > 0) {
                        attributes
                            .entry("allaloud_atspi_rowindex".to_owned())
                            .or_insert_with(|| r.to_string());
                    }
                    if let Some(c) = c.checked_add(1).filter(|&n| n > 0) {
                        attributes
                            .entry("allaloud_atspi_colindex".to_owned())
                            .or_insert_with(|| c.to_string());
                    }
                }
                if let Ok(rs) = cp.get_property::<i32>("RowSpan") {
                    if rs > 1 {
                        attributes
                            .entry("allaloud_atspi_rowspan".to_owned())
                            .or_insert_with(|| rs.to_string());
                    }
                }
                if let Ok(cs) = cp.get_property::<i32>("ColumnSpan") {
                    if cs > 1 {
                        attributes
                            .entry("allaloud_atspi_colspan".to_owned())
                            .or_insert_with(|| cs.to_string());
                    }
                }
            }
        }
        let text = if ifaces.iter().any(|i| i == "org.a11y.atspi.Text") {
            self.proxy(bus, path, "org.a11y.atspi.Text")
                .ok()
                .and_then(|tp| {
                    let count = tp
                        .get_property::<i32>("CharacterCount")
                        .ok()?
                        .clamp(0, 8192);
                    if count <= 0 {
                        return None;
                    }
                    tp.call_method("GetText", &(0i32, count))
                        .ok()?
                        .body()
                        .deserialize::<String>()
                        .ok()
                })
        } else {
            None
        };

        let mut children = Vec::new();
        if depth < max_depth && *visited < max_nodes {
            for (cbus, cpath) in self.get_children(bus, path) {
                if *visited >= max_nodes {
                    break;
                }
                children.push(self.read_node_recursive(
                    &cbus,
                    &cpath,
                    depth + 1,
                    max_depth,
                    max_nodes,
                    visited,
                    protected_count,
                ));
            }
        }

        AtspiNode {
            role: role_name.to_ascii_lowercase(),
            name,
            attributes,
            states: state_bits.unwrap_or(0),
            text,
            text_attributes: BTreeMap::new(),
            description,
            path: path.to_owned(),
            relations: Vec::new(),
            uri: None,
            default_action: None,
            id: None,
            children,
        }
    }

    // ── Semantic platform actions (never substituting synthetic input) ─────

    /// Verify an AT-SPI object is reachable from the exact live application's
    /// registered root. WebKitGTK uses a child renderer bus different from the
    /// UI process, so bus equality alone is not an ownership test. Traverse
    /// metadata only; never descend into a positively protected/unknown node.
    pub fn belongs_to_live_application(&self, bus: &str, path: &str, pid: u32, epoch: u64) -> bool {
        if process_launch_epoch_ms(pid) != Some(epoch) {
            return false;
        }
        let Ok(apps) = self.find_apps_by_pid(pid) else {
            return false;
        };
        let mut queue = VecDeque::new();
        for app in apps {
            queue.push_back((app.bus_name, APP_ROOT_PATH.to_owned()));
        }
        let mut seen = std::collections::HashSet::new();
        while let Some((name, object)) = queue.pop_front() {
            if !seen.insert((name.clone(), object.clone())) {
                continue;
            }
            if seen.len() > 2500 {
                return false;
            }
            // Target ownership is established by the reachable reference;
            // its own privacy classification is mandatory in the action gate.
            if name == bus && object == path {
                return true;
            }
            let role = self.get_role(&name, &object);
            let role_name = self.get_role_name(&name, &object, role).unwrap_or_default();
            let bits = self.get_state_bits(&name, &object);
            let attrs = (should_check_privacy_attributes(role, Some(&role_name))
                || bits.is_some_and(|b| has_bit(b, state::EDITABLE)))
            .then(|| self.get_attributes(&name, &object))
            .flatten();
            if classify_atspi_pre_read(role, Some(&role_name), bits, attrs.as_ref())
                != AtspiSensitivity::Ordinary
            {
                continue;
            }
            queue.extend(self.get_children(&name, &object));
        }
        false
    }

    fn verify_action_target(
        &self,
        bus: &str,
        path: &str,
        pid: u32,
        launch_epoch_ms: u64,
    ) -> Result<(), ActionOutcome> {
        let Some(live_epoch) = process_launch_epoch_ms(pid) else {
            return Err(ActionOutcome::StaleTarget);
        };
        if live_epoch != launch_epoch_ms
            || !self.belongs_to_live_application(bus, path, pid, launch_epoch_ms)
        {
            return Err(ActionOutcome::StaleTarget);
        }
        let role_num = self.get_role(bus, path);
        let role_name = self.get_role_name(bus, path, role_num).unwrap_or_default();
        let state_bits = self.get_state_bits(bus, path);
        let attrs = if should_check_privacy_attributes(role_num, Some(&role_name))
            || state_bits.is_some_and(|bits| has_bit(bits, state::EDITABLE))
        {
            self.get_attributes(bus, path)
        } else {
            None
        };
        match classify_atspi_pre_read(role_num, Some(&role_name), state_bits, attrs.as_ref()) {
            AtspiSensitivity::Ordinary => Ok(()),
            AtspiSensitivity::Protected => Err(ActionOutcome::RefusedProtected),
            AtspiSensitivity::Unknown => Err(ActionOutcome::StaleTarget),
        }
    }

    fn map_dbus_action_err(op: &str, err: zbus::Error) -> ActionOutcome {
        let text = err.to_string();
        if text.contains("NotSupported")
            || text.contains("UnknownMethod")
            || text.contains("UnknownInterface")
        {
            ActionOutcome::NotSupported
        } else {
            ActionOutcome::Uncertain(format!("{op} error: {text}"))
        }
    }

    /// Semantic `org.a11y.atspi.Component.GrabFocus`.
    pub fn grab_focus(
        &self,
        bus: &str,
        path: &str,
        pid: u32,
        launch_epoch_ms: u64,
    ) -> ActionOutcome {
        if let Err(out) = self.verify_action_target(bus, path, pid, launch_epoch_ms) {
            return out;
        }
        if !self
            .get_interfaces(bus, path)
            .iter()
            .any(|i| i == "org.a11y.atspi.Component")
        {
            return ActionOutcome::NotSupported;
        }
        let Ok(proxy) = self.proxy(bus, path, "org.a11y.atspi.Component") else {
            return ActionOutcome::NotSupported;
        };
        match proxy
            .call_method("GrabFocus", &())
            .and_then(|r| r.body().deserialize::<bool>())
        {
            Ok(true) => ActionOutcome::Delivered,
            Ok(false) => ActionOutcome::NotSupported,
            Err(e) => Self::map_dbus_action_err("GrabFocus", e),
        }
    }

    /// Semantic `org.a11y.atspi.Action.DoAction(index)`.
    pub fn do_action(
        &self,
        bus: &str,
        path: &str,
        pid: u32,
        launch_epoch_ms: u64,
        action_index: i32,
    ) -> ActionOutcome {
        if let Err(out) = self.verify_action_target(bus, path, pid, launch_epoch_ms) {
            return out;
        }
        if !self
            .get_interfaces(bus, path)
            .iter()
            .any(|i| i == "org.a11y.atspi.Action")
        {
            return ActionOutcome::NotSupported;
        }
        let Ok(proxy) = self.proxy(bus, path, "org.a11y.atspi.Action") else {
            return ActionOutcome::NotSupported;
        };
        match proxy
            .call_method("DoAction", &(action_index,))
            .and_then(|r| r.body().deserialize::<bool>())
        {
            Ok(true) => ActionOutcome::Delivered,
            Ok(false) => ActionOutcome::Uncertain("DoAction returned false".into()),
            Err(e) => Self::map_dbus_action_err("DoAction", e),
        }
    }

    /// Semantic `org.a11y.atspi.Text.SetCaretOffset(offset)`.
    pub fn set_caret_offset(
        &self,
        bus: &str,
        path: &str,
        pid: u32,
        launch_epoch_ms: u64,
        offset: i32,
    ) -> ActionOutcome {
        if let Err(out) = self.verify_action_target(bus, path, pid, launch_epoch_ms) {
            return out;
        }
        if !self
            .get_interfaces(bus, path)
            .iter()
            .any(|i| i == "org.a11y.atspi.Text")
        {
            return ActionOutcome::NotSupported;
        }
        let Ok(proxy) = self.proxy(bus, path, "org.a11y.atspi.Text") else {
            return ActionOutcome::NotSupported;
        };
        match proxy
            .call_method("SetCaretOffset", &(offset,))
            .and_then(|r| r.body().deserialize::<bool>())
        {
            Ok(true) => ActionOutcome::Delivered,
            Ok(false) => ActionOutcome::NotSupported,
            Err(e) => Self::map_dbus_action_err("SetCaretOffset", e),
        }
    }

    /// Semantic `org.a11y.atspi.Selection.SelectChild(index)`.
    pub fn select_child(
        &self,
        bus: &str,
        path: &str,
        pid: u32,
        launch_epoch_ms: u64,
        child_index: i32,
    ) -> ActionOutcome {
        if let Err(out) = self.verify_action_target(bus, path, pid, launch_epoch_ms) {
            return out;
        }
        if !self
            .get_interfaces(bus, path)
            .iter()
            .any(|i| i == "org.a11y.atspi.Selection")
        {
            return ActionOutcome::NotSupported;
        }
        let Ok(proxy) = self.proxy(bus, path, "org.a11y.atspi.Selection") else {
            return ActionOutcome::NotSupported;
        };
        match proxy
            .call_method("SelectChild", &(child_index,))
            .and_then(|r| r.body().deserialize::<bool>())
        {
            Ok(true) => ActionOutcome::Delivered,
            Ok(false) => ActionOutcome::NotSupported,
            Err(e) => Self::map_dbus_action_err("SelectChild", e),
        }
    }
}

/// Exercise unmodified published crates.io `xa11y-linux = 0.17.2` `LinuxProvider`
/// directly on a non-sensitive owned synthetic fixture PID to prove registry
/// compatibility continuously in Linux qualification.
pub fn verify_published_xa11y_linux(target_pid: u32) -> Xa11yUpstreamProbeReport {
    use xa11y_core::Provider as _;
    let provider = match xa11y_linux::LinuxProvider::new() {
        Ok(p) => p,
        Err(e) => {
            return Xa11yUpstreamProbeReport {
                provider_connected: false,
                total_apps_seen: 0,
                target_app_found: false,
                target_children_count: 0,
                subscription_started_and_retired: false,
                error: Some(format!("{e}")),
            };
        }
    };
    let apps = match provider.list_apps() {
        Ok(apps) => apps,
        Err(e) => {
            return Xa11yUpstreamProbeReport {
                provider_connected: true,
                total_apps_seen: 0,
                target_app_found: false,
                target_children_count: 0,
                subscription_started_and_retired: false,
                error: Some(format!("list_apps failed: {e}")),
            };
        }
    };
    let total_apps_seen = apps.len();
    let Some(target_app) = apps.into_iter().find(|a| a.pid == Some(target_pid)) else {
        return Xa11yUpstreamProbeReport {
            provider_connected: true,
            total_apps_seen,
            target_app_found: false,
            target_children_count: 0,
            subscription_started_and_retired: false,
            error: Some(format!("target PID {target_pid} not found via xa11y-linux")),
        };
    };
    let target_children_count = provider
        .get_children(Some(&target_app))
        .map_or(0, |children| children.len());
    // Verify per-PID subscription setup & bounded drop/cancel on non-sensitive target.
    let sub_ok = match provider.subscribe(&target_app) {
        Ok(sub) => {
            drop(sub);
            true
        }
        Err(_) => false,
    };
    Xa11yUpstreamProbeReport {
        provider_connected: true,
        total_apps_seen,
        target_app_found: true,
        target_children_count,
        subscription_started_and_retired: sub_ok,
        error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focused_ancestor_never_masks_protected_child_or_ambiguous_branch() {
        let ordinary = FocusCandidate {
            bus: ":1.2".into(),
            path: "/doc".into(),
            sensitivity: AtspiSensitivity::Ordinary,
        };
        let protected = FocusCandidate {
            bus: ":1.2".into(),
            path: "/pw".into(),
            sensitivity: AtspiSensitivity::Protected,
        };
        let mut child = None;
        assert!(merge_focused_branches(&mut child, Some(protected.clone())).is_ok());
        assert_eq!(child.clone().or(Some(ordinary.clone())), Some(protected));
        assert!(merge_focused_branches(&mut child, Some(ordinary)).is_err());
    }

    #[test]
    fn current_process_has_nonzero_incarnation_and_dead_pid_none() {
        let mine = process_launch_epoch_ms(std::process::id());
        assert!(mine.is_some_and(|t| t > 0));
        assert_eq!(process_launch_epoch_ms(0), None);
        assert_eq!(process_launch_epoch_ms(u32::MAX), None);
    }

    #[test]
    fn protected_and_unknown_snapshots_never_populate_focus_event_text() {
        let protected = SafeAtspiSnapshot {
            bus_name: ":1.99".into(),
            object_path: "/org/a11y/atspi/accessible/42".into(),
            element_hash: object_fingerprint(":1.99", "/org/a11y/atspi/accessible/42"),
            pid: 1234,
            launch_epoch_ms: 99,
            sensitivity: AtspiSensitivity::Protected,
            role_num: 40,
            role_name: "password text".into(),
            aom_role: AomRole::Edit,
            state_bits: 1 << state::FOCUSED,
            name: Some("should-never-leak".into()),
            description: Some("should-never-leak".into()),
            text: Some("should-never-leak".into()),
            value: Some("should-never-leak".into()),
            caret_offset: Some(3),
            selection: Some((0, 3)),
            actions: Vec::new(),
        };
        let fe = protected.to_focus_event();
        assert!(fe.password);
        assert!(fe.content_denied);
        assert!(fe.name.is_none());
        assert!(fe.description.is_none());
        assert!(fe.text.is_none());
        assert!(fe.value.is_none());
    }
}
