//! Portable Linux desktop session, Wayland compositor, and input-safety
//! capability classification.
//!
//! Pure data and environment classification logic shared across all OSes so
//! X11 vs Wayland vs mixed XWayland decisions and the compositor compatibility
//! matrix are deterministically testable everywhere without touching a live
//! display server.

use serde::{Deserialize, Serialize};

/// Detected Linux display-server topology.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesktopSessionKind {
    /// Pure X11 session (`DISPLAY` present, no `WAYLAND_DISPLAY`).
    X11,
    /// Pure Wayland session (`WAYLAND_DISPLAY` present, no `DISPLAY`).
    Wayland,
    /// Mixed Wayland + XWayland session (both `WAYLAND_DISPLAY` and `DISPLAY`).
    /// Never misclassified as pure X11 because X11 grabs cannot safely observe
    /// or protect native Wayland windows.
    MixedXWayland,
    /// No graphical display endpoint detected.
    Headless,
}

/// Identified Wayland compositor family (read-only environment hint).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaylandCompositor {
    GnomeMutter,
    KdeKwin,
    WlrootsSway,
    WlrootsHyprland,
    Cosmic,
    Weston,
    Unknown,
    NotWayland,
}

/// Safe keyboard-authority policy selected for the detected session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyboardAuthorityMode {
    /// X11 focus-bound fail-open XInput2 interception with independent
    /// emergency stop and 200 ms replay watchdog.
    X11ScopedFailOpen,
    /// Wayland/XWayland without an authorized compositor keyboard monitor:
    /// reader keyboard interception FAILS CLOSED while ordinary desktop
    /// keyboard input stays strictly FAIL-OPEN.
    WaylandFailClosedOrdinaryPassThrough,
    /// No graphical display: keyboard interception unavailable.
    HeadlessNoInput,
}

/// Snapshot of Linux session environment variables (for deterministic testing).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionEnvSnapshot {
    pub xdg_session_type: Option<String>,
    pub display: Option<String>,
    pub wayland_display: Option<String>,
    pub xdg_current_desktop: Option<String>,
    pub swaysock: Option<String>,
    pub hyprland_signature: Option<String>,
    pub kde_full_session: Option<String>,
}

/// Structured classification result for a Linux session environment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinuxSessionClassification {
    pub session_kind: DesktopSessionKind,
    pub compositor: WaylandCompositor,
    pub keyboard_mode: KeyboardAuthorityMode,
    pub x11_vertical_slice_supported: bool,
    pub wayland_global_interception_supported: bool,
    pub guidance: String,
}

impl LinuxSessionClassification {
    /// Whether AllAloud may activate its X11 focus-bound fail-open keyboard
    /// path in this session. Strictly false on Wayland, MixedXWayland, and
    /// Headless sessions.
    pub const fn can_activate_x11_keyboard(&self) -> bool {
        matches!(self.keyboard_mode, KeyboardAuthorityMode::X11ScopedFailOpen)
    }
}

/// One row of AllAloud's explicit Linux Wayland/X11 compositor compatibility matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CompositorCompatibilityRow {
    pub compositor: &'static str,
    pub atspi_support: &'static str,
    pub keyboard_interception: &'static str,
    pub portal_support: &'static str,
    pub beta_disposition: &'static str,
}

/// Authoritative compatibility matrix surfaced in diagnostics, Control Center
/// readiness notices, and Wayland assessment reports.
pub const COMPOSITOR_COMPATIBILITY_MATRIX: &[CompositorCompatibilityRow] = &[
    CompositorCompatibilityRow {
        compositor: "X11 (Xorg / Xvfb + EWMH WM)",
        atspi_support: "Supported (org.a11y.Bus D-Bus)",
        keyboard_interception: "Supported (focus-bound fail-open XInput2 + watchdog + independent stop)",
        portal_support: "N/A (direct X11 + D-Bus Notifications)",
        beta_disposition: "Supervised Private-Beta Vertical Slice",
    },
    CompositorCompatibilityRow {
        compositor: "GNOME Shell / Mutter (Wayland)",
        atspi_support: "Supported (AT-SPI2 D-Bus)",
        keyboard_interception: "Compositor-restricted (org.freedesktop.a11y.KeyboardMonitor requires allowlist/consent; third-party refused by default)",
        portal_support: "Settings, Notification, GlobalShortcuts (discrete shortcuts only)",
        beta_disposition: "HOLD (AT-SPI/speech/Control Center only; keyboard fails closed / ordinary input fail-open)",
    },
    CompositorCompatibilityRow {
        compositor: "KDE Plasma / KWin (Wayland)",
        atspi_support: "Supported (AT-SPI2 D-Bus)",
        keyboard_interception: "Limited (KeyboardMonitor evolving; GlobalShortcuts is discrete shortcuts only, not dynamic single-key browse routing)",
        portal_support: "Settings, Notification, GlobalShortcuts",
        beta_disposition: "HOLD (fail closed for reader interception; ordinary input fail-open)",
    },
    CompositorCompatibilityRow {
        compositor: "wlroots (Sway / Hyprland) & COSMIC",
        atspi_support: "Supported where apps enable AT-SPI2",
        keyboard_interception: "Unsupported without privileged /dev/uinput (explicitly refused by AllAloud safety policy)",
        portal_support: "Varies by compositor portal backend",
        beta_disposition: "HOLD / Unsupported for global keyboard interception",
    },
    CompositorCompatibilityRow {
        compositor: "Mixed Wayland + XWayland",
        atspi_support: "Supported across Wayland + XWayland apps",
        keyboard_interception: "X11 grabs see XWayland only; native Wayland windows unprotected -> refused",
        portal_support: "Host Wayland compositor portals",
        beta_disposition: "HOLD (never misclassified as pure X11; fail-open ordinary input)",
    },
];

fn non_empty(opt: &Option<String>) -> bool {
    opt.as_deref().is_some_and(|s| !s.trim().is_empty())
}

fn detect_compositor(env: &SessionEnvSnapshot, is_wayland: bool) -> WaylandCompositor {
    if !is_wayland {
        return WaylandCompositor::NotWayland;
    }
    if non_empty(&env.hyprland_signature) {
        return WaylandCompositor::WlrootsHyprland;
    }
    if non_empty(&env.swaysock) {
        return WaylandCompositor::WlrootsSway;
    }
    if non_empty(&env.kde_full_session) {
        return WaylandCompositor::KdeKwin;
    }
    let desktop = env
        .xdg_current_desktop
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase();
    if desktop.contains("gnome") || desktop.contains("ubuntu") {
        WaylandCompositor::GnomeMutter
    } else if desktop.contains("kde") || desktop.contains("plasma") {
        WaylandCompositor::KdeKwin
    } else if desktop.contains("sway") {
        WaylandCompositor::WlrootsSway
    } else if desktop.contains("hyprland") {
        WaylandCompositor::WlrootsHyprland
    } else if desktop.contains("cosmic") {
        WaylandCompositor::Cosmic
    } else if desktop.contains("weston") {
        WaylandCompositor::Weston
    } else {
        WaylandCompositor::Unknown
    }
}

/// Classify a Linux desktop session deterministically.
///
/// Safety rule: if `WAYLAND_DISPLAY` is live, the session is ALWAYS treated as
/// `Wayland` or `MixedXWayland` (even if `DISPLAY` is also exported for
/// XWayland). A stale `XDG_SESSION_TYPE=wayland` without `WAYLAND_DISPLAY`
/// while `DISPLAY` is live classifies as `X11`.
pub fn classify_session(env: &SessionEnvSnapshot) -> LinuxSessionClassification {
    let has_display = non_empty(&env.display);
    let has_wayland = non_empty(&env.wayland_display);
    let session_kind = match (has_display, has_wayland) {
        (true, false) => DesktopSessionKind::X11,
        (false, true) => DesktopSessionKind::Wayland,
        (true, true) => DesktopSessionKind::MixedXWayland,
        (false, false) => DesktopSessionKind::Headless,
    };
    let is_wayland = matches!(
        session_kind,
        DesktopSessionKind::Wayland | DesktopSessionKind::MixedXWayland
    );
    let compositor = detect_compositor(env, is_wayland);
    match session_kind {
        DesktopSessionKind::X11 => LinuxSessionClassification {
            session_kind,
            compositor,
            keyboard_mode: KeyboardAuthorityMode::X11ScopedFailOpen,
            x11_vertical_slice_supported: true,
            wayland_global_interception_supported: false,
            guidance: "Pure X11 session detected: focus-bound fail-open XInput2 keyboard safety and AT-SPI2 supported."
                .into(),
        },
        DesktopSessionKind::Wayland | DesktopSessionKind::MixedXWayland => {
            LinuxSessionClassification {
                session_kind,
                compositor,
                keyboard_mode: KeyboardAuthorityMode::WaylandFailClosedOrdinaryPassThrough,
                x11_vertical_slice_supported: false,
                wayland_global_interception_supported: false,
                guidance: format!(
                    "Wayland session ({compositor:?}) detected: safe global keyboard interception is not authorized by compositor; reader keyboard capture fails closed while ordinary desktop input remains fail-open. Use an X11 session for the supervised private-beta keyboard vertical slice."
                ),
            }
        }
        DesktopSessionKind::Headless => LinuxSessionClassification {
            session_kind,
            compositor,
            keyboard_mode: KeyboardAuthorityMode::HeadlessNoInput,
            x11_vertical_slice_supported: false,
            wayland_global_interception_supported: false,
            guidance: "No DISPLAY or WAYLAND_DISPLAY endpoint found; graphical reader activation is unavailable."
                .into(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pure_x11_enables_scoped_fail_open_keyboard() {
        let env = SessionEnvSnapshot {
            xdg_session_type: Some("x11".into()),
            display: Some(":99".into()),
            ..SessionEnvSnapshot::default()
        };
        let c = classify_session(&env);
        assert_eq!(c.session_kind, DesktopSessionKind::X11);
        assert_eq!(c.compositor, WaylandCompositor::NotWayland);
        assert!(c.can_activate_x11_keyboard());
        assert!(c.x11_vertical_slice_supported);
    }

    #[test]
    fn mixed_wayland_and_xwayland_never_misclassifies_as_pure_x11() {
        let env = SessionEnvSnapshot {
            xdg_session_type: Some("wayland".into()),
            display: Some(":0".into()),
            wayland_display: Some("wayland-0".into()),
            xdg_current_desktop: Some("ubuntu:GNOME".into()),
            ..SessionEnvSnapshot::default()
        };
        let c = classify_session(&env);
        assert_eq!(c.session_kind, DesktopSessionKind::MixedXWayland);
        assert_eq!(c.compositor, WaylandCompositor::GnomeMutter);
        assert!(!c.can_activate_x11_keyboard());
        assert_eq!(
            c.keyboard_mode,
            KeyboardAuthorityMode::WaylandFailClosedOrdinaryPassThrough
        );
    }

    #[test]
    fn identifies_kde_sway_hyprland_cosmic_and_headless() {
        let kde = classify_session(&SessionEnvSnapshot {
            wayland_display: Some("wayland-0".into()),
            kde_full_session: Some("true".into()),
            ..SessionEnvSnapshot::default()
        });
        assert_eq!(kde.compositor, WaylandCompositor::KdeKwin);
        assert!(!kde.can_activate_x11_keyboard());

        let sway = classify_session(&SessionEnvSnapshot {
            wayland_display: Some("wayland-1".into()),
            swaysock: Some("/run/user/1000/sway-ipc.sock".into()),
            ..SessionEnvSnapshot::default()
        });
        assert_eq!(sway.compositor, WaylandCompositor::WlrootsSway);

        let hypr = classify_session(&SessionEnvSnapshot {
            wayland_display: Some("wayland-1".into()),
            hyprland_signature: Some("abc".into()),
            ..SessionEnvSnapshot::default()
        });
        assert_eq!(hypr.compositor, WaylandCompositor::WlrootsHyprland);

        let cosmic = classify_session(&SessionEnvSnapshot {
            wayland_display: Some("wayland-0".into()),
            xdg_current_desktop: Some("COSMIC".into()),
            ..SessionEnvSnapshot::default()
        });
        assert_eq!(cosmic.compositor, WaylandCompositor::Cosmic);

        let headless = classify_session(&SessionEnvSnapshot::default());
        assert_eq!(headless.session_kind, DesktopSessionKind::Headless);
        assert_eq!(
            headless.keyboard_mode,
            KeyboardAuthorityMode::HeadlessNoInput
        );
        assert!(!headless.can_activate_x11_keyboard());
    }

    #[test]
    fn compatibility_matrix_covers_major_compositors() {
        assert!(COMPOSITOR_COMPATIBILITY_MATRIX.len() >= 5);
        assert!(COMPOSITOR_COMPATIBILITY_MATRIX
            .iter()
            .any(|r| r.compositor.contains("GNOME")));
        assert!(COMPOSITOR_COMPATIBILITY_MATRIX
            .iter()
            .any(|r| r.compositor.contains("KDE")));
        assert!(COMPOSITOR_COMPATIBILITY_MATRIX
            .iter()
            .any(|r| r.compositor.contains("wlroots")));
    }
}
