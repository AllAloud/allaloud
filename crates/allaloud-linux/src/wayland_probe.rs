//! Read-only Wayland, compositor, and `xdg-desktop-portal` capability probe.
//!
//! Strictly read-only: queries environment variables, D-Bus `NameHasOwner`, and
//! `org.freedesktop.DBus.Introspectable.Introspect` within bounded timeouts.
//! NEVER requests privileged `/dev/uinput` access, NEVER overrides compositor
//! access controls, and NEVER activates global keyboard interception on Wayland.

use std::time::Duration;

use allaloud_linux_model::session::{
    classify_session, CompositorCompatibilityRow, LinuxSessionClassification, SessionEnvSnapshot,
    COMPOSITOR_COMPATIBILITY_MATRIX,
};
use serde::Serialize;

const PROBE_TIMEOUT: Duration = Duration::from_millis(600);

/// Observed read-only D-Bus & portal capabilities in the current Linux session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WaylandDbusCapabilities {
    pub session_bus_reachable: bool,
    pub atspi_bus_service_present: bool,
    pub a11y_keyboard_monitor_present: bool,
    pub portal_desktop_present: bool,
    pub portal_global_shortcuts: bool,
    pub portal_settings: bool,
    pub portal_notification: bool,
    pub portal_remote_desktop: bool,
    pub portal_input_capture: bool,
}

/// Complete, honest Wayland & X11 Linux capability assessment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WaylandCapabilityAssessment {
    pub classification: LinuxSessionClassification,
    pub dbus: WaylandDbusCapabilities,
    pub x11_vertical_slice_ready: bool,
    pub wayland_beta_ready: bool,
    pub ordinary_input_fail_open: bool,
    pub compatibility_matrix: Vec<CompositorCompatibilityRow>,
    pub notes: Vec<String>,
}

/// Capture current Linux session environment variables.
pub fn current_session_env() -> SessionEnvSnapshot {
    SessionEnvSnapshot {
        xdg_session_type: std::env::var("XDG_SESSION_TYPE").ok(),
        display: std::env::var("DISPLAY").ok(),
        wayland_display: std::env::var("WAYLAND_DISPLAY").ok(),
        xdg_current_desktop: std::env::var("XDG_CURRENT_DESKTOP").ok(),
        swaysock: std::env::var("SWAYSOCK").ok(),
        hyprland_signature: std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok(),
        kde_full_session: std::env::var("KDE_FULL_SESSION").ok(),
    }
}

fn name_has_owner(conn: &zbus::blocking::Connection, name: &str) -> bool {
    conn.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "NameHasOwner",
        &(name,),
    )
    .ok()
    .and_then(|r| r.body().deserialize::<bool>().ok())
    .unwrap_or(false)
}

fn introspect_xml(conn: &zbus::blocking::Connection, dest: &str, path: &str) -> Option<String> {
    let reply = conn
        .call_method(
            Some(dest),
            path,
            Some("org.freedesktop.DBus.Introspectable"),
            "Introspect",
            &(),
        )
        .ok()?;
    reply.body().deserialize::<String>().ok()
}

/// Run a non-invasive read-only probe of the current session's X11/Wayland
/// topology, AT-SPI2 bus, compositor `KeyboardMonitor`, and `xdg-desktop-portal`.
pub fn assess_wayland_and_session() -> WaylandCapabilityAssessment {
    assess_for_env(&current_session_env())
}

/// Run assessment for an explicit environment snapshot plus live read-only
/// D-Bus inspection.
pub fn assess_for_env(env: &SessionEnvSnapshot) -> WaylandCapabilityAssessment {
    let classification = classify_session(env);
    let mut dbus = WaylandDbusCapabilities {
        session_bus_reachable: false,
        atspi_bus_service_present: false,
        a11y_keyboard_monitor_present: false,
        portal_desktop_present: false,
        portal_global_shortcuts: false,
        portal_settings: false,
        portal_notification: false,
        portal_remote_desktop: false,
        portal_input_capture: false,
    };

    if let Ok(conn) = zbus::blocking::connection::Builder::session()
        .map(|b| b.method_timeout(PROBE_TIMEOUT))
        .and_then(|b| b.build())
    {
        dbus.session_bus_reachable = true;
        dbus.atspi_bus_service_present = name_has_owner(&conn, "org.a11y.Bus")
            || std::env::var_os("AT_SPI_BUS_ADDRESS").is_some();
        dbus.a11y_keyboard_monitor_present = name_has_owner(&conn, "org.freedesktop.a11y.Manager");
        dbus.portal_desktop_present = name_has_owner(&conn, "org.freedesktop.portal.Desktop");
        if dbus.portal_desktop_present {
            if let Some(xml) = introspect_xml(
                &conn,
                "org.freedesktop.portal.Desktop",
                "/org/freedesktop/portal/desktop",
            ) {
                dbus.portal_global_shortcuts =
                    xml.contains("org.freedesktop.portal.GlobalShortcuts");
                dbus.portal_settings = xml.contains("org.freedesktop.portal.Settings");
                dbus.portal_notification = xml.contains("org.freedesktop.portal.Notification");
                dbus.portal_remote_desktop = xml.contains("org.freedesktop.portal.RemoteDesktop");
                dbus.portal_input_capture = xml.contains("org.freedesktop.portal.InputCapture");
            }
        }
    }

    let mut notes = Vec::new();
    notes.push(classification.guidance.clone());
    if dbus.a11y_keyboard_monitor_present {
        notes.push(
            "org.freedesktop.a11y.Manager detected on session bus: Mutter/compositor access control restricts WatchKeyboard to allowlisted screen readers by default; AllAloud never bypasses compositor access control."
                .into(),
        );
    } else {
        notes.push(
            "org.freedesktop.a11y.Manager (KeyboardMonitor) not present on session bus.".into(),
        );
    }
    if dbus.portal_global_shortcuts {
        notes.push(
            "xdg-desktop-portal GlobalShortcuts is present (discrete shortcuts only; does not provide dynamic screen-reader Browse-mode single-key consumption/replay)."
                .into(),
        );
    }
    notes.push(
        "Privileged /dev/uinput or root key-interception workarounds are intentionally refused."
            .into(),
    );

    let x11_vertical_slice_ready =
        classification.can_activate_x11_keyboard() && dbus.atspi_bus_service_present;

    WaylandCapabilityAssessment {
        classification,
        dbus,
        x11_vertical_slice_ready,
        wayland_beta_ready: false,
        ordinary_input_fail_open: true,
        compatibility_matrix: COMPOSITOR_COMPATIBILITY_MATRIX.to_vec(),
        notes,
    }
}
