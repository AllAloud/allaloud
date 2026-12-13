//! Explicit default render endpoint prerequisites on the original native owner.
//! Device existence is a prerequisite, not a health or playback receipt.
//! The exact SAPI audio object and token are checked independently from
//! Core Audio's default endpoint; no claim of a proven mapping between them.
use super::{Sapi5Engine, TtsError};
fn failure(message: impl std::fmt::Display) -> TtsError {
    TtsError::SynthesisFailed(message.to_string())
}
fn stage(operation: &str, error: impl std::fmt::Display) -> TtsError {
    failure(format!("{operation}: {error}"))
}
use windows::{
    core::{IUnknown, Interface},
    Win32::{
        Media::{
            Audio::{
                eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
            },
            Speech::ISpAudio,
        },
        System::Com::{CoCreateInstance, CLSCTX_ALL},
    },
};

const MAX_ID_BYTES: usize = 4096;

fn bounded_id(id: String) -> Result<String, TtsError> {
    if id.is_empty() || id.len() > MAX_ID_BYTES {
        return Err(failure("invalid bounded native route identity"));
    }
    Ok(id)
}

fn default_endpoint_id(inventory: bool) -> Result<String, TtsError> {
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|e| stage("Core Audio enumerator", e))?;
    // Read-only inventory, independent of the default query. A non-default
    // active device does not authorize automatic selection of that device.
    if inventory {
        let active = unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }
            .map_err(|e| stage("enumerate existing active render endpoints", e))?;
        let count = unsafe { active.GetCount() }.map_err(|e| stage("active endpoint count", e))?;
        eprintln!("SAPI endpoint inventory: active_render_endpoints={count}; no system configuration changes");
    }
    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
        .map_err(|e| stage("real render endpoint required (no fallback)", e))?;
    let state = unsafe { device.GetState() }.map_err(|e| stage("render endpoint state", e))?;
    if state != DEVICE_STATE_ACTIVE {
        return Err(failure("default render endpoint is not active"));
    }
    let id = unsafe { device.GetId() }.map_err(|e| stage("render endpoint identity", e))?;
    bounded_id(super::owned(id))
}

fn output_identity(engine: &Sapi5Engine) -> Result<(usize, String), TtsError> {
    let stream = unsafe { engine.voice.GetOutputStream() }
        .map_err(|e| stage("actual SAPI audio output stream", e))?;
    // Refuse a file or arbitrary stream masquerading as audio output.
    let audio = stream
        .cast::<ISpAudio>()
        .map_err(|e| stage("selected stream does not expose ISpAudio", e))?;
    let identity = audio
        .cast::<IUnknown>()
        .map_err(|e| stage("SAPI audio identity", e))?;
    let token = unsafe { engine.voice.GetOutputObjectToken() }
        .map_err(|e| stage("actual SAPI audio output token", e))?;
    let token_id = unsafe { token.GetId() }.map_err(|e| stage("SAPI audio token identity", e))?;
    Ok((
        identity.as_raw() as usize,
        bounded_id(super::owned(token_id))?,
    ))
}

pub(super) struct EndpointIdentity {
    endpoint: String,
    sapi_stream: usize,
    sapi_token: String,
}

impl EndpointIdentity {
    pub(super) fn open(engine: &Sapi5Engine) -> Result<Self, TtsError> {
        let endpoint = default_endpoint_id(true)?;
        // Explicitly select the documented default audio route. No system
        // setting is changed, no file or silent fallback is permitted.
        unsafe { engine.voice.SetOutput(None::<&IUnknown>, false) }
            .map_err(|e| stage("ISpVoice::SetOutput(default audio)", e))?;
        let (sapi_stream, sapi_token) = output_identity(engine)?;
        let identity = Self {
            endpoint,
            sapi_stream,
            sapi_token,
        };
        identity.validate(engine)?;
        eprintln!("SAPI endpoint prerequisite: active default device and actual ISpAudio/token independently verified; no health or acoustic claim");
        Ok(identity)
    }

    pub(super) fn validate(&self, engine: &Sapi5Engine) -> Result<(), TtsError> {
        let (stream, token) = output_identity(engine)?;
        if stream != self.sapi_stream
            || token != self.sapi_token
            || default_endpoint_id(false)? != self.endpoint
        {
            return Err(failure(
                "original SAPI output or independently observed default endpoint changed",
            ));
        }
        Ok(())
    }
}
