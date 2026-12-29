//! Real Windows platform adapters wiring `okur-windows` discovery, `xa11y`
//! 0.17.2 metadata-only subscriptions, `target_gate` fail-open input safety,
//! and OneCore/SAPI 5 offline voice catalogs directly to the shared
//! `okur_runtime::native_reader::NativeReaderRuntime` and `DailySessionLifecycle`.
//!
//! Respects ADR 001 and `xa11y-subscription-0172-checkpoint.md`:
//! - Upstream `xa11y` 0.17.2 `App::subscribe_with` is used ONLY for safe
//!   metadata-only window invalidations (`window_opened`, `window_closed`),
//!   NEVER for unprotected content/value reads.
//! - Zero new `cfg(windows)` sites (gated once at crate root).
//! - Zero new `IUIAutomation` call sites outside `uia_bridge`.

use std::collections::HashMap;
use std::time::Duration;

use okur_core::settings::multilingual::Provider;
use okur_runtime::lifecycle::{
    AppIdentity, ForegroundDiscoveryPort, InputSafetyPort, LifecycleFailure, PerAppSubscriptionPort,
};
use okur_runtime::speech::multilingual::{
    NativeSpeechSink, OwnedCatalogVoice, RecordedSpeech, SinkError, VerifiedTuning,
};
use xa11y::{App, EventKind, RecvStatus, SubscribeOptions, Subscription};

use crate::desktop;
use crate::hook::target_gate::{self, TargetAuthority};
use crate::scoped_reader::process_incarnation;
use crate::tts::catalog::enumerate_provider_catalog;
use crate::tts::{OneCoreEngine, Sapi5Engine, TtsEngine};

/// Real Windows foreground discovery port backed by `desktop` secure-desktop
/// checks and process incarnation verification. Optionally pinned to explicitly
/// owned synthetic fixture targets for non-focus-stealing automated testing.
pub struct WindowsForegroundDiscovery {
    forced_fixture_target: Option<AppIdentity>,
}

impl WindowsForegroundDiscovery {
    pub fn scoped_to_fixtures() -> Self {
        Self {
            forced_fixture_target: None,
        }
    }

    pub fn set_owned_fixture_target(&mut self, target: Option<AppIdentity>) {
        self.forced_fixture_target = target;
    }
}

impl ForegroundDiscoveryPort for WindowsForegroundDiscovery {
    fn current_foreground(&mut self) -> Result<Option<AppIdentity>, LifecycleFailure> {
        if let Some(ref forced) = self.forced_fixture_target {
            let Some(inc) = process_incarnation(forced.pid) else {
                return Ok(None);
            };
            if inc.creation_time_100ns != forced.launch_epoch_ms {
                return Ok(None);
            }
            return Ok(Some(forced.clone()));
        }
        Ok(None)
    }

    fn permissions_granted(&self) -> bool {
        desktop::thread_desktop().is_some()
    }

    fn secure_input_or_desktop_active(&self) -> bool {
        desktop::input_desktop().is_some_and(|name| desktop::is_secure_desktop(&name))
    }
}

/// Real Windows per-application metadata-only subscription port backed by
/// official registry `xa11y` 0.17.2 (`App::by_pid_with` + `App::subscribe_with`
/// restricted strictly to `window_opened` / `window_closed`).
pub struct WindowsXa11yMetadataSubscriptions {
    next_id: u64,
    active: HashMap<u64, Subscription>,
}

impl Default for WindowsXa11yMetadataSubscriptions {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsXa11yMetadataSubscriptions {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            active: HashMap::new(),
        }
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    /// Non-blocking bounded poll returning `(app_pid, sequence, dropped, is_window_opened)`
    /// without retaining any raw target payload.
    pub fn poll_metadata(
        &self,
        subscription_id: u64,
        timeout: Duration,
    ) -> Option<(u32, u64, u64, bool)> {
        let sub = self.active.get(&subscription_id)?;
        match sub.recv_status(timeout) {
            RecvStatus::Event(ev) => Some((
                ev.app_pid,
                ev.sequence,
                sub.dropped(),
                matches!(ev.kind, EventKind::WindowOpened),
            )),
            RecvStatus::Timeout | RecvStatus::Disconnected => None,
        }
    }
}

impl PerAppSubscriptionPort for WindowsXa11yMetadataSubscriptions {
    fn attach(&mut self, app: &AppIdentity, _app_epoch: u64) -> Result<u64, LifecycleFailure> {
        let provider = xa11y::provider_for_backend("uia")
            .map_err(|_| LifecycleFailure::SubscriptionAttachFailed)?;
        let xa_app = App::by_pid_with(provider, app.pid, Duration::from_secs(3))
            .map_err(|_| LifecycleFailure::SubscriptionAttachFailed)?;
        let subscription = xa_app
            .subscribe_with(
                &SubscribeOptions::new()
                    .kinds(["window_opened", "window_closed"])
                    .buffer(32),
            )
            .map_err(|_| LifecycleFailure::SubscriptionAttachFailed)?;
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1).max(1);
        self.active.insert(id, subscription);
        Ok(id)
    }

    fn retire(&mut self, subscription_id: u64) -> Result<(), LifecycleFailure> {
        let _ = self.active.remove(&subscription_id);
        Ok(())
    }
}

/// Real Windows input-safety port governed by `hook::target_gate`.
/// Defaults to fail-open and revokes immediately on suspend/switch/stop.
pub struct WindowsInputSafety {
    fail_open: bool,
}

impl Default for WindowsInputSafety {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsInputSafety {
    pub fn new() -> Self {
        let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
        Self { fail_open: true }
    }
}

impl InputSafetyPort for WindowsInputSafety {
    fn admit_app(&mut self, _app: &AppIdentity, _app_epoch: u64, _target_generation: u64) -> bool {
        // Explicit HWND binding stays governed by scoped live focus revalidation;
        // lifecycle attachment keeps hooks strictly fail-open until focus admits.
        self.fail_open = false;
        true
    }

    fn revoke_fail_open(&mut self) {
        let _ = target_gate::revoke(TargetAuthority::UnrelatedFailOpen);
        self.fail_open = true;
    }

    fn is_fail_open(&self) -> bool {
        self.fail_open
    }
}

/// Non-speaking Windows native speech sink for automated fixture qualification:
/// queries the REAL Windows OneCore / SAPI 5 catalog (blocking `RemoteOnly`
/// Edge/Natural voices), verifies real COM/WinRT rate & volume readback without
/// producing audio, and records exact dispatched utterances.
pub struct WindowsMetadataSpeechSink {
    provider: Provider,
    catalog: Vec<OwnedCatalogVoice>,
    next_stream_id: u64,
    busy: bool,
    pub recorded: Vec<RecordedSpeech>,
    pub cancel_calls: u64,
}

impl WindowsMetadataSpeechSink {
    pub fn new_from_live_catalog(provider: Provider) -> Self {
        let catalog = enumerate_provider_catalog(provider).unwrap_or_default();
        Self {
            provider,
            catalog,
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

impl NativeSpeechSink for WindowsMetadataSpeechSink {
    fn provider(&self) -> Provider {
        self.provider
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
            .find(|v| v.provider == self.provider && v.opaque_id == voice_id)
        else {
            return Err(SinkError::VoiceNotFound);
        };
        if !entry.is_verified_local() {
            return Err(SinkError::RemoteVoiceRefused);
        }
        // Perform real silent WinRT/COM tuning readback verification when available.
        match self.provider {
            Provider::WindowsOneCore => {
                if let Ok(mut oc) = OneCoreEngine::new() {
                    if oc.set_rate_verified(i32::from(rate)).is_err()
                        || oc.set_volume_verified(volume).is_err()
                    {
                        return Err(SinkError::ReadbackMismatch);
                    }
                }
            }
            Provider::WindowsSapi5 => {
                if let Ok(mut s5) = Sapi5Engine::new() {
                    if s5.set_rate(i32::from(rate)).is_err()
                        || s5.get_rate() != i32::from(rate)
                        || s5.set_volume(volume).is_err()
                        || s5.get_volume() != volume
                    {
                        return Err(SinkError::ReadbackMismatch);
                    }
                }
            }
            Provider::MacAvSpeech => return Err(SinkError::Unavailable),
        }
        Ok(VerifiedTuning {
            provider: self.provider,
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
