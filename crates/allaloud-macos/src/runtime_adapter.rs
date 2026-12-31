//! Real macOS platform adapters wiring `allaloud-macos` AX/observer/tap/AVSpeech
//! primitives directly to the shared `allaloud_runtime::native_reader::NativeReaderRuntime`
//! and `DailySessionLifecycle` contracts.
//!
//! Production paths use:
//! - [`MacForegroundDiscovery`] (live AX frontmost + kernel `sysctl` launch epoch + TCC/Secure-Input)
//! - [`MacPerAppSubscriptions`] (real bounded per-PID `ScopedAxObserver`)
//! - [`MacInputSafety`] (strictly verified focused-element `TapAuthority`, never hardcoded,
//!   querying live `TapAuthority::snapshot().admitted` rather than a stale boolean)
//! - [`MacAvSpeechSink`] (real persistent `AVSpeechSynthesizer` supporting both silent
//!   to-memory buffer synthesis `-writeUtterance:toBufferCallback:` and explicit opt-in
//!   live audible synthesis)
//!
//! No global tap or audible playback is activated unless explicitly constructed and opted in.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Instant;

use allaloud_core::settings::multilingual::Provider;
use allaloud_runtime::lifecycle::{
    AppIdentity, ForegroundDiscoveryPort, InputSafetyPort, LifecycleFailure, PerAppSubscriptionPort,
};
use allaloud_runtime::object_review::{
    ObjectReviewPort, ReviewError, ReviewMove, ReviewObject, ReviewObjectId,
};
use allaloud_runtime::speech::multilingual::{
    NativeCallback, NativeCallbackKind, NativeSpeechSink, OwnedCatalogVoice, RecordedSpeech,
    SinkError, VerifiedTuning,
};

use crate::catalog::enumerate_native_catalog;
use crate::native::preflight;
use crate::reader_native::{
    app_launch_epoch_ms, frontmost_pid, live_focus_identity, map_logical_rate_to_avspeech,
    map_logical_volume_to_avspeech, review_activate_object, review_clear, review_focused_object,
    review_step_object, voice_exists, AxNotification, NativeSpeechDriver, ReaderError,
    ScopedAxObserver, SpeechTuning, TapAuthority, WakeSignal,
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
    wake: Option<WakeSignal>,
    active: HashMap<u64, ScopedAxObserver>,
}

impl MacPerAppSubscriptions {
    pub fn new(tx: mpsc::SyncSender<AxNotification>) -> Self {
        Self::with_wake(tx, None)
    }

    pub fn with_wake(tx: mpsc::SyncSender<AxNotification>, wake: Option<WakeSignal>) -> Self {
        Self {
            next_id: 1,
            tx,
            wake,
            active: HashMap::new(),
        }
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    /// Check whether a live observer thread spontaneously exited or died.
    pub fn is_alive(&self, subscription_id: u64) -> bool {
        self.active
            .get(&subscription_id)
            .is_some_and(ScopedAxObserver::is_alive)
    }
}

impl PerAppSubscriptionPort for MacPerAppSubscriptions {
    fn attach(&mut self, app: &AppIdentity, _app_epoch: u64) -> Result<u64, LifecycleFailure> {
        let pid = i32::try_from(app.pid).map_err(|_| LifecycleFailure::SubscriptionAttachFailed)?;
        let observer = ScopedAxObserver::start_with_wake(pid, self.tx.clone(), self.wake.clone())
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

/// Real macOS keyboard input-safety port backed directly by [`TapAuthority`].
///
/// Guarantees:
/// - Never fabricates or hardcodes an `element_hash`.
/// - `is_fail_open()` always reads the live native gate (`!authority.snapshot().admitted`),
///   never a stale local boolean that could diverge from native tap state.
/// - Attaching an app revokes stale focus and stays strictly fail-open until a
///   non-zero, non-protected focused AX element is positively verified.
pub struct MacInputSafety {
    authority: Arc<TapAuthority>,
    scoped_app: Option<(i32, u64)>,
}

impl MacInputSafety {
    pub fn new(authority: Arc<TapAuthority>) -> Self {
        let _ = authority.revoke();
        Self {
            authority,
            scoped_app: None,
        }
    }

    pub fn authority(&self) -> &Arc<TapAuthority> {
        &self.authority
    }

    /// Directly verify whether the native tap gate currently admits the exact
    /// `(pid, launch_epoch_ms, element_hash)` tuple.
    pub fn verify_native_focus(
        &self,
        pid: i32,
        launch_epoch_ms: u64,
        element_hash: u64,
    ) -> Option<u64> {
        self.authority
            .verify_live(pid, launch_epoch_ms, element_hash)
    }
}

impl InputSafetyPort for MacInputSafety {
    fn admit_app(&mut self, app: &AppIdentity, _app_epoch: u64, target_generation: u64) -> bool {
        let Ok(pid) = i32::try_from(app.pid) else {
            self.revoke_fail_open();
            return false;
        };
        if pid <= 0 || app.launch_epoch_ms == 0 || target_generation == 0 {
            self.revoke_fail_open();
            return false;
        }
        // Revoke any previous application's focus authority first so cross-app
        // transitions cannot carry an old element hash forward.
        let _ = self.authority.revoke();
        self.scoped_app = Some((pid, app.launch_epoch_ms));

        // Attempt live focused-element admission only if the live foreground
        // non-protected AX focused element resolves right now; otherwise stay
        // safely fail-open until `admit_verified_focus` receives a real snapshot.
        if let Some(live_hash) = live_focus_identity(pid, app.launch_epoch_ms) {
            if live_hash != 0 {
                let gen = self.authority.admit(pid, app.launch_epoch_ms, live_hash);
                let snap = self.authority.snapshot();
                if !(snap.admitted
                    && snap.pid == pid
                    && snap.launch_epoch_ms == app.launch_epoch_ms
                    && snap.element_hash == live_hash
                    && snap.generation == gen
                    && gen != 0)
                {
                    let _ = self.authority.revoke();
                }
            }
        }
        true
    }

    fn admit_verified_focus(
        &mut self,
        app: &AppIdentity,
        _app_epoch: u64,
        target_generation: u64,
        focus_identity: u64,
    ) -> bool {
        let Ok(pid) = i32::try_from(app.pid) else {
            self.revoke_focus_fail_open();
            return false;
        };
        if pid <= 0
            || app.launch_epoch_ms == 0
            || target_generation == 0
            || focus_identity == 0
            || self.scoped_app != Some((pid, app.launch_epoch_ms))
        {
            self.revoke_focus_fail_open();
            return false;
        }
        let gen = self
            .authority
            .admit(pid, app.launch_epoch_ms, focus_identity);
        let snap = self.authority.snapshot();
        if snap.admitted
            && snap.pid == pid
            && snap.launch_epoch_ms == app.launch_epoch_ms
            && snap.element_hash == focus_identity
            && snap.generation == gen
            && gen != 0
        {
            true
        } else {
            let _ = self.authority.revoke();
            false
        }
    }

    fn revoke_focus_fail_open(&mut self) {
        let _ = self.authority.revoke();
    }

    fn revoke_fail_open(&mut self) {
        self.scoped_app = None;
        let _ = self.authority.revoke();
    }

    fn is_fail_open(&self) -> bool {
        !self.authority.snapshot().admitted
    }
}

/// Output mode for [`MacAvSpeechSink`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MacAvSpeechMode {
    /// Real native `AVSpeechSynthesizer -writeUtterance:toBufferCallback:` to
    /// memory buffers: verifies real voice selection, rate/volume readback,
    /// non-zero PCM rendering, and cancellation without emitting audible sound.
    SilentBufferQualification,
    /// Production isolated audio-capture output sink: runs the full native
    /// `AVSpeechSynthesizer` synthesis -> silence-trimmed PCM buffer delivery ->
    /// RMS waveform verification -> device-change/suspend/resume/recovery
    /// pipeline without emitting speaker audio (`human_audible_verified=false`).
    IsolatedAudioCapture,
    /// Real native `AVSpeechSynthesizer -speakUtterance:` audio output.
    /// Requires explicit owner authorization.
    LiveAudible,
}

/// Measured real native `AVSpeechSynthesizer` submission/first-PCM/first-output/
/// synthesis/buffer sample (strictly distinguished from in-process pipeline
/// latency and human-confirmed acoustic speech onset).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MacNativeSpeechSample {
    pub stream_id: u64,
    pub output_epoch: u64,
    pub voice_id: String,
    pub applied_rate_milli: u32,
    pub applied_volume_milli: u32,
    pub sample_rate: u32,
    pub pcm_frames: u64,
    pub pcm_bytes: u64,
    pub submit_us: u64,
    pub first_pcm_us: u64,
    pub first_output_buffer_us: u64,
    pub synth_us: u64,
    pub non_silent_frames: u64,
    pub rms_energy_milli: u32,
    pub chunks_delivered: u32,
    pub device_epoch: u64,
    pub human_audible_verified: bool,
}

/// Real production macOS [`NativeSpeechSink`] backed by a persistent native
/// `AVSpeechSynthesizer` (`NativeSpeechDriver`).
///
/// Engine initialization failure, invalid/missing voices, and failed synthesis
/// calls propagate explicitly as [`SinkError`] — never silently succeeding.
pub struct MacAvSpeechSink {
    mode: MacAvSpeechMode,
    driver: NativeSpeechDriver,
    catalog: Vec<OwnedCatalogVoice>,
    next_stream_id: u64,
    pending_callbacks: VecDeque<NativeCallback>,
    last_submitted: Option<(u64, u64)>,
    submitted_streams: u64,
    pub samples: Vec<MacNativeSpeechSample>,
    pub recorded: Vec<RecordedSpeech>,
    pub cancel_ack_samples_us: Vec<u64>,
    pub cancel_calls: u64,
}

impl MacAvSpeechSink {
    pub fn new(mode: MacAvSpeechMode) -> Result<Self, SinkError> {
        let driver = NativeSpeechDriver::start(None).map_err(|_| SinkError::Unavailable)?;
        let catalog = enumerate_native_catalog();
        Ok(Self {
            mode,
            driver,
            catalog,
            next_stream_id: 1,
            pending_callbacks: VecDeque::with_capacity(64),
            last_submitted: None,
            submitted_streams: 0,
            samples: Vec::new(),
            recorded: Vec::new(),
            cancel_ack_samples_us: Vec::new(),
            cancel_calls: 0,
        })
    }

    pub fn mode(&self) -> MacAvSpeechMode {
        self.mode
    }

    /// Attach a `WakeSignal` so `AVSpeechSynthesizerDelegate` completions wake
    /// the event-driven worker immediately (critical for low-jitter Say All).
    pub fn set_wake(&self, wake: WakeSignal) {
        self.driver.set_wake(wake);
    }

    /// Pop the next native lifecycle callback produced by real AVSpeech execution.
    pub fn pop_callback(&mut self) -> Option<NativeCallback> {
        if let Some(cb) = self.pending_callbacks.pop_front() {
            return Some(cb);
        }
        if self.mode == MacAvSpeechMode::LiveAudible {
            if let Some((kind, output_epoch, stream_id)) = self.driver.pop_live_event() {
                match kind {
                    1 => {
                        return Some(NativeCallback {
                            stream_id,
                            output_epoch,
                            kind: NativeCallbackKind::Started,
                        });
                    }
                    2 => {
                        self.pending_callbacks.push_back(NativeCallback {
                            stream_id,
                            output_epoch,
                            kind: NativeCallbackKind::BackingReleased,
                        });
                        return Some(NativeCallback {
                            stream_id,
                            output_epoch,
                            kind: NativeCallbackKind::Finished,
                        });
                    }
                    3 => {
                        self.pending_callbacks.push_back(NativeCallback {
                            stream_id,
                            output_epoch,
                            kind: NativeCallbackKind::BackingReleased,
                        });
                        return Some(NativeCallback {
                            stream_id,
                            output_epoch,
                            kind: NativeCallbackKind::Cancelled,
                        });
                    }
                    _ => {}
                }
            }
        }
        None
    }

    pub fn last_stream(&self) -> Option<(u64, u64)> {
        self.last_submitted
    }
    pub fn submitted_streams(&self) -> u64 {
        self.submitted_streams
    }

    pub fn shutdown(self) -> bool {
        self.driver.shutdown()
    }
}

impl NativeSpeechSink for MacAvSpeechSink {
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
        let vol_u8 = u8::try_from(volume).map_err(|_| SinkError::TuningRejected)?;
        self.driver.set_tuning(SpeechTuning {
            rate,
            volume: vol_u8,
        });
        // Verify AVSpeech rate/volume mapping bounds stay valid.
        let av_rate = map_logical_rate_to_avspeech(rate);
        let av_vol = map_logical_volume_to_avspeech(vol_u8);
        if !(0.0..=1.0).contains(&av_rate) || !(0.0..=1.0).contains(&av_vol) {
            return Err(SinkError::ReadbackMismatch);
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

        match self.mode {
            MacAvSpeechMode::SilentBufferQualification | MacAvSpeechMode::IsolatedAudioCapture => {
                let receipt = self
                    .driver
                    .synthesize_silent_buffer(text, voice_id, rate, volume, interrupt, 4000)
                    .map_err(|e| match e {
                        ReaderError::InvalidVoice => SinkError::VoiceNotFound,
                        ReaderError::Malformed => SinkError::TuningRejected,
                        _ => SinkError::SubmitFailed,
                    })?;
                allaloud_runtime::speech::multilingual::retain_native_sample(
                    &mut self.samples,
                    MacNativeSpeechSample {
                        stream_id,
                        output_epoch,
                        voice_id: receipt.voice_id,
                        applied_rate_milli: receipt.applied_rate_milli,
                        applied_volume_milli: receipt.applied_volume_milli,
                        sample_rate: receipt.sample_rate,
                        pcm_frames: receipt.pcm_frames,
                        pcm_bytes: receipt.pcm_bytes,
                        submit_us: receipt.submit_us,
                        first_pcm_us: receipt.first_pcm_us,
                        first_output_buffer_us: receipt.first_output_buffer_us,
                        synth_us: receipt.synth_us,
                        non_silent_frames: receipt.non_silent_frames,
                        rms_energy_milli: receipt.rms_energy_milli,
                        chunks_delivered: receipt.chunks_delivered,
                        device_epoch: receipt.device_epoch,
                        human_audible_verified: false,
                    },
                    self.mode == MacAvSpeechMode::LiveAudible,
                );
                self.pending_callbacks.push_back(NativeCallback {
                    stream_id,
                    output_epoch,
                    kind: NativeCallbackKind::Started,
                });
                self.pending_callbacks.push_back(NativeCallback {
                    stream_id,
                    output_epoch,
                    kind: NativeCallbackKind::Finished,
                });
                self.pending_callbacks.push_back(NativeCallback {
                    stream_id,
                    output_epoch,
                    kind: NativeCallbackKind::BackingReleased,
                });
            }
            MacAvSpeechMode::LiveAudible => {
                let t0 = Instant::now();
                let (applied_rate_milli, applied_volume_milli) = self
                    .driver
                    .speak_direct_with_voice(
                        text,
                        voice_id,
                        rate,
                        volume,
                        interrupt,
                        output_epoch,
                        stream_id,
                    )
                    .map_err(|e| match e {
                        ReaderError::InvalidVoice => SinkError::VoiceNotFound,
                        ReaderError::Malformed => SinkError::TuningRejected,
                        _ => SinkError::SubmitFailed,
                    })?;
                let submit_us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);
                allaloud_runtime::speech::multilingual::retain_native_sample(
                    &mut self.samples,
                    MacNativeSpeechSample {
                        stream_id,
                        output_epoch,
                        voice_id: voice_id.to_owned(),
                        applied_rate_milli,
                        applied_volume_milli,
                        sample_rate: 0,
                        pcm_frames: 0,
                        pcm_bytes: 0,
                        submit_us,
                        first_pcm_us: 0,
                        first_output_buffer_us: 0,
                        synth_us: 0,
                        non_silent_frames: 0,
                        rms_energy_milli: 0,
                        chunks_delivered: 0,
                        device_epoch: self.driver.device_epoch(),
                        human_audible_verified: false,
                    },
                    self.mode == MacAvSpeechMode::LiveAudible,
                );
            }
        }

        self.last_submitted = Some((output_epoch, stream_id));
        self.submitted_streams = self.submitted_streams.saturating_add(1);
        // Raw ordinary text is diagnostic-only, never a live session history.
        if self.mode != MacAvSpeechMode::LiveAudible {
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
        }
        Ok(stream_id)
    }

    fn cancel_active(&mut self) -> Result<(), SinkError> {
        let ack_us = self
            .driver
            .cancel_ack_us()
            .map_err(|_| SinkError::CancelFailed)?;
        self.pending_callbacks.clear();
        allaloud_runtime::speech::multilingual::retain_native_sample(
            &mut self.cancel_ack_samples_us,
            ack_us,
            self.mode == MacAvSpeechMode::LiveAudible,
        );
        self.cancel_calls = self.cancel_calls.saturating_add(1);
        Ok(())
    }

    fn is_busy(&self) -> bool {
        match self.mode {
            MacAvSpeechMode::SilentBufferQualification | MacAvSpeechMode::IsolatedAudioCapture => {
                !self.pending_callbacks.is_empty()
            }
            MacAvSpeechMode::LiveAudible => self.driver.has_pending_or_active(),
        }
    }

    fn suspend(&mut self) -> Result<(), SinkError> {
        self.pending_callbacks.clear();
        self.driver.suspend().map_err(|_| SinkError::CancelFailed)
    }

    fn resume(&mut self) -> Result<(), SinkError> {
        self.driver.resume().map_err(|_| SinkError::Unavailable)
    }

    fn on_audio_device_change(&mut self) -> Result<(), SinkError> {
        self.pending_callbacks.clear();
        self.driver
            .notify_device_change()
            .map_err(|_| SinkError::CancelFailed)
    }

    fn recover(&mut self) -> Result<(), SinkError> {
        self.pending_callbacks.clear();
        self.driver.recover().map_err(|_| SinkError::Unavailable)
    }

    fn device_epoch(&self) -> u64 {
        self.driver.device_epoch()
    }
}

/// Real bounded, pre-read-private macOS Accessibility (`AXUIElement`) adapter
/// implementing [`ObjectReviewPort`].
///
/// Steps strictly one relationship at a time (`Parent`, `FirstChild`,
/// `NextSibling`, `PrevSibling`, `NextObject`, `PrevObject`) without scanning
/// the entire accessibility tree, and refuses protected/secure elements before
/// reading any label, value, or description.
pub struct MacObjectReviewAdapter {
    require_foreground: bool,
    ax_reads: Option<Arc<AtomicU64>>,
}

impl MacObjectReviewAdapter {
    pub fn new(require_foreground: bool, ax_reads: Option<Arc<AtomicU64>>) -> Self {
        Self {
            require_foreground,
            ax_reads,
        }
    }

    pub fn clear_cache() {
        review_clear();
    }

    fn count_call(&self) {
        if let Some(ref c) = self.ax_reads {
            c.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl ObjectReviewPort for MacObjectReviewAdapter {
    fn focused_object(&mut self, app: &AppIdentity) -> Result<ReviewObject, ReviewError> {
        let pid = i32::try_from(app.pid).map_err(|_| ReviewError::NoTarget)?;
        self.count_call();
        review_focused_object(pid, app.launch_epoch_ms, self.require_foreground)
    }

    fn step(
        &mut self,
        app: &AppIdentity,
        from: &ReviewObjectId,
        direction: ReviewMove,
    ) -> Result<ReviewObject, ReviewError> {
        let pid = i32::try_from(app.pid).map_err(|_| ReviewError::NoTarget)?;
        if from.app_pid != app.pid || from.launch_epoch_ms != app.launch_epoch_ms {
            return Err(ReviewError::Stale);
        }
        self.count_call();
        review_step_object(
            pid,
            app.launch_epoch_ms,
            self.require_foreground,
            from.native_id,
            direction,
        )
    }

    fn activate(
        &mut self,
        app: &AppIdentity,
        target: &ReviewObjectId,
    ) -> Result<bool, ReviewError> {
        let pid = i32::try_from(app.pid).map_err(|_| ReviewError::NoTarget)?;
        if target.app_pid != app.pid || target.launch_epoch_ms != app.launch_epoch_ms {
            return Err(ReviewError::Stale);
        }
        self.count_call();
        review_activate_object(
            pid,
            app.launch_epoch_ms,
            self.require_foreground,
            target.native_id,
        )
    }
}

/// Strictly test-only non-speaking recording sink; never used by production
/// runtime entrypoints (which use [`MacAvSpeechSink`]).
#[cfg(test)]
pub struct MacMetadataSpeechSink {
    catalog: Vec<OwnedCatalogVoice>,
    next_stream_id: u64,
    busy: bool,
    pub recorded: Vec<RecordedSpeech>,
    pub cancel_calls: u64,
}

#[cfg(test)]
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
}

#[cfg(test)]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_input_safety_refuses_zero_hash_invalid_pid_and_tracks_live_gate() {
        let auth = Arc::new(TapAuthority::new());
        let mut safety = MacInputSafety::new(Arc::clone(&auth));
        assert!(safety.is_fail_open());

        let invalid_app = AppIdentity {
            pid: 0,
            launch_epoch_ms: 0,
            app_id: "invalid".into(),
        };
        assert!(!safety.admit_app(&invalid_app, 1, 1));
        assert!(safety.is_fail_open());

        let app = AppIdentity {
            pid: 99999,
            launch_epoch_ms: 123_456,
            app_id: "fixture-a".into(),
        };
        // Attaching an app whose focused AX element cannot be verified must NOT
        // fabricate element_hash = 1 or claim tap admission.
        assert!(safety.admit_app(&app, 1, 1));
        assert!(safety.is_fail_open());
        assert!(!auth.snapshot().admitted);

        // Zero focus hash is refused.
        assert!(!safety.admit_verified_focus(&app, 1, 1, 0));
        assert!(safety.is_fail_open());

        // Real non-zero verified focus hash admits the exact element.
        assert!(safety.admit_verified_focus(&app, 1, 1, 0xCAFE_1234));
        assert!(!safety.is_fail_open());
        let snap = auth.snapshot();
        assert!(snap.admitted);
        assert_eq!(snap.element_hash, 0xCAFE_1234);

        // External revocation on the native TapAuthority immediately reflects in is_fail_open().
        let _ = auth.revoke();
        assert!(safety.is_fail_open());

        // Wrong app identity cannot admit focus for another scoped app.
        let other = AppIdentity {
            pid: 99998,
            launch_epoch_ms: 123_456,
            app_id: "fixture-b".into(),
        };
        assert!(!safety.admit_verified_focus(&other, 1, 1, 0xBEEF));
        assert!(safety.is_fail_open());
    }

    #[test]
    fn mac_avspeech_sink_validates_local_voices_tuning_and_cancel_ack() {
        let Ok(mut sink) = MacAvSpeechSink::new(MacAvSpeechMode::SilentBufferQualification) else {
            return;
        };
        let catalog = sink.catalog();
        let Some(en) = catalog
            .iter()
            .find(|v| {
                v.is_verified_local()
                    && !v.is_novelty
                    && v.supported_language()
                        == Some(allaloud_core::settings::multilingual::Language::English)
            })
            .cloned()
        else {
            return;
        };

        // Invalid voice and out-of-range tuning must be refused explicitly, never silently accepted.
        assert_eq!(
            sink.select_and_verify("com.apple.voice.nonexistent.invalid", 0, 80),
            Err(SinkError::VoiceNotFound)
        );
        assert_eq!(
            sink.select_and_verify(&en.opaque_id, 25, 80),
            Err(SinkError::TuningRejected)
        );
        assert_eq!(
            sink.select_and_verify(&en.opaque_id, 0, 150),
            Err(SinkError::TuningRejected)
        );
        // Valid local voice selects cleanly with verified rate/volume mapping,
        // CoreAudio device-epoch tracking, suspend/resume, recovery, and cancel ack.
        let tuned = sink.select_and_verify(&en.opaque_id, 2, 75);
        assert!(tuned.is_ok());
        let epoch0 = sink.device_epoch();
        assert!(epoch0 >= 1);
        assert!(sink.on_audio_device_change().is_ok());
        assert!(sink.device_epoch() > epoch0);
        assert!(sink.suspend().is_ok());
        assert!(sink.resume().is_ok());
        assert!(sink.recover().is_ok());
        assert!(sink.cancel_active().is_ok());
        assert_eq!(sink.cancel_ack_samples_us.len(), 1);
        assert!(sink.shutdown());
    }
}
