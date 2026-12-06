//! Explicit SAPI 5 stream qualification on the existing selected voice.
//! No change to ordinary SAPI or OneCore selection, no playback inference
//! from Speak return, GetStatus alone, or a latest untagged stream.
//! All native methods are called by the one original MTA worker.
use super::{Sapi5Engine, TtsEngine, TtsError, VoiceInfo};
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
            SPEI_END_INPUT_STREAM, SPEI_START_INPUT_STREAM, SPEVENT, SPF_ASYNC, SPF_IS_NOT_XML,
            SPF_PURGEBEFORESPEAK, SPRS_DONE, SPVOICESTATUS,
        },
        System::{Com::CoTaskMemFree, Threading::WaitForSingleObject},
    },
};

const UTF16_CAPACITY: usize = 513;
// sapi.h SPFEI_FLAGCHECK bits, plus START/END_INPUT_STREAM.
const INTEREST: u64 = (1 << 30) | (1 << 33) | (1 << 1) | (1 << 2);

#[derive(Clone, Copy)]
struct Operation {
    identity: NativeOperationIdentity,
    stream: Option<u32>,
    purge: Option<u32>,
    started: bool,
    ended: bool,
}

pub(crate) const BACKING_BYTES: usize = std::mem::size_of::<[u16; UTF16_CAPACITY]>()
    + std::mem::size_of::<SPEVENT>()
    + std::mem::size_of::<Operation>()
    + std::mem::size_of::<SPVOICESTATUS>();

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StreamObservation {
    Started(NativeOperationIdentity),
    Drained(NativeOperationIdentity, NativeTerminal),
}

struct SelectedVoice {
    engine: Sapi5Engine,
    original_thread: ThreadId,
    operation: Option<Operation>,
    last_stream: u32,
}

fn failure(error: impl std::fmt::Display) -> TtsError {
    TtsError::SynthesisFailed(error.to_string())
}

fn unsupported() -> TtsError {
    TtsError::Unsupported("explicit tagged SAPI stream only".into())
}

// Only this factory constructs the selected engine. The observer borrows
// its actual existing voice, not a second synthesizer or callback owner.
// The mutex is private to the selected worker; host preparation never
// acquires it. The worker must not carry any host/lifecycle lock here.
#[derive(Default)]
pub(crate) struct TaggedSapiFactory {
    selected: Arc<Mutex<Option<SelectedVoice>>>,
}

impl TaggedSapiFactory {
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
        let voice = &selected.as_ref().ok_or_else(unsupported)?.engine.voice;
        let mut status = SPVOICESTATUS::default();
        // SAFETY: same initialized MTA, exact selected voice, local status.
        unsafe {
            let output = voice.GetOutputStream().map_err(failure)?;
            voice
                .GetStatus(&mut status, std::ptr::null_mut())
                .map_err(failure)?;
            drop(output);
        }
        status.hrLastResult.ok().map_err(failure)
    }

    /// The actual selected provider's exact start/end events are retained
    /// by its bounded native owner. A cancellation requires independently
    /// observed drain of this voice after the scoped purge stream.
    pub(crate) fn observe(&self) -> Result<Option<StreamObservation>, TtsError> {
        let mut selected = self.voice()?;
        let selected = selected.as_mut().ok_or_else(unsupported)?;
        let operation = selected.operation.as_mut().ok_or_else(unsupported)?;
        let voice = &selected.engine.voice;
        let mut event = SPEVENT::default();
        let mut fetched = 0u32;
        // SAFETY: one initialized event, one fetched count, same voice.
        unsafe { voice.GetEvents(1, &mut event, &mut fetched) }.map_err(failure)?;
        if fetched != 0 {
            let bits = event._bitfield as u32;
            let kind = (bits & 0xffff) as i32;
            let param = bits >> 16;
            // Release unexpected owned event parameters according to SAPI's
            // SPEVENTLPARAMTYPE contract. No event content is inspected.
            if event.lParam.0 != 0 {
                // SAFETY: GetEvents transferred the documented parameter
                // ownership. TOKEN/OBJECT are interface references;
                // POINTER/STRING are CoTaskMem allocations.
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
            if Some(event.ulStreamNum) == operation.purge {
                // Purge control stream is never the original utterance.
                if kind != SPEI_START_INPUT_STREAM.0 && kind != SPEI_END_INPUT_STREAM.0 {
                    return Err(failure("unexpected purge stream event"));
                }
                return Ok(None);
            }
            if Some(event.ulStreamNum) != operation.stream {
                return Err(failure("unexpected SAPI stream identity"));
            }
            if kind == SPEI_START_INPUT_STREAM.0 && !operation.started && !operation.ended {
                operation.started = true;
                return Ok(Some(StreamObservation::Started(operation.identity)));
            }
            if kind == SPEI_END_INPUT_STREAM.0 && !operation.ended {
                operation.ended = true;
                return Ok(None);
            }
            return Err(failure("unexpected SAPI event order"));
        }
        // Completion event is a borrowed handle owned by this exact voice.
        // Zero timeout, no release of this handle by the caller.
        let done = unsafe { WaitForSingleObject(voice.SpeakCompleteEvent(), 0) };
        if done == WAIT_TIMEOUT {
            return Ok(None);
        }
        if done != WAIT_OBJECT_0 {
            return Err(failure("SAPI completion event failed"));
        }
        let mut status = SPVOICESTATUS::default();
        unsafe { voice.GetStatus(&mut status, std::ptr::null_mut()) }.map_err(failure)?;
        let last = operation
            .purge
            .or(operation.stream)
            .ok_or_else(unsupported)?;
        if status.ulLastStreamQueued != last || status.dwRunningState != SPRS_DONE.0 as u32 {
            return Ok(None);
        }
        let terminal = if operation.purge.is_some() {
            NativeTerminal::Cancelled
        } else if !operation.ended {
            // No original end event, even if the voice appears idle.
            return Ok(None);
        } else if status.hrLastResult.is_err() {
            NativeTerminal::Failed
        } else if operation.started {
            NativeTerminal::Completed
        } else {
            NativeTerminal::Unknown
        };
        let identity = operation.identity;
        selected.operation = None;
        Ok(Some(StreamObservation::Drained(identity, terminal)))
    }
}

impl SynthesizerFactory for TaggedSapiFactory {
    fn make(&self, kind: Synthesizer) -> Result<Box<dyn TtsEngine>, TtsError> {
        if kind != Synthesizer::Sapi5 {
            return Err(unsupported());
        }
        let mut selected = self.selected.try_lock().map_err(failure)?;
        if selected.is_some() {
            return Err(unsupported());
        }
        let engine = Sapi5Engine::new_on_initialized_mta()?;
        // SAFETY: private fresh voice, exact start/end interest only.
        unsafe { engine.voice.SetInterest(INTEREST, INTEREST) }.map_err(failure)?;
        *selected = Some(SelectedVoice {
            engine,
            original_thread: thread::current().id(),
            operation: None,
            last_stream: 0,
        });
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
        if pitch != 0
            || mark.is_some_and(|mark| mark != identity.tag().id())
            || text.is_empty()
            || text.contains(['\0', '\u{001d}', '\u{001e}'])
            || text.encode_utf16().count() >= UTF16_CAPACITY
        {
            return Err(unsupported());
        }
        self.with_voice(|selected| {
            if selected.operation.is_some() {
                return Err(unsupported());
            }
            let mut wide = [0u16; UTF16_CAPACITY];
            for (target, unit) in wide.iter_mut().zip(text.encode_utf16()) {
                *target = unit;
            }
            let mut stream = 0u32;
            selected.operation = Some(Operation {
                identity,
                stream: None,
                purge: None,
                started: false,
                ended: false,
            });
            // SAFETY: original fixed-capacity, null-terminated input. The
            // W2 caller reserved backing before this call. SAPI copies it
            // before returning; opaque native allocations are not measured.
            unsafe {
                selected.engine.voice.Speak(
                    PCWSTR(wide.as_ptr()),
                    (SPF_ASYNC.0 | SPF_IS_NOT_XML.0) as u32,
                    Some(&mut stream),
                )
            }
            .map_err(failure)?;
            if stream <= selected.last_stream {
                return Err(failure("SAPI stream number not fresh"));
            }
            selected.last_stream = stream;
            selected.operation.as_mut().ok_or_else(unsupported)?.stream = Some(stream);
            Ok(())
        })
    }

    fn control_tagged(
        &mut self,
        identity: NativeOperationIdentity,
        control: NativePlaybackControl,
    ) -> Result<(), TtsError> {
        self.with_voice(|selected| {
            let operation = selected.operation.as_mut().ok_or_else(unsupported)?;
            if operation.identity != identity
                || operation.purge.is_some()
                || control != NativePlaybackControl::Stop
            {
                return Err(unsupported());
            }
            let empty = [0u16; 1];
            let mut purge = 0u32;
            // SAFETY: this private voice owns only the exact operation.
            // No other client/voice is purged. Return is not terminal.
            unsafe {
                selected.engine.voice.Speak(
                    PCWSTR(empty.as_ptr()),
                    (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0 | SPF_IS_NOT_XML.0) as u32,
                    Some(&mut purge),
                )
            }
            .map_err(failure)?;
            if purge <= selected.last_stream {
                return Err(failure("SAPI purge stream number not fresh"));
            }
            selected.last_stream = purge;
            operation.purge = Some(purge);
            Ok(())
        })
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
        self.with_voice(|v| v.engine.set_rate(rate))
    }
    fn get_rate(&self) -> i32 {
        0
    }
    fn set_volume(&mut self, volume: u16) -> Result<(), TtsError> {
        self.with_voice(|v| v.engine.set_volume(volume))
    }
    fn get_volume(&self) -> u16 {
        100
    }
    fn is_speaking(&self) -> bool {
        self.with_voice(|v| Ok(v.operation.is_some()))
            .unwrap_or(true)
    }
    fn get_voices(&self) -> Vec<VoiceInfo> {
        Vec::new()
    }
    fn set_voice(&mut self, voice: &str) -> Result<(), TtsError> {
        self.with_voice(|v| v.engine.set_voice(voice))
    }
    fn wait_until_done(&mut self, _: u32) -> Result<(), TtsError> {
        Err(unsupported())
    }
}
