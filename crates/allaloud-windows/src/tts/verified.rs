//! Verified local Windows speech output (OneCore and SAPI 5) with exact voice
//! selection/readback, bounded output queue (capacity 32), generation-safe
//! cancellation, voice switching, and accurately labeled async submission
//! latency receipts. No silent fallback.
use super::onecore::OneCoreEngine;
use super::sapi5::Sapi5Engine;
use allaloud_runtime::{LatencyRing, LatencySummary, SessionGate, TtsEngine, TtsError};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_QUEUED_UTTERANCES: usize = 32;

enum VerifiedBackend {
    Sapi5(Sapi5Engine),
    OneCore(OneCoreEngine),
}

impl VerifiedBackend {
    fn name(&self) -> &'static str {
        match self {
            Self::Sapi5(_) => "sapi5",
            Self::OneCore(_) => "onecore",
        }
    }

    fn speak(&mut self, text: &str, interrupt: bool) -> Result<(), TtsError> {
        match self {
            Self::Sapi5(e) => e.speak(text, interrupt),
            Self::OneCore(e) => e.speak(text, interrupt),
        }
    }

    fn stop(&mut self) -> Result<(), TtsError> {
        match self {
            Self::Sapi5(e) => e.stop(),
            Self::OneCore(e) => e.stop(),
        }
    }

    fn is_speaking(&self) -> bool {
        match self {
            Self::Sapi5(e) => e.is_speaking(),
            Self::OneCore(e) => e.is_speaking(),
        }
    }

    fn wait_until_done(&mut self, timeout_ms: u32) -> Result<(), TtsError> {
        match self {
            Self::Sapi5(e) => e.wait_until_done(timeout_ms),
            Self::OneCore(e) => e.wait_until_done(timeout_ms),
        }
    }
}

/// Verified local OneCore voice IDs for opt-in EN/HE/RU script-run switching.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScriptVoices {
    pub en: String,
    pub he: String,
    pub ru: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ScriptLang {
    En,
    He,
    Ru,
}

fn char_script_lang(c: char) -> Option<ScriptLang> {
    match c {
        '\u{0590}'..='\u{05FF}' => Some(ScriptLang::He),
        '\u{0400}'..='\u{04FF}' => Some(ScriptLang::Ru),
        'A'..='Z' | 'a'..='z' => Some(ScriptLang::En),
        _ => None,
    }
}

/// Split mixed EN/HE/RU text into ordered `(voice_id, segment)` runs while
/// keeping neutral punctuation/digits attached to the active run.
pub fn split_script_runs(text: &str, voices: &ScriptVoices) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut current_lang: Option<ScriptLang> = None;
    let mut buf = String::new();
    let voice_for = |lang: ScriptLang| -> String {
        match lang {
            ScriptLang::En => voices.en.clone(),
            ScriptLang::He => voices.he.clone(),
            ScriptLang::Ru => voices.ru.clone(),
        }
    };
    for ch in text.chars() {
        if let Some(lang) = char_script_lang(ch) {
            if let Some(prev) = current_lang {
                if prev != lang && !buf.trim().is_empty() {
                    out.push((voice_for(prev), std::mem::take(&mut buf)));
                }
            }
            current_lang = Some(lang);
        }
        buf.push(ch);
    }
    if !buf.trim().is_empty() {
        let lang = current_lang.unwrap_or(ScriptLang::En);
        out.push((voice_for(lang), buf));
    }
    out
}

#[derive(Clone, Debug)]
struct QueuedUtterance {
    text: String,
    voice_id: Option<String>,
    rate: Option<i16>,
    interrupt: bool,
    epoch: u64,
}

/// Content-free receipt of verified SAPI 5 speech execution.
/// `submission_latency` measures asynchronous `ISpVoice::Speak(SPF_ASYNC)` call
/// return time, NOT audible audio onset.
#[derive(Clone, Debug, Default)]
pub struct VerifiedSapiReceipt {
    pub voice_id: String,
    pub voice_name: String,
    pub spoken_count: u64,
    pub interrupted_count: u64,
    pub speech_errors: u64,
    pub dropped_overflow: u64,
    pub stale_dropped: u64,
    pub applied_rate_milli: Option<u32>,
    pub applied_volume: Option<u16>,
    pub submission_latency: LatencySummary,
    pub idle_on_exit: bool,
}

/// Generation-fenced, verified local Windows speech driver (OneCore / SAPI 5)
/// for supervised sessions.
pub struct VerifiedSapi5 {
    engine: VerifiedBackend,
    gate: Arc<SessionGate>,
    voice_id: String,
    voice_name: String,
    script_voices: Option<ScriptVoices>,
    canonical_resolution: Option<allaloud_runtime::speech::multilingual::SafeProfileResolution>,
    allow_safe_fallback: bool,
    source_revision: u64,
    active_logical_rate: Option<i16>,
    applied_rate_milli: Option<u32>,
    applied_volume: Option<u16>,
    queue: VecDeque<QueuedUtterance>,
    spoken_count: u64,
    interrupted_count: u64,
    speech_errors: u64,
    dropped_overflow: u64,
    stale_dropped: u64,
    submission_ms: LatencyRing,
}

impl VerifiedSapi5 {
    /// Initialize verified local Windows speech strictly:
    /// - When `requested_voice` is provided, matches exact ID or exact Name in
    ///   OneCore first (supporting Windows 10/11 system language voices such as
    ///   Hebrew `Microsoft Asaf` and Russian voices), then SAPI 5 with live COM
    ///   `GetVoice()->GetId()` readback. Never silently falls back on mismatch.
    /// - When `requested_voice` is `None`, verifies SAPI 5 active default voice
    ///   readback.
    pub fn start(gate: Arc<SessionGate>, requested_voice: Option<&str>) -> Result<Self, TtsError> {
        if let Some(wanted) = requested_voice {
            if let Ok(mut oc) = OneCoreEngine::new() {
                let oc_voices = oc.get_voices();
                if let Some(found) = oc_voices
                    .iter()
                    .find(|v| v.id == wanted || v.name == wanted)
                {
                    oc.set_voice(&found.id)?;
                    return Ok(Self {
                        engine: VerifiedBackend::OneCore(oc),
                        gate,
                        voice_id: found.id.clone(),
                        voice_name: found.name.clone(),
                        script_voices: None,
                        canonical_resolution: None,
                        allow_safe_fallback: false,
                        source_revision: 1,
                        active_logical_rate: None,
                        applied_rate_milli: None,
                        applied_volume: None,
                        queue: VecDeque::with_capacity(MAX_QUEUED_UTTERANCES),
                        spoken_count: 0,
                        interrupted_count: 0,
                        speech_errors: 0,
                        dropped_overflow: 0,
                        stale_dropped: 0,
                        submission_ms: LatencyRing::new(256),
                    });
                }
            }
        }

        let mut engine = Sapi5Engine::new()?;
        let voices = engine.get_voices();
        if voices.is_empty() {
            return Err(TtsError::InitFailed(
                "No local SAPI 5 voices installed".into(),
            ));
        }
        let (voice_id, voice_name) = if let Some(wanted) = requested_voice {
            let found = voices
                .iter()
                .find(|v| v.id == wanted || v.name == wanted)
                .ok_or_else(|| TtsError::VoiceNotFound(wanted.to_owned()))?;
            engine.set_voice(&found.id)?;
            let readback = engine.active_voice_id().ok_or_else(|| {
                TtsError::InitFailed("SAPI 5 GetVoice readback failed after SetVoice".into())
            })?;
            if readback != found.id {
                return Err(TtsError::InitFailed(
                    "SAPI 5 active voice readback did not match requested voice".into(),
                ));
            }
            (readback, found.name.clone())
        } else {
            let readback = engine.active_voice_id().ok_or_else(|| {
                TtsError::InitFailed("SAPI 5 active default voice readback unavailable".into())
            })?;
            let found = voices.iter().find(|v| v.id == readback).ok_or_else(|| {
                TtsError::InitFailed(
                    "SAPI 5 active default voice not present in enumerated voices".into(),
                )
            })?;
            (readback, found.name.clone())
        };
        Ok(Self {
            engine: VerifiedBackend::Sapi5(engine),
            gate,
            voice_id,
            voice_name,
            script_voices: None,
            canonical_resolution: None,
            allow_safe_fallback: false,
            source_revision: 1,
            active_logical_rate: None,
            applied_rate_milli: None,
            applied_volume: None,
            queue: VecDeque::with_capacity(MAX_QUEUED_UTTERANCES),
            spoken_count: 0,
            interrupted_count: 0,
            speech_errors: 0,
            dropped_overflow: 0,
            stale_dropped: 0,
            submission_ms: LatencyRing::new(256),
        })
    }

    /// Start from a canonical persisted [`allaloud_core::settings::VoiceSettings`]
    /// profile on the requested local Windows provider (`WindowsOneCore` or
    /// `WindowsSapi5`), verifying offline eligibility (refusing `RemoteOnly`
    /// Edge/Natural voices) and live voice/rate/volume readback before speaking.
    pub fn start_from_settings(
        gate: Arc<SessionGate>,
        settings: &allaloud_core::settings::VoiceSettings,
        provider: allaloud_core::settings::multilingual::Provider,
        allow_safe_fallback: bool,
    ) -> Result<
        (
            Self,
            Vec<allaloud_runtime::speech::multilingual::VoiceFallbackNotice>,
        ),
        TtsError,
    > {
        if !(-10..=10).contains(&settings.rate) || settings.volume > 100 {
            return Err(TtsError::InitFailed(
                "speech rate or volume out of range".into(),
            ));
        }
        let catalog = super::catalog::enumerate_provider_catalog(provider)?;
        let default_rate = i16::try_from(settings.rate).unwrap_or(0);
        let resolution = allaloud_runtime::speech::multilingual::resolve_with_safe_fallback(
            settings.multilingual.as_ref(),
            settings.voice.as_deref(),
            default_rate,
            provider,
            &catalog,
            1,
            allow_safe_fallback,
        )
        .map_err(|_| TtsError::InitFailed("canonical profile resolution failed".into()))?;

        if resolution.mode != allaloud_core::settings::multilingual::Mode::Off
            && !allow_safe_fallback
            && resolution
                .statuses
                .iter()
                .any(|s| *s != allaloud_runtime::speech::multilingual::VoiceStatus::Ready)
            && resolution.fallback_language.is_none()
        {
            return Err(TtsError::VoiceNotFound(
                "one or more configured multilingual voices are not locally installed".into(),
            ));
        }

        let initial_voice = resolution
            .default_voice
            .as_ref()
            .or_else(|| resolution.language_voices.iter().flatten().next())
            .ok_or_else(|| TtsError::VoiceNotFound("no verified local voice available".into()))?;

        let (engine, voice_id, voice_name) = match provider {
            allaloud_core::settings::multilingual::Provider::WindowsOneCore => {
                let mut oc = OneCoreEngine::new()?;
                let voices = oc.get_voices();
                let found = voices
                    .iter()
                    .find(|v| v.id == initial_voice.opaque_id)
                    .ok_or_else(|| TtsError::VoiceNotFound(initial_voice.opaque_id.clone()))?;
                oc.set_voice(&found.id)?;
                (
                    VerifiedBackend::OneCore(oc),
                    found.id.clone(),
                    found.name.clone(),
                )
            }
            allaloud_core::settings::multilingual::Provider::WindowsSapi5 => {
                let mut s5 = Sapi5Engine::new()?;
                let voices = s5.get_voices();
                let found = voices
                    .iter()
                    .find(|v| v.id == initial_voice.opaque_id)
                    .ok_or_else(|| TtsError::VoiceNotFound(initial_voice.opaque_id.clone()))?;
                s5.set_voice(&found.id)?;
                let readback = s5.active_voice_id().ok_or_else(|| {
                    TtsError::InitFailed("SAPI 5 GetVoice readback failed".into())
                })?;
                if readback != found.id {
                    return Err(TtsError::InitFailed(
                        "SAPI 5 active voice readback mismatch".into(),
                    ));
                }
                (VerifiedBackend::Sapi5(s5), readback, found.name.clone())
            }
            allaloud_core::settings::multilingual::Provider::MacAvSpeech
            | allaloud_core::settings::multilingual::Provider::LinuxSpeechDispatcher => {
                return Err(TtsError::InitFailed(
                    "unsupported provider on Windows".into(),
                ));
            }
        };

        let notices = resolution.fallback_notices.clone();
        let mut drv = Self {
            engine,
            gate,
            voice_id,
            voice_name,
            script_voices: None,
            canonical_resolution: Some(resolution),
            allow_safe_fallback,
            source_revision: 1,
            active_logical_rate: None,
            applied_rate_milli: None,
            applied_volume: None,
            queue: VecDeque::with_capacity(MAX_QUEUED_UTTERANCES),
            spoken_count: 0,
            interrupted_count: 0,
            speech_errors: 0,
            dropped_overflow: 0,
            stale_dropped: 0,
            submission_ms: LatencyRing::new(256),
        };
        let _ = drv.set_rate(settings.rate)?;
        let _ = drv.set_volume(settings.volume)?;
        Ok((drv, notices))
    }

    /// Start OneCore with strictly verified local EN/HE/RU voices using the
    /// canonical `allaloud-language` profile planner on the single OneCore owner.
    /// Refuses if ANY requested voice is not installed locally.
    pub fn start_multilingual(
        gate: Arc<SessionGate>,
        en: &str,
        he: &str,
        ru: &str,
    ) -> Result<Self, TtsError> {
        let oc = OneCoreEngine::new()?;
        let voices = oc.get_voices();
        let resolve = |wanted: &str| -> Result<String, TtsError> {
            voices
                .iter()
                .find(|v| v.id == wanted || v.name == wanted)
                .map(|v| v.id.clone())
                .ok_or_else(|| TtsError::VoiceNotFound(wanted.to_owned()))
        };
        let en_id = resolve(en)?;
        let he_id = resolve(he)?;
        let ru_id = resolve(ru)?;
        let settings = allaloud_runtime::speech::multilingual::canonical_multilingual_settings(
            allaloud_core::settings::multilingual::Provider::WindowsOneCore,
            allaloud_core::settings::multilingual::Mode::Auto,
            allaloud_core::settings::multilingual::Language::English,
            Some(allaloud_core::settings::multilingual::Language::English),
            Some(&en_id),
            Some(&he_id),
            Some(&ru_id),
            0,
            0,
            0,
            100,
        );
        let (mut drv, _) = Self::start_from_settings(
            gate,
            &settings,
            allaloud_core::settings::multilingual::Provider::WindowsOneCore,
            false,
        )?;
        drv.script_voices = Some(ScriptVoices {
            en: en_id,
            he: he_id,
            ru: ru_id,
        });
        Ok(drv)
    }

    /// Reload canonical `VoiceSettings` live: immediately cancels active speech
    /// (bumping `output_epoch` so stale items cannot play) and re-resolves
    /// against the live native catalog.
    pub fn reload_settings(
        &mut self,
        settings: &allaloud_core::settings::VoiceSettings,
        allow_safe_fallback: bool,
    ) -> Result<Vec<allaloud_runtime::speech::multilingual::VoiceFallbackNotice>, TtsError> {
        if !(-10..=10).contains(&settings.rate) || settings.volume > 100 {
            return Err(TtsError::InitFailed(
                "speech rate or volume out of range".into(),
            ));
        }
        let _ = self.cancel_all();
        let provider = match self.engine {
            VerifiedBackend::OneCore(_) => {
                allaloud_core::settings::multilingual::Provider::WindowsOneCore
            }
            VerifiedBackend::Sapi5(_) => {
                allaloud_core::settings::multilingual::Provider::WindowsSapi5
            }
        };
        let catalog = super::catalog::enumerate_provider_catalog(provider)?;
        let next_gen = self
            .canonical_resolution
            .as_ref()
            .map_or(1, |r| r.generation.saturating_add(1).max(1));
        let default_rate = i16::try_from(settings.rate).unwrap_or(0);
        let resolution = allaloud_runtime::speech::multilingual::resolve_with_safe_fallback(
            settings.multilingual.as_ref(),
            settings.voice.as_deref(),
            default_rate,
            provider,
            &catalog,
            next_gen,
            allow_safe_fallback,
        )
        .map_err(|_| TtsError::InitFailed("canonical profile reload failed".into()))?;
        let notices = resolution.fallback_notices.clone();
        self.canonical_resolution = Some(resolution);
        self.allow_safe_fallback = allow_safe_fallback;
        let _ = self.set_rate(settings.rate)?;
        let _ = self.set_volume(settings.volume)?;
        Ok(notices)
    }

    pub fn backend_name(&self) -> &'static str {
        self.engine.name()
    }

    /// Set logical speech rate (-10..=10) and verify actual synthesizer readback
    /// (WinRT `SpeechSynthesizerOptions::SpeakingRate` or COM `ISpVoice::GetRate`).
    /// Rejects out-of-range values explicitly rather than silently clamping.
    pub fn set_rate(&mut self, rate: i32) -> Result<u32, TtsError> {
        if !(-10..=10).contains(&rate) {
            return Err(TtsError::InitFailed(format!(
                "speech rate {rate} out of range -10..=10"
            )));
        }
        let readback_milli = match &mut self.engine {
            VerifiedBackend::OneCore(oc) => oc.set_rate_verified(rate)?,
            VerifiedBackend::Sapi5(s5) => {
                s5.set_rate(rate)?;
                let actual = s5.get_rate();
                if actual != rate {
                    return Err(TtsError::InitFailed(
                        "SAPI 5 GetRate readback did not match requested rate".into(),
                    ));
                }
                // Express SAPI -10..=10 on the same thousandths scale as OneCore (500..=3000)
                // while preserving exactness check above.
                (super::onecore::speaking_rate(actual) * 1000.0)
                    .round()
                    .max(0.0) as u32
            }
        };
        self.active_logical_rate = i16::try_from(rate).ok();
        self.applied_rate_milli = Some(readback_milli);
        if let Some(ref mut res) = self.canonical_resolution {
            if let Some(r) = self.active_logical_rate {
                if let Some(ref mut def) = res.default_voice {
                    def.rate = r;
                }
                for slot in res.language_voices.iter_mut().flatten() {
                    slot.rate = r;
                }
            }
        }
        Ok(readback_milli)
    }

    /// Set logical speech volume (0..=100) and verify actual synthesizer readback
    /// (WinRT `SpeechSynthesizerOptions::AudioVolume` or COM `ISpVoice::GetVolume`).
    pub fn set_volume(&mut self, volume: u16) -> Result<u16, TtsError> {
        if volume > 100 {
            return Err(TtsError::InitFailed(format!(
                "speech volume {volume} out of range 0..=100"
            )));
        }
        let readback = match &mut self.engine {
            VerifiedBackend::OneCore(oc) => oc.set_volume_verified(volume)?,
            VerifiedBackend::Sapi5(s5) => {
                s5.set_volume(volume)?;
                let actual = s5.get_volume();
                if actual != volume {
                    return Err(TtsError::InitFailed(
                        "SAPI 5 GetVolume readback did not match requested volume".into(),
                    ));
                }
                actual
            }
        };
        self.applied_volume = Some(readback);
        Ok(readback)
    }

    /// Generation-safe strict voice switch on the active backend. Refuses
    /// unknown voices without mutating the active voice or silently falling back.
    pub fn switch_voice(&mut self, wanted: &str) -> Result<(), TtsError> {
        if self.gate.is_retired() {
            return Err(TtsError::SynthesisFailed("session gate retired".into()));
        }
        let (new_id, new_name) = match &self.engine {
            VerifiedBackend::OneCore(oc) => oc
                .get_voices()
                .into_iter()
                .find(|v| v.id == wanted || v.name == wanted)
                .map(|v| (v.id, v.name))
                .ok_or_else(|| TtsError::VoiceNotFound(wanted.to_owned()))?,
            VerifiedBackend::Sapi5(s5) => s5
                .get_voices()
                .into_iter()
                .find(|v| v.id == wanted || v.name == wanted)
                .map(|v| (v.id, v.name))
                .ok_or_else(|| TtsError::VoiceNotFound(wanted.to_owned()))?,
        };
        let _ = self.cancel_all();
        match &mut self.engine {
            VerifiedBackend::OneCore(oc) => {
                oc.set_voice(&new_id)?;
            }
            VerifiedBackend::Sapi5(s5) => {
                s5.set_voice(&new_id)?;
                let readback = s5.active_voice_id().ok_or_else(|| {
                    TtsError::InitFailed("SAPI 5 GetVoice readback failed after switch".into())
                })?;
                if readback != new_id {
                    return Err(TtsError::InitFailed(
                        "SAPI 5 voice switch readback mismatch".into(),
                    ));
                }
            }
        }
        self.voice_id = new_id;
        self.voice_name = new_name;
        Ok(())
    }

    pub fn voice_id(&self) -> &str {
        &self.voice_id
    }

    pub fn voice_name(&self) -> &str {
        &self.voice_name
    }

    pub fn speech_errors(&self) -> u64 {
        self.speech_errors
    }

    /// Enqueue an utterance in the bounded queue. Interrupts advance the output
    /// epoch and flush prior queued items immediately.
    pub fn enqueue(&mut self, text: &str, interrupt: bool) -> bool {
        if self.gate.is_retired() {
            return false;
        }
        let clean = text.replace(['\u{001d}', '\u{001e}'], "");
        if clean.trim().is_empty() {
            return true;
        }
        let epoch = if interrupt {
            self.queue.clear();
            self.interrupted_count = self.interrupted_count.saturating_add(1);
            self.gate.advance_output_epoch()
        } else {
            self.gate.output_epoch()
        };
        self.source_revision = self.source_revision.saturating_add(1).max(1);
        let segments: Vec<(Option<String>, Option<i16>, String)> =
            if let Some(ref res) = self.canonical_resolution {
                match super::catalog::plan_windows_segments(
                    &clean,
                    res,
                    self.source_revision,
                    self.allow_safe_fallback,
                ) {
                    Ok(planned) => planned
                        .into_iter()
                        .map(|s| (Some(s.voice_id), Some(s.rate), s.text))
                        .collect(),
                    Err(_) => {
                        self.speech_errors = self.speech_errors.saturating_add(1);
                        return false;
                    }
                }
            } else if let Some(ref sv) = self.script_voices {
                split_script_runs(&clean, sv)
                    .into_iter()
                    .map(|(v, s)| (Some(v), self.active_logical_rate, s))
                    .collect()
            } else {
                vec![(None, self.active_logical_rate, clean)]
            };
        for (idx, (voice_opt, rate_opt, seg)) in segments.into_iter().enumerate() {
            if self.queue.len() >= MAX_QUEUED_UTTERANCES {
                self.dropped_overflow = self.dropped_overflow.saturating_add(1);
                return false;
            }
            self.queue.push_back(QueuedUtterance {
                text: seg,
                voice_id: voice_opt,
                rate: rate_opt,
                interrupt: interrupt && idx == 0,
                epoch,
            });
        }
        true
    }

    /// Immediately cancel ongoing speech, flush queued items, and advance output epoch.
    pub fn cancel_all(&mut self) -> Result<(), TtsError> {
        self.queue.clear();
        let _ = self.gate.advance_output_epoch();
        self.interrupted_count = self.interrupted_count.saturating_add(1);
        let res = self.engine.stop();
        if res.is_err() {
            self.speech_errors = self.speech_errors.saturating_add(1);
        }
        res
    }

    /// Pump at most one ready utterance to SAPI 5 while discarding stale-epoch items.
    /// Propagates native SAPI errors and records them in `speech_errors`.
    pub fn pump(&mut self) -> Result<(), TtsError> {
        if self.gate.is_retired() {
            self.queue.clear();
            return Ok(());
        }
        let Some(front) = self.queue.front() else {
            return Ok(());
        };
        if !front.interrupt && self.engine.is_speaking() {
            return Ok(());
        }
        let Some(item) = self.queue.pop_front() else {
            return Ok(());
        };
        if !self.gate.accept_output_callback(item.epoch) {
            self.stale_dropped = self.stale_dropped.saturating_add(1);
            return Ok(());
        }
        if let Some(ref target_voice) = item.voice_id {
            if *target_voice != self.voice_id {
                let res = match &mut self.engine {
                    VerifiedBackend::OneCore(ref mut oc) => oc.set_voice(target_voice),
                    VerifiedBackend::Sapi5(ref mut s5) => {
                        s5.set_voice(target_voice).and_then(|()| {
                            if s5.active_voice_id().as_deref() == Some(target_voice.as_str()) {
                                Ok(())
                            } else {
                                Err(TtsError::InitFailed(
                                    "SAPI 5 switch readback mismatch".into(),
                                ))
                            }
                        })
                    }
                };
                if let Err(err) = res {
                    self.speech_errors = self.speech_errors.saturating_add(1);
                    return Err(err);
                }
                self.voice_id = target_voice.clone();
            }
        }
        if let Some(target_rate) = item.rate {
            if self.active_logical_rate != Some(target_rate) {
                let readback_milli = match &mut self.engine {
                    VerifiedBackend::OneCore(oc) => oc.set_rate_verified(i32::from(target_rate))?,
                    VerifiedBackend::Sapi5(s5) => {
                        s5.set_rate(i32::from(target_rate))?;
                        let actual = s5.get_rate();
                        if actual != i32::from(target_rate) {
                            self.speech_errors = self.speech_errors.saturating_add(1);
                            return Err(TtsError::InitFailed(
                                "SAPI 5 per-language rate readback mismatch".into(),
                            ));
                        }
                        (super::onecore::speaking_rate(actual) * 1000.0)
                            .round()
                            .max(0.0) as u32
                    }
                };
                self.active_logical_rate = Some(target_rate);
                self.applied_rate_milli = Some(readback_milli);
            }
        }
        let t0 = Instant::now();
        match self.engine.speak(&item.text, item.interrupt) {
            Ok(()) => {
                let elapsed_ms = t0.elapsed().as_millis() as u64;
                self.submission_ms.push(elapsed_ms);
                self.spoken_count = self.spoken_count.saturating_add(1);
                Ok(())
            }
            Err(err) => {
                self.speech_errors = self.speech_errors.saturating_add(1);
                Err(err)
            }
        }
    }

    pub fn is_speaking(&self) -> bool {
        self.engine.is_speaking() || !self.queue.is_empty()
    }

    /// Stop speech, wait boundedly for SAPI 5 idle, and return the content-free receipt.
    pub fn shutdown(mut self, timeout: Duration) -> VerifiedSapiReceipt {
        let _ = self.cancel_all();
        let wait_ms = u32::try_from(timeout.as_millis()).unwrap_or(2000).min(5000);
        if self.engine.wait_until_done(wait_ms).is_err() {
            self.speech_errors = self.speech_errors.saturating_add(1);
        }
        let idle = !self.engine.is_speaking();
        VerifiedSapiReceipt {
            voice_id: self.voice_id,
            voice_name: self.voice_name,
            spoken_count: self.spoken_count,
            interrupted_count: self.interrupted_count,
            speech_errors: self.speech_errors,
            dropped_overflow: self.dropped_overflow,
            stale_dropped: self.stale_dropped,
            applied_rate_milli: self.applied_rate_milli,
            applied_volume: self.applied_volume,
            submission_latency: self.submission_ms.summary(),
            idle_on_exit: idle,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_requested_voice_is_rejected_without_fallback() {
        let gate = SessionGate::new(1);
        let res = VerifiedSapi5::start(gate, Some("AllAloud-NonExistent-Voice-ID-9999"));
        assert!(matches!(res, Err(TtsError::VoiceNotFound(_))));
    }

    #[test]
    fn onecore_voice_selection_and_strict_switch_refuses_unknown() {
        let Ok(oc) = OneCoreEngine::new() else {
            return;
        };
        let Some(first) = oc.get_voices().into_iter().next() else {
            return;
        };
        let gate = SessionGate::new(2);
        let Ok(mut drv) = VerifiedSapi5::start(gate, Some(&first.id)) else {
            panic_free_fail("expected OneCore start to succeed for enumerated voice");
            return;
        };
        assert_eq!(drv.backend_name(), "onecore");
        assert_eq!(drv.voice_id(), first.id);
        let err = drv.switch_voice("AllAloud-NonExistent-Switch-9999");
        assert!(matches!(err, Err(TtsError::VoiceNotFound(_))));
        assert_eq!(drv.voice_id(), first.id);
        assert!(drv.set_rate(11).is_err());
        assert!(drv.set_rate(-11).is_err());
        assert!(drv.set_volume(101).is_err());
        let rate_milli = drv.set_rate(5);
        assert_eq!(rate_milli.ok(), Some(2000));
        let vol = drv.set_volume(60);
        assert_eq!(vol.ok(), Some(60));
        let receipt = drv.shutdown(Duration::from_millis(500));
        assert_eq!(receipt.applied_rate_milli, Some(2000));
        assert_eq!(receipt.applied_volume, Some(60));
    }

    fn panic_free_fail(msg: &str) {
        assert_eq!(msg, "");
    }

    #[test]
    fn split_script_runs_routes_mixed_en_he_ru_without_dropping_neutral_text() {
        let voices = ScriptVoices {
            en: "en".into(),
            he: "he".into(),
            ru: "ru".into(),
        };
        let runs = split_script_runs("Hello world. שלום עולם. Привет мир!", &voices);
        assert_eq!(runs.len(), 3);
        assert_eq!(runs.first().map(|(v, _)| v.as_str()), Some("en"));
        assert_eq!(runs.get(1).map(|(v, _)| v.as_str()), Some("he"));
        assert_eq!(runs.get(2).map(|(v, _)| v.as_str()), Some("ru"));
    }
}
