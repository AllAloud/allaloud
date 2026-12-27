//! Windows supervised preflight only. This does not construct the ordinary
//! System, shared live host, hook, speech, settings folder or start options.
//! No user profile, native accessibility content or SPI screen-reader flag is
//! read or written by the preflight. An actual reader launch remains gated
//! on source admission of the isolated typed runtime and supervisor package.
use crate::preview_policy::{self, Facts};
use okur_core::settings::{Settings, Synthesizer, TypingEcho};
use okur_core::settings_layers::SettingsLayers;
use okur_windows::{desktop, elevation, instance};
use std::io::{self, IsTerminal, Write};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

const FRAME_WAIT: Duration = Duration::from_secs(5);

/// Construct the benign profile from compiled defaults, never a file, an
/// arbitrary settings path, current user settings, or application overrides.
fn isolated_profile() -> SettingsLayers {
    let mut settings = Settings {
        typing_echo: TypingEcho::None,
        read_page_on_load: false,
        visual_tracking: false,
        confirm_exit: false,
        ..Settings::default()
    };
    settings.voice.synthesizer = Synthesizer::NoSpeech;
    settings.voice.voice = None;
    SettingsLayers::with_global(&settings)
}

fn admit_native(require_active_input: bool) -> Result<(), &'static str> {
    let token = elevation::current();
    let station = desktop::window_station();
    let thread_desktop = desktop::thread_desktop();
    // A stop helper on Default can still signal after the input desktop changes.
    let input_desktop = require_active_input.then(desktop::input_desktop).flatten();
    Facts {
        session: desktop::session_id(),
        token_session: token.session_id,
        sid: token.sid.as_deref(),
        integrity: token.integrity,
        elevated: token.elevated,
        ui_access: token.ui_access,
        station: station.as_deref(),
        thread_desktop: thread_desktop.as_deref(),
        input_desktop: input_desktop.as_deref(),
    }
    .admit(require_active_input)
}

fn await_supervisor(expected: Vec<u8>) -> bool {
    if io::stdin().is_terminal() {
        return false;
    }
    let (tx, rx) = mpsc::sync_channel(1);
    // A broken supervisor that never closes its pipe must not hang startup.
    // On timeout the console command returns an error and its process exits;
    // no native reader, lock, callback or settings ownership has been created.
    if std::thread::Builder::new()
        .name("allaloud-preview-frame".into())
        .spawn(move || {
            let _ = tx.send(preview_policy::verify_frame(io::stdin().lock(), &expected));
        })
        .is_err()
    {
        return false;
    }
    rx.recv_timeout(FRAME_WAIT) == Ok(true)
}

/// Share the ordinary reader's mutex but never take over. The type ensures
/// the preview-specific stop endpoint retires before the desktop lease.
type PreviewLease = preview_policy::OrderedLease<instance::EmergencyStop, instance::InstanceLock>;

fn acquire(stop_name: &str) -> Result<(PreviewLease, mpsc::Receiver<()>), &'static str> {
    let (tx, rx) = mpsc::sync_channel(1);
    let lease = preview_policy::acquire_ordered(
        || admit_native(true),
        || {
            let desktop_name = desktop::thread_desktop().ok_or("desktop")?;
            instance::InstanceLock::acquire(&instance::lock_name(&desktop_name), Duration::ZERO)
                .ok_or("desktop-owned")
        },
        || {
            instance::EmergencyStop::start(
                stop_name,
                Duration::from_secs(12),
                move || {
                    let _ = tx.try_send(());
                },
                okur_windows::process::emergency_terminate_self,
            )
            .map_err(|_| "stop-endpoint")
        },
    )?;
    Ok((lease, rx))
}

fn receipt(line: &str) -> io::Result<()> {
    let mut out = io::stdout().lock();
    writeln!(out, "{line}")?;
    out.flush()
}

fn refuse(reason: &str) -> i32 {
    // Only static reason codes, never profile/desktop names or identity details.
    let _ = receipt(&format!(
        r#"{{"event":"supervised-preview","status":"refused","reason":"{reason}"}}"#
    ));
    1
}

/// Explicit, bounded, no-activation preflight for an external supervisor.
/// The launcher must independently attest child ownership and readiness;
/// sending the frame alone is not proof that any particular supervisor exists.
pub(crate) fn check(awaited: bool, hold_ms: u64, lease_id: &str) -> i32 {
    if !awaited || !preview_policy::valid_hold(hold_ms) {
        return refuse("explicit-opt-in");
    }
    let (Some(frame), Some(stop_name)) = (
        preview_policy::frame_for(lease_id),
        preview_policy::stop_name(lease_id),
    ) else {
        return refuse("lease-id");
    };
    if !await_supervisor(frame) {
        return refuse("supervisor-frame");
    }
    let (lease, rx) = match acquire(&stop_name) {
        Ok(admitted) => admitted,
        // The reasons are static codes, not token or desktop details.
        Err(reason) => return refuse(reason),
    };
    let _profile = isolated_profile();
    if receipt(r#"{"event":"supervised-preview","status":"ready","profile":"memory-only","hooks":false,"speech":false,"global_flag_touched":false}"#).is_err() {
        return 1;
    }
    let reason = match rx.recv_timeout(Duration::from_millis(hold_ms)) {
        Ok(()) => "stop-request",
        Err(RecvTimeoutError::Timeout) => "hold-deadline",
        Err(RecvTimeoutError::Disconnected) => return refuse("stop-lost"),
    };
    drop(lease);
    if receipt(&format!(
        r#"{{"event":"supervised-preview","status":"retired","reason":"{reason}"}}"#
    ))
    .is_err()
    {
        return 1;
    }
    0
}

/// Never falls back to the ordinary reader or a PID-based path.
pub(crate) fn stop(lease_id: &str) -> i32 {
    let Some(stop_name) = preview_policy::stop_name(lease_id) else {
        return refuse("lease-id");
    };
    if admit_native(false).is_err() {
        return refuse("stop-admission");
    }
    if instance::signal_stop(&stop_name).is_err() {
        return refuse("no-preview-endpoint");
    }
    if receipt(r#"{"event":"supervised-preview","status":"stop-requested"}"#).is_err() {
        return 1;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolated_profile_is_compiled_ephemeral_and_silent() {
        let profile = isolated_profile();
        assert!(profile.applications.is_empty());
        assert!(profile.sites.is_empty());
        assert!(profile.until_focus_moves.is_empty());
        assert!(profile.session.is_empty());
        let settings = profile.resolve(None, None);
        assert_eq!(settings.voice.synthesizer, Synthesizer::NoSpeech);
        assert_eq!(settings.voice.voice, None);
        assert_eq!(settings.typing_echo, TypingEcho::None);
        assert!(!settings.read_page_on_load);
        assert!(!settings.visual_tracking);
        assert!(!settings.confirm_exit);
    }

    #[test]
    fn preview_endpoint_cannot_target_ordinary_reader() {
        let name = preview_policy::stop_name("0123456789abcdef0123456789abcdef");
        assert_ne!(name, Some(instance::stop_event_name("Default")));
        assert_ne!(name, Some(instance::stop_event_name("Winlogon")));
    }
}
