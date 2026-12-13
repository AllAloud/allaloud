//! Explicit SAPI 5 stream qualification on the existing selected voice.
//! No change to ordinary SAPI or OneCore selection, no playback inference
//! from Speak return, GetStatus alone, or a latest untagged stream.
//! All native methods are called by the one original MTA worker.
mod controlled_stream;
use super::{endpoint, profile};
#[cfg(test)]
mod profile_owner_tests;
pub(crate) mod selected_owner;
use super::{Sapi5Engine, TtsEngine, TtsError, VoiceInfo};
use controlled_stream::{diagnose_endpoint, stage, ControlledStream};
use endpoint::EndpointIdentity;
use okur_core::settings::Synthesizer;
use okur_runtime::{
    speech::output_port::NativeTerminal,
    synthesizer::{NativeOperationIdentity, NativePlaybackControl},
    SynthesizerFactory,
};
use std::{
    sync::{Arc, Mutex, MutexGuard},
    thread::{self, ThreadId},
};
use windows::{
    core::{IUnknown, Interface, PCWSTR},
    Win32::{
        Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
        Media::Speech::{
            SPEI_END_INPUT_STREAM, SPEI_START_INPUT_STREAM, SPEVENT, SPEVENTSOURCEINFO, SPF_ASYNC,
            SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK, SPRS_DONE, SPRS_IS_SPEAKING, SPVOICESTATUS,
        },
        System::{Com::CoTaskMemFree, Threading::WaitForSingleObject},
    },
};

const UTF16_CAPACITY: usize = 513;
// sapi.h SPFEI_FLAGCHECK bits, plus START/END_INPUT_STREAM.
const INTEREST: u64 =
    (1 << 30) | (1 << 33) | (1 << SPEI_START_INPUT_STREAM.0) | (1 << SPEI_END_INPUT_STREAM.0);

// Query the provider's actual registered interest and pending count, not
// merely the successful setter return. This never reads event payloads.
fn event_source_info(engine: &Sapi5Engine) -> Result<SPEVENTSOURCEINFO, TtsError> {
    let mut info = SPEVENTSOURCEINFO::default();
    unsafe { engine.voice.GetInfo(&mut info) }.map_err(|e| stage("ISpEventSource::GetInfo", e))?;
    let expected = (1u64 << SPEI_START_INPUT_STREAM.0) | (1u64 << SPEI_END_INPUT_STREAM.0);
    if info.ullEventInterest & expected != expected || info.ullQueuedInterest & expected != expected
    {
        return Err(failure(format!(
            "native SAPI event interest mismatch: notify={:#x} queued={:#x}",
            info.ullEventInterest, info.ullQueuedInterest
        )));
    }
    Ok(info)
}

#[derive(Clone, Copy)]
struct Operation {
    identity: NativeOperationIdentity,
    stream: Option<u32>,
    purge_requested: bool,
    purge_last_status: Option<PurgeStatus>,
    started: bool,
    ended: bool,
    pcm_before: Option<u64>,
    active_stop_observed: bool,
}

#[derive(Clone, Copy, Debug)]
struct PurgeStatus {
    ended: bool,
    completion: bool,
    current: u32,
    queued: u32,
    running: u32,
    pending: u32,
    result: i32,
}

impl PurgeStatus {
    fn report(&self, phase: &str, original: Option<u32>) {
        eprintln!(
            "original SAPI {phase}: stream={original:?} ended={} current={} queued={} running={} completion_signalled={} pending_events={} result={:#x}",
            self.ended, self.current, self.queued, self.running, self.completion, self.pending, self.result
        );
    }
}

// A purge-only request submits no new text and has no new utterance
// identity. Only the original stream's genuine events are admissible.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum OriginalStreamEvent {
    Started,
    Ended,
}
fn original_stream_event(
    expected: Option<u32>,
    started: bool,
    ended: bool,
    stream: u32,
    kind: i32,
) -> Result<OriginalStreamEvent, TtsError> {
    if stream == 0 || expected != Some(stream) {
        return Err(failure("unexpected SAPI stream identity"));
    }
    if kind == SPEI_START_INPUT_STREAM.0 && !started && !ended {
        Ok(OriginalStreamEvent::Started)
    } else if kind == SPEI_END_INPUT_STREAM.0 && !ended {
        Ok(OriginalStreamEvent::Ended)
    } else {
        Err(failure("unexpected SAPI event order"))
    }
}

// A successful purge return is not a terminal event. Keep the original
// reservation until its END and independent native idle/empty-queue
// observations agree. The same stream number can be reused only after
// this original ownership boundary has closed.
fn original_purge_drained(
    original: u32,
    ended: bool,
    completion: bool,
    idle: bool,
    current_stream: u32,
    last_queued: u32,
    pending_events: u32,
) -> bool {
    // NULL-text purge does not queue another utterance. Zero is absence
    // of a queue/current identifier, not a replacement operation. It is
    // admissible only together with the exact original END and independent
    // completed, idle, empty native queue. Foreign IDs are never accepted.
    original != 0
        && ended
        && completion
        && idle
        && (current_stream == 0 || current_stream == original)
        && (last_queued == 0 || last_queued == original)
        && pending_events == 0
}

pub(crate) const BACKING_BYTES: usize = std::mem::size_of::<[u16; UTF16_CAPACITY]>()
    + std::mem::size_of::<SPEVENT>()
    + std::mem::size_of::<Operation>()
    + std::mem::size_of::<SPVOICESTATUS>();

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StreamObservation {
    Started(NativeOperationIdentity),
    Drained {
        identity: NativeOperationIdentity,
        outcome: NativeTerminal,
        active_stop_observed: bool,
    },
}

struct SelectedVoice {
    engine: Sapi5Engine,
    original_thread: ThreadId,
    operation: Option<Operation>,
    last_stream: u32,
    // Exact last queue status established by probe, submission or a
    // fully verified purge drain. Zero is never an utterance identity.
    last_queue_status: u32,
    // Equality-only identity from this original thread; never recreate
    // an interface or transfer a stream object to the reducer.
    route: SelectedRoute,
    claimed: bool,
    // A failed native configuration call can have an uncertain effect.
    // It never authorizes another dispatch; exact stop remains available.
    configuration_valid: bool,
    // A prepared native stream does not grant output authority before
    // the actual independent route probe has completed.
    route_proven: bool,
    // Opt-in only from the immutable synthetic reading harness. Never
    // enable this for ordinary providers, settings sessions or user content.
    synthetic_transcript: bool,
}

impl SelectedVoice {
    fn configure_idle(
        &mut self,
        apply: impl FnOnce(&mut Sapi5Engine) -> Result<(), TtsError>,
    ) -> Result<(), TtsError> {
        if self.operation.is_some() || !self.configuration_valid {
            return Err(unsupported());
        }
        // A lost route or uncertain native effect is sticky. Do not
        // retry a write to recover the previous configuration.
        let result = self
            .route
            .check(&self.engine)
            .and_then(|()| apply(&mut self.engine))
            .and_then(|()| self.route.check(&self.engine));
        if result.is_err() {
            self.configuration_valid = false;
        }
        result
    }
}

impl SelectedVoice {
    /// SAPI stream numbers identify queued input, not a globally increasing
    /// operation. A new number (including a reused number) is usable only
    /// after the preceding original stream has independently drained.
    fn fresh_queue_position(&self) -> Result<Option<u64>, TtsError> {
        if self.operation.is_some() {
            return Err(failure(
                "original SAPI operation still owned before submission",
            ));
        }
        if !self.configuration_valid || !self.route_proven {
            return Err(failure("original SAPI selected route not proven and valid"));
        }
        let voice = &self.engine.voice;
        let info = event_source_info(&self.engine)?;
        let done = unsafe { WaitForSingleObject(voice.SpeakCompleteEvent(), 0) };
        let mut status = SPVOICESTATUS::default();
        unsafe { voice.GetStatus(&mut status, std::ptr::null_mut()) }
            .map_err(|e| stage("ISpVoice::GetStatus(fresh queue)", e))?;
        status
            .hrLastResult
            .ok()
            .map_err(|e| stage("previous SAPI native result", e))?;
        verify_fresh_queue(
            self.last_stream,
            self.last_queue_status,
            info.ulCount,
            done == WAIT_OBJECT_0,
            status.dwRunningState == SPRS_DONE.0 as u32,
            status.ulLastStreamQueued,
        )?;
        self.route.position(&self.engine)
    }

    /// The caller has retained the original operation and independently
    /// verified the idle queue. No replay, fallback, or foreign stream.
    fn submit_fresh_stream(&mut self, wide: &[u16; UTF16_CAPACITY]) -> Result<u32, TtsError> {
        let mut stream = 0u32;
        // SAFETY: fixed-capacity, null-terminated original input. SAPI
        // copies it before returning. W2 reserved the actual backing.
        unsafe {
            self.engine.voice.Speak(
                PCWSTR(wide.as_ptr()),
                (SPF_ASYNC.0 | SPF_IS_NOT_XML.0) as u32,
                Some(&mut stream),
            )
        }
        .map_err(|e| stage("ISpVoice::Speak(original tagged)", e))?;
        if stream == 0 {
            return Err(failure("SAPI returned no original stream number"));
        }
        eprintln!(
            "SAPI original fresh queue submission: prior={} stream={stream}",
            self.last_stream
        );
        self.last_stream = stream;
        self.last_queue_status = stream;
        Ok(stream)
    }
}

/// Documented stream numbering is local to the native queue; the preceding
/// exact terminal and empty queue are the boundary, not numeric ordering.
fn verify_fresh_queue(
    previous: u32,
    verified_queue_status: u32,
    queued: u32,
    completion: bool,
    idle: bool,
    last_queued: u32,
) -> Result<(), TtsError> {
    if previous == 0
        || (verified_queue_status != 0 && verified_queue_status != previous)
        || queued != 0
        || !completion
        || !idle
        || last_queued != verified_queue_status
    {
        return Err(failure(format!(
            "original SAPI fresh queue unestablished: previous={previous} verified_queue_status={verified_queue_status} queued={queued} completion={completion} idle={idle} last_queued={last_queued}"
        )));
    }
    Ok(())
}

#[derive(serde::Serialize)]
struct SyntheticSpeechReceipt<'a> {
    stage: &'static str,
    tag: u64,
    epoch: u64,
    document_epoch: u64,
    manager_revision: u64,
    stream: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    outcome: Option<&'static str>,
}

impl SyntheticSpeechReceipt<'_> {
    fn write_if_enabled(
        &self,
        enabled: bool,
        mut writer: impl std::io::Write,
    ) -> std::io::Result<()> {
        if enabled {
            writer.write_all(b"synthetic_speech_json ")?;
            serde_json::to_writer(&mut writer, self).map_err(std::io::Error::other)?;
            writer.write_all(b"\n")?;
        }
        Ok(())
    }
}

fn synthetic_receipt(
    enabled: bool,
    stage: &'static str,
    identity: NativeOperationIdentity,
    stream: u32,
    text: Option<&str>,
    outcome: Option<&'static str>,
) {
    if !enabled {
        return;
    }
    let tag = identity.tag();
    let receipt = SyntheticSpeechReceipt {
        stage,
        tag: tag.id(),
        epoch: tag.epoch(),
        document_epoch: tag.document_epoch(),
        manager_revision: identity.manager_revision(),
        stream,
        text,
        outcome,
    };
    // Diagnostic only: no native receipt or state change can be minted by
    // this write. Missing/partial output fails the independent transcript oracle.
    // Text is bounded by native_text and belongs only to the synthetic fixture.
    // Stream the borrowed text directly; no second retained speech buffer.
    let _ = receipt.write_if_enabled(true, std::io::stderr().lock());
}

fn native_text(text: &str) -> Result<[u16; UTF16_CAPACITY], TtsError> {
    if text.is_empty()
        || text.contains(['\0', '\u{001d}', '\u{001e}'])
        || text.encode_utf16().count() >= UTF16_CAPACITY
    {
        return Err(failure(
            "original tagged SAPI text outside bounded native contract",
        ));
    }
    let mut wide = [0u16; UTF16_CAPACITY];
    for (target, unit) in wide.iter_mut().zip(text.encode_utf16()) {
        *target = unit;
    }
    Ok(wide)
}

enum SelectedRoute {
    ControlledFile(usize),
    RenderEndpoint(EndpointIdentity),
}

impl SelectedRoute {
    fn check(&self, engine: &Sapi5Engine) -> Result<(), TtsError> {
        match self {
            Self::ControlledFile(identity) => controlled_stream::check_current(engine, *identity),
            Self::RenderEndpoint(identity) => identity.validate(engine),
        }
    }

    fn position(&self, engine: &Sapi5Engine) -> Result<Option<u64>, TtsError> {
        match self {
            Self::ControlledFile(identity) => {
                controlled_stream::current_position(engine, *identity).map(Some)
            }
            Self::RenderEndpoint(identity) => {
                identity.validate(engine)?;
                Ok(None)
            }
        }
    }
}

fn failure(error: impl std::fmt::Display) -> TtsError {
    TtsError::SynthesisFailed(error.to_string())
}

// Same release rule for both independently observed probe and W2 events.
fn event_kind(event: &SPEVENT, fetched: u32) -> Result<i32, TtsError> {
    let bits = event._bitfield as u32;
    let kind = (bits & 0xffff) as i32;
    let param = bits >> 16;
    if event.lParam.0 != 0 {
        // SAFETY: documented GetEvents transfer of owned parameters.
        unsafe {
            match param {
                1 | 2 => drop(IUnknown::from_raw(event.lParam.0 as *mut core::ffi::c_void)),
                3 | 4 => CoTaskMemFree(Some(event.lParam.0 as *const core::ffi::c_void)),
                _ => {}
            }
        }
    }
    if fetched != 1 || param != 0 {
        return Err(failure("unexpected SAPI event parameter"));
    }
    Ok(kind)
}

fn unsupported() -> TtsError {
    TtsError::Unsupported("explicit tagged SAPI stream only".into())
}

// Only this factory constructs the selected engine. The observer borrows
// its actual existing voice, not a second synthesizer or callback owner.
// The mutex is private to the selected worker; host preparation never
// acquires it. The worker must not carry any host/lifecycle lock here.
pub(crate) struct TaggedSapiFactory {
    selected: Arc<Mutex<Option<SelectedVoice>>>,
}

impl TaggedSapiFactory {
    /// Explicit controlled PCM qualification only. Construct and bind the
    /// actual selected voice once on this original MTA, then let W2 take
    /// its manager facade. The stream itself never leaves this thread.
    pub(crate) fn selected(
        render_endpoint: bool,
    ) -> Result<(Self, Option<ControlledStream>), TtsError> {
        let mut engine = Sapi5Engine::new_on_initialized_mta()
            .map_err(|e| stage("create original SAPI voice", e))?;
        diagnose_endpoint(&engine);
        let (id, _, _) = super::voice_tokens()
            .into_iter()
            .next()
            .ok_or_else(|| failure("no registered SAPI voice token"))?;
        engine
            .set_voice(&id)
            .map_err(|e| stage("select exact installed SAPI token", e))?;
        let actual = unsafe { engine.voice.GetVoice() }
            .and_then(|token| unsafe { token.GetId() })
            .map(super::owned)
            .map_err(|e| stage("verify selected SAPI token", e))?;
        if actual != id {
            return Err(failure("selected SAPI token mismatch"));
        }
        Self::bind_selected(engine, render_endpoint)
    }

    /// Both explicit selected-profile qualification paths retain their
    /// original cooperative stop predicate. A negative probe never
    /// produces route readiness or a drain receipt. The fixed original
    /// controlled qualification path above remains separate.
    pub(super) fn selected_profile_while(
        voice_id: Option<&str>,
        rate: i32,
        volume: u16,
        current: &dyn Fn() -> bool,
    ) -> Result<Self, TtsError> {
        if !current() {
            return Err(failure(
                "original profile retired before native construction",
            ));
        }
        let engine = profile::select_exact(voice_id, rate, volume)?;
        if !current() {
            return Err(failure("original profile retired before endpoint binding"));
        }
        let (factory, controlled) = Self::prepare_selected(engine, true)?;
        if controlled.is_some() {
            return Err(failure("unexpected controlled profile destination"));
        }
        let mut attempted = false;
        let result = (|| {
            let mut selected = factory.voice()?;
            let voice = selected.as_mut().ok_or_else(unsupported)?;
            let stream =
                ControlledStream::probe_while(&voice.engine, None, current, &mut attempted)?;
            voice.route.check(&voice.engine)?;
            if !current() {
                return Err(failure("original profile retired before route receipt"));
            }
            voice.last_stream = stream;
            voice.last_queue_status = stream;
            voice.route_proven = true;
            Ok(())
        })();
        if let Err(error) = result {
            // A probe may have entered Speak despite an error. Attempt
            // one scoped stop on this exact private voice, not another
            // voice, not a global endpoint. Never equate purge or object
            // destruction with independent native terminal/drain.
            if attempted {
                let stopped = (|| {
                    let mut selected = factory.voice()?;
                    let voice = selected.as_mut().ok_or_else(unsupported)?;
                    voice.configuration_valid = false;
                    voice.engine.stop()
                })();
                if let Err(stop_error) = stopped {
                    eprintln!("original profile probe scoped stop failed: {stop_error}");
                }
                eprintln!(
                    "original profile probe failed after invocation; native drain unestablished"
                );
            }
            return Err(error);
        }
        Ok(factory)
    }

    fn bind_selected(
        engine: Sapi5Engine,
        render_endpoint: bool,
    ) -> Result<(Self, Option<ControlledStream>), TtsError> {
        let (factory, controlled) = Self::prepare_selected(engine, render_endpoint)?;
        let proven = (|| {
            let mut selected = factory.voice()?;
            let voice = selected.as_mut().ok_or_else(unsupported)?;
            let last_stream = ControlledStream::probe(&voice.engine, controlled.as_ref())?;
            voice.route.check(&voice.engine)?;
            voice.last_stream = last_stream;
            voice.last_queue_status = last_stream;
            voice.route_proven = true;
            Ok(())
        })();
        if let Err(error) = proven {
            // A failed probe is not a drain receipt. Destroy the voice
            // before its private destination on this original apartment.
            drop(factory);
            drop(controlled);
            return Err(error);
        }
        Ok((factory, controlled))
    }

    fn prepare_selected(
        engine: Sapi5Engine,
        render_endpoint: bool,
    ) -> Result<(Self, Option<ControlledStream>), TtsError> {
        let (route, controlled) = if render_endpoint {
            (
                SelectedRoute::RenderEndpoint(EndpointIdentity::open(&engine)?),
                None,
            )
        } else {
            let controlled = ControlledStream::open(&engine)?;
            (
                SelectedRoute::ControlledFile(controlled.identity()?),
                Some(controlled),
            )
        };
        // Register a native event notification source on this original MTA.
        // The borrowed handle belongs to SAPI and is never closed here.
        unsafe { engine.voice.SetNotifyWin32Event() }
            .map_err(|e| stage("ISpVoice::SetNotifyWin32Event", e))?;
        let notify = unsafe { engine.voice.GetNotifyEventHandle() };
        if notify.is_invalid() {
            return Err(failure("SAPI notification event handle unavailable"));
        }
        unsafe { engine.voice.SetInterest(INTEREST, INTEREST) }
            .map_err(|e| stage("ISpVoice::SetInterest", e))?;
        let info = event_source_info(&engine)?;
        eprintln!(
            "SAPI original event source: notify={:#x} queued={:#x} count={}",
            info.ullEventInterest, info.ullQueuedInterest, info.ulCount
        );
        if info.ulCount != 0 {
            return Err(failure("unexpected preexisting event queue"));
        }
        route.check(&engine)?;
        let selected = SelectedVoice {
            engine,
            original_thread: thread::current().id(),
            operation: None,
            last_stream: 0,
            last_queue_status: 0,
            route,
            claimed: false,
            configuration_valid: true,
            route_proven: false,
            synthetic_transcript: false,
        };
        Ok((
            Self {
                selected: Arc::new(Mutex::new(Some(selected))),
            },
            controlled,
        ))
    }

    /// Only the explicit immutable synthetic reading harness may call this.
    /// The actual selected voice and original owner are retained.
    pub(crate) fn enable_synthetic_transcript(&self) -> Result<(), TtsError> {
        let mut slot = self.voice()?;
        let selected = slot.as_mut().ok_or_else(unsupported)?;
        if !selected.claimed
            || !selected.configuration_valid
            || !selected.route_proven
            || selected.operation.is_some()
            || selected.synthetic_transcript
        {
            return Err(unsupported());
        }
        selected.synthetic_transcript = true;
        Ok(())
    }

    /// Retain the actual selected voice for the one-way private settings
    /// transition. Unlike finish(), this does not destroy the route.
    /// Require the same independent fresh-queue proof used before Speak,
    /// and disable the synthetic-only recorder before any modal work.
    pub(crate) fn retire_synthetic_transcript(&self) -> Result<(), TtsError> {
        let mut slot = self.voice()?;
        let selected = slot.as_mut().ok_or_else(unsupported)?;
        if !selected.claimed || !selected.synthetic_transcript {
            return Err(unsupported());
        }
        selected.fresh_queue_position()?;
        selected.synthetic_transcript = false;
        Ok(())
    }

    // Failure diagnostics only: report the last actual bounded native
    // observation. No new native call or release is authorized at expiry.
    pub(crate) fn report_unresolved_purge(&self) {
        if let Ok(slot) = self.voice() {
            if let Some(voice) = slot.as_ref().filter(|voice| voice.synthetic_transcript) {
                if let Some(operation) = voice.operation.as_ref() {
                    if let Some(status) = operation.purge_last_status.as_ref() {
                        status.report("last unresolved purge status", operation.stream);
                    } else if operation.purge_requested {
                        eprintln!("original SAPI purge still owned; no post-purge status observed");
                    }
                }
            }
        }
    }

    pub(crate) fn finish(&self) -> Result<(), TtsError> {
        let mut selected = self.voice()?;
        let voice = selected.as_ref().ok_or_else(unsupported)?;
        if voice.operation.is_some() {
            return Err(failure("original SAPI operation remains at voice drain"));
        }
        voice.route.check(&voice.engine)?;
        // Only the actual original native stream may establish idle
        // retirement. An unprobed prepared voice is never an active route.
        if voice.route_proven {
            let mut status = SPVOICESTATUS::default();
            unsafe {
                voice
                    .engine
                    .voice
                    .GetStatus(&mut status, std::ptr::null_mut())
            }
            .map_err(|error| stage("original SAPI retirement status", error))?;
            let done = unsafe { WaitForSingleObject(voice.engine.voice.SpeakCompleteEvent(), 0) };
            if done != WAIT_OBJECT_0
                || status.dwRunningState != SPRS_DONE.0 as u32
                || status.ulLastStreamQueued != voice.last_queue_status
                || status.hrLastResult.is_err()
                || event_source_info(&voice.engine)?.ulCount != 0
            {
                return Err(failure("original SAPI retirement drain unestablished"));
            }
        }
        drop(selected.take());
        Ok(())
    }

    fn voice(&self) -> Result<MutexGuard<'_, Option<SelectedVoice>>, TtsError> {
        let selected = self.selected.try_lock().map_err(failure)?;
        if selected
            .as_ref()
            .is_none_or(|v| v.original_thread != thread::current().id())
        {
            return Err(unsupported());
        }
        Ok(selected)
    }

    pub(crate) fn health(&self) -> Result<(), TtsError> {
        let selected = self.voice()?;
        let selected = selected.as_ref().ok_or_else(unsupported)?;
        if !selected.claimed || !selected.configuration_valid || !selected.route_proven {
            return Err(unsupported());
        }
        selected.route.check(&selected.engine)?;
        let voice = &selected.engine.voice;
        let mut status = SPVOICESTATUS::default();
        // SAFETY: same initialized MTA, exact selected voice, local status.
        unsafe {
            voice
                .GetStatus(&mut status, std::ptr::null_mut())
                .map_err(|e| stage("ISpVoice::GetStatus(health)", e))?;
        }
        status
            .hrLastResult
            .ok()
            .map_err(|e| stage("selected SAPI health result", e))
    }

    /// The actual selected provider's exact start/end events are retained
    /// by its bounded native owner. A cancellation requires independently
    /// observed drain of this voice after the scoped purge-only request.
    pub(crate) fn observe(&self) -> Result<Option<StreamObservation>, TtsError> {
        let mut selected = self.voice()?;
        let selected = selected.as_mut().ok_or_else(unsupported)?;
        let transcript = selected.synthetic_transcript;
        let operation = selected.operation.as_mut().ok_or_else(unsupported)?;
        let voice = &selected.engine.voice;
        let mut event = SPEVENT::default();
        let mut fetched = 0u32;
        // SAFETY: one initialized event, one fetched count, same voice.
        unsafe { voice.GetEvents(1, &mut event, &mut fetched) }.map_err(failure)?;
        if fetched != 0 {
            let kind = event_kind(&event, fetched)?;
            match original_stream_event(
                operation.stream,
                operation.started,
                operation.ended,
                event.ulStreamNum,
                kind,
            )? {
                OriginalStreamEvent::Started => {
                    operation.started = true;
                    synthetic_receipt(
                        transcript,
                        "started",
                        operation.identity,
                        event.ulStreamNum,
                        None,
                        None,
                    );
                    return Ok(Some(StreamObservation::Started(operation.identity)));
                }
                OriginalStreamEvent::Ended => {
                    operation.ended = true;
                    synthetic_receipt(
                        transcript,
                        "ended",
                        operation.identity,
                        event.ulStreamNum,
                        None,
                        None,
                    );
                    return Ok(None);
                }
            }
        }
        // Completion event is a borrowed handle owned by this exact voice.
        // Zero timeout, no release of this handle by the caller.
        let done = unsafe { WaitForSingleObject(voice.SpeakCompleteEvent(), 0) };
        if done != WAIT_OBJECT_0 && done != WAIT_TIMEOUT {
            return Err(failure("SAPI completion event failed"));
        }
        if !operation.purge_requested && done == WAIT_TIMEOUT {
            return Ok(None);
        }
        let mut status = SPVOICESTATUS::default();
        unsafe { voice.GetStatus(&mut status, std::ptr::null_mut()) }.map_err(failure)?;
        let last = operation.stream.ok_or_else(unsupported)?;
        if !operation.purge_requested {
            if status.ulLastStreamQueued != last || status.dwRunningState != SPRS_DONE.0 as u32 {
                return Ok(None);
            }
            selected.route.check(&selected.engine)?;
        }
        let terminal = if operation.purge_requested {
            let pending = event_source_info(&selected.engine)?.ulCount;
            if transcript {
                let observed = PurgeStatus {
                    ended: operation.ended,
                    completion: done == WAIT_OBJECT_0,
                    current: status.ulCurrentStream,
                    queued: status.ulLastStreamQueued,
                    running: status.dwRunningState,
                    pending,
                    result: status.hrLastResult.0,
                };
                if operation.purge_last_status.is_none() {
                    observed.report("first post-purge status", operation.stream);
                }
                operation.purge_last_status = Some(observed);
            }
            if !original_purge_drained(
                last,
                operation.ended,
                done == WAIT_OBJECT_0,
                status.dwRunningState == SPRS_DONE.0 as u32,
                status.ulCurrentStream,
                status.ulLastStreamQueued,
                pending,
            ) {
                return Ok(None);
            }
            selected.route.check(&selected.engine)?;
            // Preserve the independently observed exact queue state for
            // final retirement and any later explicitly admitted dispatch.
            selected.last_queue_status = status.ulLastStreamQueued;
            if transcript {
                eprintln!(
                    "original SAPI purge-only drain: stream={last} current={} queued={} native_end=true completion_signalled=true idle=true pending_events=0",
                    status.ulCurrentStream, status.ulLastStreamQueued
                );
            }
            if status.hrLastResult.is_err() {
                NativeTerminal::Failed
            } else {
                NativeTerminal::Cancelled
            }
        } else if !operation.ended {
            // No original end event, even if the voice appears idle.
            return Ok(None);
        } else if status.hrLastResult.is_err() {
            NativeTerminal::Failed
        } else if operation.started {
            match (
                operation.pcm_before,
                selected.route.position(&selected.engine)?,
            ) {
                (Some(before), Some(after)) if after > before => {
                    eprintln!(
                        "SAPI exact tagged stream drained: stream={last} pcm_delta={}",
                        after - before
                    );
                }
                (None, None) => {
                    // Real selected ISpAudio and original native START/END
                    // plus completion are required. This is not acoustic
                    // onset, volume, device mapping or listening evidence.
                    eprintln!("SAPI exact tagged audio stream drained: stream={last} native_start_end=true");
                }
                _ => return Err(failure("original route extent or kind mismatch")),
            }
            NativeTerminal::Completed
        } else {
            NativeTerminal::Unknown
        };
        let identity = operation.identity;
        let active_stop_observed = operation.active_stop_observed;
        if let Some(stream) = operation.stream {
            let outcome = match terminal {
                NativeTerminal::Completed => "completed",
                NativeTerminal::Cancelled => "cancelled",
                NativeTerminal::Failed => "failed",
                NativeTerminal::Unknown => "unknown",
            };
            synthetic_receipt(transcript, "drained", identity, stream, None, Some(outcome));
        }
        selected.operation = None;
        Ok(Some(StreamObservation::Drained {
            identity,
            outcome: terminal,
            active_stop_observed,
        }))
    }
}

impl SynthesizerFactory for TaggedSapiFactory {
    fn make(&self, kind: Synthesizer) -> Result<Box<dyn TtsEngine>, TtsError> {
        if kind != Synthesizer::Sapi5 {
            return Err(unsupported());
        }
        let mut selected = self.selected.try_lock().map_err(failure)?;
        let voice = selected.as_mut().ok_or_else(unsupported)?;
        if voice.claimed
            || !voice.route_proven
            || !voice.configuration_valid
            || voice.original_thread != thread::current().id()
        {
            return Err(unsupported());
        }
        voice.claimed = true;
        Ok(Box::new(TaggedEngine {
            selected: self.selected.clone(),
        }))
    }
}

struct TaggedEngine {
    selected: Arc<Mutex<Option<SelectedVoice>>>,
}

impl TaggedEngine {
    fn with_voice<T>(
        &self,
        action: impl FnOnce(&mut SelectedVoice) -> Result<T, TtsError>,
    ) -> Result<T, TtsError> {
        let mut selected = self.selected.try_lock().map_err(failure)?;
        let selected = selected.as_mut().ok_or_else(unsupported)?;
        if selected.original_thread != thread::current().id() {
            return Err(unsupported());
        }
        action(selected)
    }
}

impl TtsEngine for TaggedEngine {
    fn name(&self) -> &str {
        "SAPI 5 (explicit tagged)"
    }
    fn speak(&mut self, _: &str, _: bool) -> Result<(), TtsError> {
        Err(unsupported())
    }
    fn follows_marks(&self) -> bool {
        true
    }

    fn speak_tagged(
        &mut self,
        identity: NativeOperationIdentity,
        text: &str,
        mark: Option<u64>,
        pitch: i32,
    ) -> Result<(), TtsError> {
        let result = (|| {
            if pitch != 0 || mark.is_some_and(|mark| mark != identity.tag().id()) {
                return Err(failure("original tagged SAPI pitch or marker unsupported"));
            }
            let wide = native_text(text)?;
            self.with_voice(|selected| {
                if !selected.configuration_valid || !selected.route_proven {
                    return Err(unsupported());
                }
                let pcm_before = selected.fresh_queue_position()?;
                selected.operation = Some(Operation {
                    identity,
                    stream: None,
                    purge_requested: false,
                    purge_last_status: None,
                    started: false,
                    ended: false,
                    pcm_before,
                    active_stop_observed: false,
                });
                let stream = selected.submit_fresh_stream(&wide)?;
                selected.operation.as_mut().ok_or_else(unsupported)?.stream = Some(stream);
                // The exact bounded input just accepted by ISpVoice::Speak.
                // Not an acoustic or terminal claim.
                synthetic_receipt(
                    selected.synthetic_transcript,
                    "submitted",
                    identity,
                    stream,
                    Some(text),
                    None,
                );
                Ok(())
            })
        })();
        if let Err(error) = &result {
            // Explicit qualification-only provider, content-free boundary.
            // Never print the text, output token or native document contents.
            eprintln!("original tagged SAPI submission failed: {error}");
        }
        result
    }

    fn control_tagged(
        &mut self,
        identity: NativeOperationIdentity,
        control: NativePlaybackControl,
    ) -> Result<(), TtsError> {
        let result = self.with_voice(|selected| {
            let operation = selected.operation.as_mut().ok_or_else(unsupported)?;
            if operation.identity != identity
                || operation.purge_requested
                || control != NativePlaybackControl::Stop
            {
                return Err(unsupported());
            }
            // Independently sample the original active stream before the
            // exact purge. A late stop of an already completed stream
            // cannot qualify interruption of active native rendering.
            let mut status = SPVOICESTATUS::default();
            let status_result = unsafe {
                selected
                    .engine
                    .voice
                    .GetStatus(&mut status, std::ptr::null_mut())
            };
            if let Err(error) = &status_result {
                eprintln!("original stream status before purge unavailable: {error}");
            }
            let active =
                unsafe { WaitForSingleObject(selected.engine.voice.SpeakCompleteEvent(), 0) };
            if active != WAIT_TIMEOUT && active != WAIT_OBJECT_0 {
                eprintln!("native completion handle before purge unavailable");
            }
            // Missing independent active-stream evidence must not prevent
            // the exact already-authorized stop of this original voice.
            // It still prevents a successful active-interruption oracle.
            operation.active_stop_observed = status_result.is_ok()
                && operation.started
                && !operation.ended
                && operation.stream == Some(status.ulCurrentStream)
                && status.dwRunningState == SPRS_IS_SPEAKING.0 as u32
                && active == WAIT_TIMEOUT
                && status.hrLastResult.is_ok();
            if selected.synthetic_transcript {
                eprintln!(
                    "original SAPI stop preflight: stream={:?} current={} queued={} running={} started={} ended={} completion_signalled={} active_proven={}",
                    operation.stream,
                    status.ulCurrentStream,
                    status.ulLastStreamQueued,
                    status.dwRunningState,
                    operation.started,
                    operation.ended,
                    active == WAIT_OBJECT_0,
                    operation.active_stop_observed,
                );
            }
            // ISpVoice::Speak permits NULL text with PURGEBEFORESPEAK
            // to discard pending synthesis without another utterance.
            // Do not request or invent a second stream number. In the
            // real ARM64 run an empty *string* purge returned stream 1
            // again while original stream 1 was still active.
            // SAFETY: this private voice owns only the exact operation.
            // No other client/voice is purged. Return is not terminal.
            unsafe {
                selected.engine.voice.Speak(
                    PCWSTR::null(),
                    (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32,
                    None,
                )
            }
            .map_err(|e| stage("ISpVoice::Speak(original purge-only)", e))?;
            operation.purge_requested = true;
            if selected.synthetic_transcript {
                eprintln!(
                    "original SAPI purge-only submitted: original_stream={:?}",
                    operation.stream
                );
            }
            Ok(())
        });
        if let Err(error) = &result {
            // The shared output fence intentionally maps a backend stop
            // error to OutcomeUnknown. Retain its content-free reason here.
            eprintln!("original tagged SAPI stop failed: {error}");
        }
        result
    }

    // All controls other than exact W2 stop remain unsupported in this
    // opt-in slice. No legacy output or auto recovery can enter this voice.
    fn stop(&mut self) -> Result<(), TtsError> {
        Err(unsupported())
    }
    fn pause(&mut self) -> Result<(), TtsError> {
        Err(unsupported())
    }
    fn resume(&mut self) -> Result<(), TtsError> {
        Err(unsupported())
    }
    fn set_rate(&mut self, rate: i32) -> Result<(), TtsError> {
        self.with_voice(|v| {
            if !(-10..=10).contains(&rate) {
                return Err(unsupported());
            }
            v.configure_idle(|engine| profile::set_rate_exact(engine, rate))
        })
    }
    fn get_rate(&self) -> i32 {
        // The legacy trait cannot return an error. Only the original
        // owner's verified configuration/health is route authority.
        self.with_voice(|v| Ok(v.engine.get_rate())).unwrap_or(0)
    }
    fn set_volume(&mut self, volume: u16) -> Result<(), TtsError> {
        self.with_voice(|v| {
            if volume > 100 {
                return Err(unsupported());
            }
            v.configure_idle(|engine| profile::set_volume_exact(engine, volume))
        })
    }
    fn get_volume(&self) -> u16 {
        self.with_voice(|v| Ok(v.engine.get_volume()))
            .unwrap_or(100)
    }
    fn is_speaking(&self) -> bool {
        self.with_voice(|v| Ok(v.operation.is_some()))
            .unwrap_or(true)
    }
    fn get_voices(&self) -> Vec<VoiceInfo> {
        Vec::new()
    }
    fn set_voice(&mut self, _: &str) -> Result<(), TtsError> {
        // The independently probed token and route are fixed.
        Err(unsupported())
    }
    fn wait_until_done(&mut self, _: u32) -> Result<(), TtsError> {
        Err(unsupported())
    }
}

#[cfg(test)]
mod fresh_queue_tests {
    use super::*;

    #[test]
    fn sapi_synthetic_transcript_disabled_by_default_and_exact_unicode() -> Result<(), String> {
        let receipt = SyntheticSpeechReceipt {
            stage: "submitted",
            tag: 9,
            epoch: 2,
            document_epoch: 3,
            manager_revision: 4,
            stream: 1,
            text: Some("Alpha e\u{301} \"quoted\" 😀\nline"),
            outcome: None,
        };
        let mut output = Vec::new();
        receipt
            .write_if_enabled(false, &mut output)
            .map_err(|e| e.to_string())?;
        assert!(output.is_empty());
        receipt
            .write_if_enabled(true, &mut output)
            .map_err(|e| e.to_string())?;
        let serialized = String::from_utf8(output).map_err(|e| e.to_string())?;
        let line = serialized
            .strip_prefix("synthetic_speech_json ")
            .and_then(|text| text.strip_suffix('\n'))
            .ok_or("synthetic transcript record framing failed")?;
        let decoded: serde_json::Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
        assert_eq!(
            decoded.get("text").and_then(serde_json::Value::as_str),
            receipt.text
        );
        assert_eq!(
            decoded.get("tag").and_then(serde_json::Value::as_u64),
            Some(9)
        );
        assert!(decoded.get("outcome").is_none());
        assert!(!line.contains('\n'));
        Ok(())
    }

    #[test]
    fn sapi_fresh_queue_refuses_unproven_previous_terminal() {
        assert!(verify_fresh_queue(1, 1, 0, true, true, 1).is_ok());
        assert!(verify_fresh_queue(1, 0, 0, true, true, 0).is_ok());
        for (previous, verified, queued, completion, idle, last) in [
            (0, 0, 0, true, true, 0),
            (1, 1, 1, true, true, 1),
            (1, 1, 0, false, true, 1),
            (1, 1, 0, true, false, 1),
            (1, 1, 0, true, true, 2),
            (1, 1, 0, true, true, 0),
            (1, 0, 0, true, true, 1),
            (1, 2, 0, true, true, 2),
        ] {
            assert!(
                verify_fresh_queue(previous, verified, queued, completion, idle, last).is_err()
            );
        }
    }

    #[test]
    fn sapi_fresh_queue_purge_only_keeps_original_event_identity() {
        let start = SPEI_START_INPUT_STREAM.0;
        let end = SPEI_END_INPUT_STREAM.0;
        assert!(matches!(
            original_stream_event(Some(1), false, false, 1, start),
            Ok(OriginalStreamEvent::Started)
        ));
        assert!(matches!(
            original_stream_event(Some(1), true, false, 1, end),
            Ok(OriginalStreamEvent::Ended)
        ));
        // No duplicate START, foreign END or second terminal can be
        // reinterpreted as a purge event, including equal stream IDs.
        for (expected, started, ended, stream, kind) in [
            (Some(1), true, false, 1, start),
            (Some(1), true, false, 2, end),
            (Some(1), true, true, 1, end),
            (Some(1), true, true, 1, start),
            (Some(1), true, false, 1, 99),
            (None, false, false, 1, start),
            (Some(0), false, false, 0, start),
        ] {
            assert!(original_stream_event(expected, started, ended, stream, kind).is_err());
        }
    }

    #[test]
    fn sapi_fresh_queue_purge_only_requires_original_end_and_empty_queue() {
        for (current, last) in [(1, 1), (0, 1), (1, 0), (0, 0)] {
            assert!(original_purge_drained(
                1, true, true, true, current, last, 0
            ));
        }
        for (original, ended, completion, idle, current, last, pending) in [
            (0, true, true, true, 0, 0, 0),
            (1, false, true, true, 0, 0, 0),
            (1, true, false, true, 0, 0, 0),
            (1, true, true, false, 0, 0, 0),
            (1, true, true, true, 2, 0, 0),
            (1, true, true, true, 0, 2, 0),
            (1, true, true, true, 0, 0, 1),
        ] {
            assert!(!original_purge_drained(
                original, ended, completion, idle, current, last, pending
            ));
        }
    }

    #[test]
    fn sapi_fresh_queue_preserves_native_text_boundary() -> Result<(), String> {
        let expected = "Alpha e\u{301} document 😀";
        let wide = native_text(expected).map_err(|e| e.to_string())?;
        let units = expected.encode_utf16().count();
        assert_eq!(
            String::from_utf16(wide.get(..units).ok_or("native UTF-16 extent missing")?)
                .map_err(|e| e.to_string())?,
            expected
        );
        assert!(wide
            .get(units..)
            .ok_or("native UTF-16 padding missing")?
            .iter()
            .all(|unit| *unit == 0));
        assert!(native_text("").is_err());
        assert!(native_text("a\0b").is_err());
        assert!(native_text("a\u{001d}b").is_err());
        assert!(native_text("a\u{001e}b").is_err());
        assert!(native_text(&"a".repeat(UTF16_CAPACITY)).is_err());
        Ok(())
    }

    /// Independent PCM synthesis, not a playback-event oracle.
    /// SAPI documents that a file stream need not produce voice events
    /// or active rendering status. Never synthesize W2 callbacks here.
    #[test]
    #[ignore = "explicit installed SAPI private PCM synthesis qualification"]
    fn sapi_fresh_queue_actual_original_voice_serial_streams() -> Result<(), String> {
        let error = |e: TtsError| e.to_string();
        let _apartment = crate::com::Mta::enter().map_err(|e| e.to_string())?;
        let mut engine = Sapi5Engine::new_on_initialized_mta().map_err(error)?;
        let (id, _, _) = super::super::voice_tokens()
            .into_iter()
            .next()
            .ok_or("no installed SAPI voice")?;
        engine.set_voice(&id).map_err(error)?;
        let actual = unsafe { engine.voice.GetVoice() }
            .and_then(|token| unsafe { token.GetId() })
            .map(super::super::owned)
            .map_err(|e| e.to_string())?;
        if actual != id {
            return Err("original selected voice token mismatch".into());
        }
        let controlled = ControlledStream::open(&engine).map_err(error)?;
        let original = controlled.identity().map_err(error)?;
        let mut numbers = [0u32; 3];
        for (index, text) in [
            "AllAloud synthetic speech route probe.",
            "Alpha e\u{301} document",
            "Beta native 😀 text",
        ]
        .into_iter()
        .enumerate()
        {
            controlled_stream::check_current(&engine, original).map_err(error)?;
            let before = controlled.position().map_err(error)?;
            let wide = native_text(text).map_err(error)?;
            let mut stream = 0u32;
            // SAFETY: fixed synthetic input and the exact private file output.
            // SAPI copies the original null-terminated UTF-16 on submission.
            unsafe {
                engine.voice.Speak(
                    PCWSTR(wide.as_ptr()),
                    (SPF_ASYNC.0 | SPF_IS_NOT_XML.0) as u32,
                    Some(&mut stream),
                )
            }
            .map_err(|e| e.to_string())?;
            if stream == 0 {
                return Err("missing original PCM stream number".into());
            }
            let complete = unsafe { engine.voice.SpeakCompleteEvent() };
            if complete.is_invalid()
                || unsafe { WaitForSingleObject(complete, 10_000) } != WAIT_OBJECT_0
            {
                return Err("original PCM synthesis completion unestablished".into());
            }
            controlled_stream::check_current(&engine, original).map_err(error)?;
            let after = controlled.position().map_err(error)?;
            if after <= before {
                return Err("original PCM extent did not increase".into());
            }
            *numbers
                .get_mut(index)
                .ok_or("original PCM segment receipt slot missing")? = stream;
            eprintln!(
                "private PCM synthesis segment: index={index} stream={stream} bytes_delta={}",
                after - before
            );
        }
        drop(engine);
        controlled.finish().map_err(error)?;
        eprintln!("original SAPI serial PCM synthesis: numbers={numbers:?} completed_segments=3; no playback events or acoustic claim");
        Ok(())
    }

    // Never run automatically on the hosted runner or an unattended user
    // desktop. Requires a separate explicit operator listening slot.
    #[test]
    #[ignore = "explicit supervised selected render endpoint diagnostic"]
    fn sapi_fresh_queue_actual_original_render_serial_streams() -> Result<(), String> {
        let error = |e: TtsError| e.to_string();
        let _apartment = crate::com::Mta::enter().map_err(|e| e.to_string())?;
        let (factory, controlled) = TaggedSapiFactory::selected(true).map_err(error)?;
        if controlled.is_some() {
            return Err("unexpected original selected route".into());
        }
        let mut numbers = [0u32; 3];
        {
            let mut slot = factory.voice().map_err(error)?;
            let selected = slot.as_mut().ok_or("original selected voice absent")?;
            numbers[0] = selected.last_stream;
            for (index, text) in ["Alpha e\u{301} document", "Beta native 😀 text"]
                .into_iter()
                .enumerate()
            {
                let before = selected.fresh_queue_position().map_err(error)?;
                let stream = selected
                    .submit_fresh_stream(&native_text(text).map_err(error)?)
                    .map_err(error)?;
                ControlledStream::observe_probe(&selected.engine, None, stream, before)
                    .map_err(error)?;
                *numbers
                    .get_mut(index + 1)
                    .ok_or("original render segment receipt slot missing")? = stream;
            }
            selected.fresh_queue_position().map_err(error)?;
        }
        factory.finish().map_err(error)?;
        drop(factory);
        eprintln!("original SAPI render serial-stream diagnostic: numbers={numbers:?} exact_start_end_and_completion=3; acoustic witness separate");
        Ok(())
    }
}
