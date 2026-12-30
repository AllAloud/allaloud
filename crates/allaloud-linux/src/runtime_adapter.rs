//! Real Linux platform adapters wiring `allaloud-linux` AT-SPI2/X11/SSIP
//! primitives directly into the single shared `allaloud_runtime::native_reader::NativeReaderRuntime`
//! and `DailySessionLifecycle`.
//!
//! Mirrors `allaloud-macos/src/runtime_adapter.rs` and `allaloud-windows/src/runtime_adapter.rs`
//! with identical fail-open safety, pre-read privacy, single-session ownership,
//! and zero duplicate runtime stacks.

use std::collections::HashMap;
use std::sync::{mpsc, Arc};

use allaloud_runtime::lifecycle::{
    AppIdentity, ForegroundDiscoveryPort, InputSafetyPort, LifecycleFailure, PerAppSubscriptionPort,
};

use crate::atspi_bus::{process_launch_epoch_ms, AtspiBusClient};
use crate::atspi_events::{AtspiMetadataEvent, AtspiMetadataSubscription};
use crate::wayland_probe::assess_wayland_and_session;
use crate::x11_safety::{query_x11_foreground, X11InputAuthority};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DiscoveryMode {
    LiveX11Desktop,
    ScopedFixtures,
}

/// Real Linux foreground discovery port backed by live X11 EWMH
/// (`_NET_ACTIVE_WINDOW` + `_NET_WM_PID`), `/proc/<pid>/stat` process
/// incarnation, and session/Wayland capability checks.
pub struct LinuxForegroundDiscovery {
    mode: DiscoveryMode,
    allowed_pids: Option<Vec<u32>>,
    forced_fixture_target: Option<AppIdentity>,
    last_window_xid: u32,
}

impl LinuxForegroundDiscovery {
    pub fn live_x11_desktop() -> Self {
        Self {
            mode: DiscoveryMode::LiveX11Desktop,
            allowed_pids: None,
            forced_fixture_target: None,
            last_window_xid: 0,
        }
    }

    /// Constrain discovery strictly to explicitly owned synthetic fixture PIDs
    /// so automated qualification never observes unrelated user applications.
    pub fn scoped_to_fixtures(allowed_pids: Vec<u32>) -> Self {
        Self {
            mode: DiscoveryMode::ScopedFixtures,
            allowed_pids: Some(allowed_pids),
            forced_fixture_target: None,
            last_window_xid: 0,
        }
    }

    /// Explicitly select an owned fixture target without stealing window focus.
    pub fn set_owned_fixture_target(&mut self, target: Option<AppIdentity>) {
        self.forced_fixture_target = target;
    }

    pub fn last_window_xid(&self) -> u32 {
        self.last_window_xid
    }
}

impl ForegroundDiscoveryPort for LinuxForegroundDiscovery {
    fn current_foreground(&mut self) -> Result<Option<AppIdentity>, LifecycleFailure> {
        if let Some(ref forced) = self.forced_fixture_target {
            if forced.pid == 0 || forced.launch_epoch_ms == 0 {
                return Ok(None);
            }
            let Some(live_epoch) = process_launch_epoch_ms(forced.pid) else {
                return Ok(None);
            };
            if live_epoch != forced.launch_epoch_ms {
                return Ok(None);
            }
            return Ok(Some(forced.clone()));
        }

        if self.mode == DiscoveryMode::ScopedFixtures
            && self.allowed_pids.as_ref().is_none_or(Vec::is_empty)
        {
            return Ok(None);
        }

        let assessment = assess_wayland_and_session();
        if !assessment.classification.can_activate_x11_keyboard() {
            self.last_window_xid = 0;
            return Ok(None);
        }

        let fg = query_x11_foreground().map_err(|_| LifecycleFailure::DiscoveryFailed)?;
        let Some(fg) = fg else {
            self.last_window_xid = 0;
            return Ok(None);
        };
        if let Some(ref allowed) = self.allowed_pids {
            if !allowed.contains(&fg.pid) {
                self.last_window_xid = 0;
                return Ok(None);
            }
        }
        self.last_window_xid = fg.window_xid;
        Ok(Some(AppIdentity {
            pid: fg.pid,
            launch_epoch_ms: fg.launch_epoch_ms,
            app_id: format!("linux-pid-{}", fg.pid),
        }))
    }

    fn permissions_granted(&self) -> bool {
        let assessment = assess_wayland_and_session();
        let bus_ok = assessment.dbus.atspi_bus_service_present || AtspiBusClient::connect().is_ok();
        match self.mode {
            DiscoveryMode::ScopedFixtures => bus_ok,
            DiscoveryMode::LiveX11Desktop => {
                bus_ok && assessment.classification.can_activate_x11_keyboard()
            }
        }
    }

    fn secure_input_or_desktop_active(&self) -> bool {
        let assessment = assess_wayland_and_session();
        match self.mode {
            DiscoveryMode::ScopedFixtures => false,
            DiscoveryMode::LiveX11Desktop => !assessment.classification.can_activate_x11_keyboard(),
        }
    }
}

/// Real per-application zero-value metadata-only AT-SPI2 subscription port
/// managed by `DailySessionLifecycle`.
pub struct LinuxPerAppSubscriptions {
    next_id: u64,
    tx: mpsc::SyncSender<AtspiMetadataEvent>,
    active: HashMap<u64, AtspiMetadataSubscription>,
}

impl LinuxPerAppSubscriptions {
    pub fn new(tx: mpsc::SyncSender<AtspiMetadataEvent>) -> Self {
        Self {
            next_id: 1,
            tx,
            active: HashMap::new(),
        }
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    pub fn is_disconnected(&self, subscription_id: u64) -> bool {
        self.active
            .get(&subscription_id)
            .is_none_or(AtspiMetadataSubscription::is_disconnected)
    }

    pub fn dropped_count(&self, subscription_id: u64) -> u64 {
        self.active
            .get(&subscription_id)
            .map_or(0, AtspiMetadataSubscription::dropped_count)
    }
}

impl PerAppSubscriptionPort for LinuxPerAppSubscriptions {
    fn attach(&mut self, app: &AppIdentity, _app_epoch: u64) -> Result<u64, LifecycleFailure> {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1).max(1);
        let sub = AtspiMetadataSubscription::start(id, app.pid, self.tx.clone())
            .map_err(|_| LifecycleFailure::SubscriptionAttachFailed)?;
        self.active.insert(id, sub);
        Ok(id)
    }

    fn retire(&mut self, subscription_id: u64) -> Result<(), LifecycleFailure> {
        if let Some(mut sub) = self.active.remove(&subscription_id) {
            if !sub.stop_bounded() {
                return Err(LifecycleFailure::WorkerUnresponsive);
            }
        }
        Ok(())
    }
}

/// Real Linux keyboard input-safety port backed directly by [`X11InputAuthority`].
///
/// Guarantees:
/// - Never fabricates an element hash on `admit_app`.
/// - `is_fail_open()` always reads live `authority.is_fail_open()`.
/// - Any unknown, protected, stale, or mismatched target revokes fail-open immediately.
pub struct LinuxInputSafety {
    authority: Arc<X11InputAuthority>,
    scoped_app: Option<(u32, u64)>,
    scoped_window_xid: u32,
}

impl LinuxInputSafety {
    pub fn new(authority: Arc<X11InputAuthority>) -> Self {
        let _ = authority.revoke_fail_open();
        Self {
            authority,
            scoped_app: None,
            scoped_window_xid: 0,
        }
    }

    pub fn authority(&self) -> &Arc<X11InputAuthority> {
        &self.authority
    }

    pub fn set_scoped_window_xid(&mut self, window_xid: u32) {
        self.scoped_window_xid = window_xid;
    }
}

impl InputSafetyPort for LinuxInputSafety {
    fn admit_app(&mut self, app: &AppIdentity, _app_epoch: u64, target_generation: u64) -> bool {
        if app.pid == 0 || app.launch_epoch_ms == 0 || target_generation == 0 {
            self.revoke_fail_open();
            return false;
        }
        let _ = self.authority.revoke_fail_open();
        self.scoped_app = Some((app.pid, app.launch_epoch_ms));
        true
    }

    fn admit_verified_focus(
        &mut self,
        app: &AppIdentity,
        _app_epoch: u64,
        target_generation: u64,
        focus_identity: u64,
    ) -> bool {
        if app.pid == 0
            || app.launch_epoch_ms == 0
            || target_generation == 0
            || focus_identity == 0
            || self.scoped_app != Some((app.pid, app.launch_epoch_ms))
        {
            self.revoke_focus_fail_open();
            return false;
        }
        let gen = self.authority.admit(
            app.pid,
            app.launch_epoch_ms,
            self.scoped_window_xid,
            focus_identity,
        );
        if gen != 0
            && self.authority.verify_live(
                app.pid,
                app.launch_epoch_ms,
                self.scoped_window_xid,
                focus_identity,
            ) == Some(gen)
        {
            true
        } else {
            let _ = self.authority.revoke_fail_open();
            false
        }
    }

    fn revoke_focus_fail_open(&mut self) {
        let _ = self.authority.revoke_fail_open();
    }

    fn revoke_fail_open(&mut self) {
        self.scoped_app = None;
        self.scoped_window_xid = 0;
        let _ = self.authority.revoke_fail_open();
    }

    fn is_fail_open(&self) -> bool {
        self.authority.is_fail_open()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_input_safety_starts_fail_open_and_rejects_unverified_or_wrong_app_focus() {
        let auth = Arc::new(X11InputAuthority::new());
        let mut safety = LinuxInputSafety::new(Arc::clone(&auth));
        assert!(safety.is_fail_open());

        let invalid = AppIdentity {
            pid: 0,
            launch_epoch_ms: 0,
            app_id: "invalid".into(),
        };
        assert!(!safety.admit_app(&invalid, 1, 1));
        assert!(safety.is_fail_open());

        let app = AppIdentity {
            pid: 12345,
            launch_epoch_ms: 9001,
            app_id: "fixture-a".into(),
        };
        assert!(safety.admit_app(&app, 1, 1));
        // Still fail-open until non-zero focus identity is verified!
        assert!(safety.is_fail_open());
        assert!(!safety.admit_verified_focus(&app, 1, 1, 0));
        assert!(safety.is_fail_open());

        assert!(safety.admit_verified_focus(&app, 1, 1, 0xFACE_0001));
        assert!(!safety.is_fail_open());

        // External emergency revoke immediately forces fail-open.
        let _ = auth.emergency_revoke();
        assert!(safety.is_fail_open());
        assert!(!safety.admit_verified_focus(&app, 1, 1, 0xFACE_0002));
        assert!(safety.is_fail_open());
    }
}
