//! Real macOS platform adapters wiring `okur-macos` AX/observer/tap/AVSpeech
//! primitives directly to the shared `okur_runtime::native_reader::NativeReaderRuntime`
//! and `DailySessionLifecycle` contracts.
//!
//! No global tap or audio is activated unless explicitly constructed and opted in.

use std::collections::HashMap;
use std::sync::{mpsc, Arc};

use okur_core::settings::multilingual::Provider;
use okur_runtime::lifecycle::{
    AppIdentity, ForegroundDiscoveryPort, InputSafetyPort, LifecycleFailure, PerAppSubscriptionPort,
};
use okur_runtime::speech::multilingual::{
    NativeSpeechSink, OwnedCatalogVoice, RecordedSpeech, SinkError, VerifiedTuning,
};

use crate::catalog::enumerate_native_catalog;
use crate::native::preflight;
use crate::reader_native::{
    app_launch_epoch_ms, frontmost_pid, voice_exists, AxNotification, ScopedAxObserver,
    TapAuthority,
};

/// Real macOS foreground discovery port backed by live bounded AX frontmost
/// queries, kernel `sysctl` process incarnation, and TCC/Secure-Input preflight.
/// Optionally constrained to a set of explicitly owned synthetic fixture PIDs
/// for automated qualification without inspecting arbitrary desktop apps.
pub struct MacForegroundDiscovery {
    scoped_pids: Option<Vec<i32>>,
    forced_fixture_target: Option<AppIdentity>,
}

impl MacForegroundDiscovery {
    pub fn live_desktop() -> Self {
        Self {
            scoped_pids: None,
            forced_fixture_target: None,
        }
    }

    /// Constrain discovery strictly to explicitly owned fixture PIDs so
    /// automated qualification never observes unrelated user applications.
    pub fn scoped_to_fixtures(pids: Vec<i32>) -> Self {
        Self {
            scoped_pids: Some(pids),
            forced_fixture_target: None,
        }
    }

    /// For non-focus-stealing fixture tests, explicitly select which owned
    /// fixture process is logically active without taking foreground focus.
    pub fn set_owned_fixture_target(&mut self, target: Option<AppIdentity>) {
        self.forced_fixture_target = target;
    }
}

impl ForegroundDiscoveryPort for MacForegroundDiscovery {
    fn current_foreground(&mut self) -> Result<Option<AppIdentity>, LifecycleFailure> {
        if let Some(ref forced) = self.forced_fixture_target {
            let pid = i32::try_from(forced.pid).map_err(|_| LifecycleFailure::DiscoveryFailed)?;
            let Some(live_epoch) = app_launch_epoch_ms(pid) else {
                return Ok(None);
            };
            if live_epoch != forced.launch_epoch_ms {
                return Ok(None);
            }
            return Ok(Some(forced.clone()));
        }
        let Some(pid) = frontmost_pid() else {
            return Ok(None);
        };
        if let Some(ref allowed) = self.scoped_pids {
            if !allowed.contains(&pid) {
                return Ok(None);
            }
        }
        let Some(launch_epoch_ms) = app_launch_epoch_ms(pid) else {
            return Ok(None);
        };
        let pid_u32 = u32::try_from(pid).map_err(|_| LifecycleFailure::DiscoveryFailed)?;
        Ok(Some(AppIdentity {
            pid: pid_u32,
            launch_epoch_ms,
            app_id: format!("macos-pid-{pid}"),
        }))
    }

    fn permissions_granted(&self) -> bool {
        preflight().accessibility
    }

    fn secure_input_or_desktop_active(&self) -> bool {
        preflight().secure_input
    }
}

/// Real per-application macOS `AXObserver` subscription port managed by
/// `DailySessionLifecycle`, delivering notifications into a bounded non-blocking
/// channel and retiring observers boundedly on app switch or shutdown.
pub struct MacPerAppSubscriptions {
    next_id: u64,
    tx: mpsc::SyncSender<AxNotification>,
    active: HashMap<u64, ScopedAxObserver>,
}

impl MacPerAppSubscriptions {
    pub fn new(tx: mpsc::SyncSender<AxNotification>) -> Self {
        Self {
            next_id: 1,
            tx,
            active: HashMap::new(),
        }
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }
}

impl PerAppSubscriptionPort for MacPerAppSubscriptions {
    fn attach(&mut self, app: &AppIdentity, _app_epoch: u64) -> Result<u64, LifecycleFailure> {
        let pid = i32::try_from(app.pid).map_err(|_| LifecycleFailure::SubscriptionAttachFailed)?;
        let observer = ScopedAxObserver::start(pid, self.tx.clone())
            .map_err(|_| LifecycleFailure::SubscriptionAttachFailed)?;
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1).max(1);
        self.active.insert(id, observer);
        Ok(id)
    }

    fn retire(&mut self, subscription_id: u64) -> Result<(), LifecycleFailure> {
        if let Some(observer) = self.active.remove(&subscription_id) {
            if !observer.stop_bounded() {
                return Err(LifecycleFailure::WorkerUnresponsive);
            }
        }
        Ok(())
    }
}

/// Real macOS keyboard input-safety port backed by `TapAuthority`.
/// Fails open immediately whenever revoked, suspended, switching, or stopped.
pub struct MacInputSafety {
    authority: Arc<TapAuthority>,
    fail_open: bool,
}

impl MacInputSafety {
    pub fn new(authority: Arc<TapAuthority>) -> Self {
        let _ = authority.revoke();
        Self {
            authority,
            fail_open: true,
        }
    }
}

impl InputSafetyPort for MacInputSafety {
    fn admit_app(&mut self, app: &AppIdentity, _app_epoch: u64, _target_generation: u64) -> bool {
        let Ok(pid) = i32::try_from(app.pid) else {
            self.revoke_fail_open();
            return false;
        };
        let _ = self.authority.admit(pid, app.launch_epoch_ms, 1);
        self.fail_open = false;
        true
    }

    fn revoke_fail_open(&mut self) {
        let _ = self.authority.revoke();
        self.fail_open = true;
    }

    fn is_fail_open(&self) -> bool {
        self.fail_open
    }
}

/// Non-speaking macOS native speech sink for automated fixture qualification:
/// queries the REAL installed `AVSpeechSynthesisVoice` catalog, verifies live
/// `voice_exists` + monotonic logical rate/volume mapping, and records exact
/// dispatched utterances without producing unsolicited audio.
pub struct MacMetadataSpeechSink {
    catalog: Vec<OwnedCatalogVoice>,
    next_stream_id: u64,
    busy: bool,
    pub recorded: Vec<RecordedSpeech>,
    pub cancel_calls: u64,
}

impl MacMetadataSpeechSink {
    pub fn new_from_live_catalog() -> Self {
        Self {
            catalog: enumerate_native_catalog(),
            next_stream_id: 1,
            busy: false,
            recorded: Vec::new(),
            cancel_calls: 0,
        }
    }

    pub fn mark_idle(&mut self) {
        self.busy = false;
    }

    pub fn last_stream(&self) -> Option<(u64, u64)> {
        self.recorded.last().map(|r| (r.output_epoch, r.stream_id))
    }
}

impl NativeSpeechSink for MacMetadataSpeechSink {
    fn provider(&self) -> Provider {
        Provider::MacAvSpeech
    }

    fn catalog(&self) -> Vec<OwnedCatalogVoice> {
        self.catalog.clone()
    }

    fn select_and_verify(
        &mut self,
        voice_id: &str,
        rate: i16,
        volume: u16,
    ) -> Result<VerifiedTuning, SinkError> {
        if !(-10..=10).contains(&rate) || volume > 100 {
            return Err(SinkError::TuningRejected);
        }
        let Some(entry) = self
            .catalog
            .iter()
            .find(|v| v.provider == Provider::MacAvSpeech && v.opaque_id == voice_id)
        else {
            return Err(SinkError::VoiceNotFound);
        };
        if !entry.is_verified_local() || !voice_exists(voice_id) {
            return Err(SinkError::VoiceNotFound);
        }
        Ok(VerifiedTuning {
            provider: Provider::MacAvSpeech,
            voice_id: entry.opaque_id.clone(),
            applied_rate: rate,
            applied_volume: volume,
        })
    }

    fn submit(
        &mut self,
        text: &str,
        voice_id: &str,
        rate: i16,
        volume: u16,
        interrupt: bool,
        output_epoch: u64,
        mark: Option<u64>,
    ) -> Result<u64, SinkError> {
        let stream_id = self.next_stream_id;
        self.next_stream_id = self.next_stream_id.saturating_add(1).max(1);
        self.busy = true;
        self.recorded.push(RecordedSpeech {
            stream_id,
            output_epoch,
            voice_id: voice_id.to_owned(),
            rate,
            volume,
            text: text.to_owned(),
            interrupt,
            mark,
        });
        Ok(stream_id)
    }

    fn cancel_active(&mut self) -> Result<(), SinkError> {
        self.busy = false;
        self.cancel_calls = self.cancel_calls.saturating_add(1);
        Ok(())
    }

    fn is_busy(&self) -> bool {
        self.busy
    }
}
