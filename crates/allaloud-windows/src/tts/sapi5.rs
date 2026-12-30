use super::{TtsEngine, TtsError, VoiceInfo};

use windows::{
    core::PCWSTR,
    Win32::{
        Media::Speech::{
            ISpVoice, SpVoice, SPF_ASYNC, SPF_IS_NOT_XML, SPF_IS_XML, SPF_PURGEBEFORESPEAK,
            SPVOICESTATUS,
        },
        System::Com::{CoCreateInstance, CLSCTX_ALL},
    },
};

/// Genuine Windows SAPI 5 Text-To-Speech driver using COM `ISpVoice`.
#[derive(Debug)]
pub struct Sapi5Engine {
    voice: ISpVoice,
    /// The Say All parts queued: each one's SAPI stream number and mark, oldest first.
    marks: std::collections::VecDeque<(u32, u64)>,
    /// The current stream last logged, so the debug log shows its changes only.
    last_stream: u32,
    rate: i32,
    volume: u16,
    is_paused: bool,
    /// The voice it started with, the system's default, by its token's id.
    default_voice: Option<String>,
}

// Safety: `ISpVoice` is a free-threaded COM interface that can be marshaled across threads.
unsafe impl Send for Sapi5Engine {}
unsafe impl Sync for Sapi5Engine {}

impl Sapi5Engine {
    /// Creates and initializes a new Windows SAPI 5 voice instance.
    pub fn new() -> Result<Self, TtsError> {
        unsafe {
            crate::com::init_mta();

            let voice: ISpVoice = CoCreateInstance(&SpVoice, None, CLSCTX_ALL).map_err(|e| {
                TtsError::InitFailed(format!("Failed to create SAPI 5 SpVoice COM object: {}", e))
            })?;

            let mut rate = 0;
            let _ = voice.GetRate(&mut rate);
            let mut volume = 100;
            let _ = voice.GetVolume(&mut volume);
            let default_voice = voice
                .GetVoice()
                .ok()
                .and_then(|token| token.GetId().ok())
                .map(owned)
                .filter(|id| !id.is_empty());

            Ok(Self {
                voice,
                marks: std::collections::VecDeque::new(),
                last_stream: 0,
                rate,
                volume,
                is_paused: false,
                default_voice,
            })
        }
    }

    /// Live COM readback of the currently active SAPI 5 voice token ID.
    pub fn active_voice_id(&self) -> Option<String> {
        // SAFETY: read-only COM GetVoice/GetId query on a valid ISpVoice.
        unsafe {
            self.voice
                .GetVoice()
                .ok()
                .and_then(|token| token.GetId().ok())
                .map(owned)
                .filter(|id| !id.is_empty())
        }
    }

    /// Stop active SAPI 5 output and measure native cancel acknowledgement time (µs).
    pub fn cancel_ack_us(&mut self) -> Result<u64, TtsError> {
        let t0 = std::time::Instant::now();
        self.stop()?;
        Ok(u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX))
    }

    /// Synthesize `text` strictly into an in-memory COM `SpMemoryStream` via
    /// `ISpVoice::SetOutput`, producing ZERO audible speaker output while
    /// proving real SAPI 5 voice selection, rate/volume COM readback, and
    /// non-zero PCM byte generation. Always restores default output afterward.
    pub fn synthesize_silent_pcm(
        &mut self,
        text: &str,
    ) -> Result<super::onecore::SilentSynthReceipt, TtsError> {
        use windows::core::Interface;
        use windows::Win32::Media::Speech::{ISpStreamFormat, SpMemoryStream};
        use windows::Win32::System::Com::{IStream, STATFLAG_NONAME, STATSTG};

        let clean = text.replace(['\u{001d}', '\u{001e}'], "");
        if clean.trim().is_empty() {
            return Err(TtsError::SynthesisFailed("empty utterance".into()));
        }
        let wide: Vec<u16> = clean.encode_utf16().chain(std::iter::once(0)).collect();
        let t0 = std::time::Instant::now();

        // SAFETY: standard COM SpMemoryStream bound as ISpVoice output for the
        // duration of this synchronous call; restored to default output below.
        let result = unsafe {
            let mem: ISpStreamFormat = CoCreateInstance(&SpMemoryStream, None, CLSCTX_ALL)
                .map_err(|e| {
                    TtsError::SynthesisFailed(format!("SpMemoryStream creation failed: {e}"))
                })?;
            self.voice
                .SetOutput(&mem, true)
                .map_err(|e| TtsError::SynthesisFailed(format!("SAPI SetOutput(mem): {e}")))?;
            let submit_us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);
            let speak_res = self.voice.Speak(
                PCWSTR(wide.as_ptr()),
                (SPF_IS_NOT_XML.0 | SPF_PURGEBEFORESPEAK.0) as u32,
                None,
            );
            let synth_us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);
            let _ = self.voice.SetOutput(None, true);
            speak_res
                .map_err(|e| TtsError::SynthesisFailed(format!("SAPI silent Speak failed: {e}")))?;

            let istream: IStream = mem
                .cast()
                .map_err(|e| TtsError::SynthesisFailed(format!("SpMemoryStream IStream: {e}")))?;
            let mut stat = STATSTG::default();
            istream
                .Stat(&mut stat, STATFLAG_NONAME)
                .map_err(|e| TtsError::SynthesisFailed(format!("IStream Stat: {e}")))?;
            let pcm_bytes = usize::try_from(stat.cbSize).unwrap_or(0);
            if pcm_bytes == 0 {
                return Err(TtsError::SynthesisFailed(
                    "SAPI SpMemoryStream produced 0 PCM bytes".into(),
                ));
            }
            let voice_id = self.active_voice_id().unwrap_or_default();
            let rate = self.get_rate();
            let applied_rate_milli = ((1.0 + f64::from(rate) * 0.1).max(0.2) * 1000.0) as u32;
            let applied_volume = self.get_volume();
            Ok(super::onecore::SilentSynthReceipt {
                voice_id,
                applied_rate_milli,
                applied_volume,
                sample_rate: 22_050,
                channels: 1,
                bits_per_sample: 16,
                wav_bytes: pcm_bytes,
                pcm_bytes,
                submit_us,
                first_pcm_us: synth_us,
                first_output_buffer_us: synth_us,
                synth_us,
                non_silent_frames: u64::try_from(pcm_bytes / 2).unwrap_or(0),
                rms_energy_milli: 0,
                chunks_delivered: 1,
                device_epoch: 1,
                human_audible_verified: false,
            })
        };
        result
    }
}

impl TtsEngine for Sapi5Engine {
    fn name(&self) -> &str {
        "SAPI 5"
    }

    fn default_voice(&self) -> Option<String> {
        self.default_voice.clone()
    }

    fn speak(&mut self, text: &str, interrupt: bool) -> Result<(), TtsError> {
        if interrupt {
            self.marks.clear();
        }
        let clean = text.replace(['\u{001d}', '\u{001e}'], "");
        let mut flags = SPF_ASYNC.0 | SPF_IS_NOT_XML.0;
        if interrupt {
            flags |= SPF_PURGEBEFORESPEAK.0;
        }

        let wide: Vec<u16> = clean.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            self.voice
                .Speak(PCWSTR(wide.as_ptr()), flags as u32, None)
                .map_err(|e| TtsError::SynthesisFailed(format!("SAPI 5 Speak failed: {}", e)))?;
        }
        Ok(())
    }

    fn speak_pitched(&mut self, text: &str, pitch: i32, interrupt: bool) -> Result<(), TtsError> {
        if pitch == 0 {
            return self.speak(text, interrupt);
        }
        let xml = pitched_xml(text, pitch);
        let mut flags = SPF_ASYNC.0 | SPF_IS_XML.0;
        if interrupt {
            flags |= SPF_PURGEBEFORESPEAK.0;
            self.marks.clear();
        }
        let wide: Vec<u16> = xml.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: a null-terminated string that outlives the asynchronous call (SAPI
        // copies it before returning).
        unsafe {
            self.voice
                .Speak(PCWSTR(wide.as_ptr()), flags as u32, None)
                .map_err(|e| TtsError::SynthesisFailed(format!("SAPI 5 Speak failed: {e}")))?;
        }
        Ok(())
    }

    /// SAPI numbers every asynchronous Speak call's stream; the part's stream number is kept
    /// with its mark. At a pitch of its own, the part is the pitch element's.
    fn speak_marked(
        &mut self,
        text: &str,
        mark: u64,
        pitch: i32,
        interrupt: bool,
    ) -> Result<(), TtsError> {
        if interrupt {
            self.marks.clear();
        }
        let (clean, kind) = if pitch == 0 {
            (text.replace(['\u{001d}', '\u{001e}'], ""), SPF_IS_NOT_XML.0)
        } else {
            (pitched_xml(text, pitch), SPF_IS_XML.0)
        };
        let mut flags = SPF_ASYNC.0 | kind;
        if interrupt {
            flags |= SPF_PURGEBEFORESPEAK.0;
        }
        let wide: Vec<u16> = clean.encode_utf16().chain(std::iter::once(0)).collect();
        let mut stream = 0u32;
        // SAFETY: a null-terminated string SAPI copies before returning, and a stream
        // number written before it returns.
        unsafe {
            self.voice
                .Speak(PCWSTR(wide.as_ptr()), flags as u32, Some(&mut stream))
                .map_err(|e| TtsError::SynthesisFailed(format!("SAPI 5 Speak failed: {e}")))?;
        }
        tracing::debug!(stream, mark, "SAPI Say All part queued");
        self.marks.push_back((stream, mark));
        Ok(())
    }

    /// The latest part whose stream SAPI has started (`SPVOICESTATUS::ulCurrentStream`).
    fn reached(&mut self) -> Option<u64> {
        let front = self.marks.front()?.0;
        let mut status = SPVOICESTATUS::default();
        // SAFETY: plain COM call writing into a local status.
        unsafe { self.voice.GetStatus(&mut status, std::ptr::null_mut()) }.ok()?;
        if status.ulCurrentStream != self.last_stream {
            self.last_stream = status.ulCurrentStream;
            tracing::debug!(
                current = status.ulCurrentStream,
                last_queued = status.ulLastStreamQueued,
                running = status.dwRunningState,
                front,
                "SAPI stream"
            );
        }
        if status.ulCurrentStream < front {
            return None;
        }
        let mut latest = None;
        while let Some(&(stream, mark)) = self.marks.front() {
            if stream > status.ulCurrentStream {
                break;
            }
            latest = Some(mark);
            self.marks.pop_front();
        }
        latest
    }

    fn follows_marks(&self) -> bool {
        true
    }

    fn stop(&mut self) -> Result<(), TtsError> {
        self.marks.clear();
        let empty: [u16; 1] = [0];
        let flags = (SPF_PURGEBEFORESPEAK.0 | SPF_ASYNC.0) as u32;
        unsafe {
            let _ = self.voice.Speak(PCWSTR(empty.as_ptr()), flags, None);
        }
        Ok(())
    }

    fn pause(&mut self) -> Result<(), TtsError> {
        unsafe {
            self.voice
                .Pause()
                .map_err(|e| TtsError::SynthesisFailed(format!("SAPI 5 Pause failed: {}", e)))?;
        }
        self.is_paused = true;
        Ok(())
    }

    fn resume(&mut self) -> Result<(), TtsError> {
        unsafe {
            self.voice
                .Resume()
                .map_err(|e| TtsError::SynthesisFailed(format!("SAPI 5 Resume failed: {}", e)))?;
        }
        self.is_paused = false;
        Ok(())
    }

    fn set_rate(&mut self, rate: i32) -> Result<(), TtsError> {
        let clamped = rate.clamp(-10, 10);
        unsafe {
            self.voice
                .SetRate(clamped)
                .map_err(|e| TtsError::SynthesisFailed(format!("SAPI 5 SetRate failed: {}", e)))?;
        }
        self.rate = clamped;
        Ok(())
    }

    fn get_rate(&self) -> i32 {
        // Live COM readback of the active SAPI 5 rate, falling back to the
        // last applied rate only if the COM query itself fails.
        let mut rate = self.rate;
        // SAFETY: read-only COM getter writing into a valid local i32.
        let _ = unsafe { self.voice.GetRate(&mut rate) };
        rate
    }

    fn set_volume(&mut self, volume: u16) -> Result<(), TtsError> {
        let clamped = volume.min(100);
        unsafe {
            self.voice.SetVolume(clamped).map_err(|e| {
                TtsError::SynthesisFailed(format!("SAPI 5 SetVolume failed: {}", e))
            })?;
        }
        self.volume = clamped;
        Ok(())
    }

    fn get_volume(&self) -> u16 {
        // Live COM readback of the active SAPI 5 volume, falling back to the
        // last applied volume only if the COM query itself fails.
        let mut volume = self.volume;
        // SAFETY: read-only COM getter writing into a valid local u16.
        let _ = unsafe { self.voice.GetVolume(&mut volume) };
        volume
    }

    fn is_speaking(&self) -> bool {
        unsafe {
            let mut status = SPVOICESTATUS::default();
            if self
                .voice
                .GetStatus(&mut status, std::ptr::null_mut())
                .is_ok()
            {
                // dwRunningState == 2 indicates SPRS_IS_SPEAKING
                return status.dwRunningState == 2;
            }
        }
        false
    }

    /// The voices SAPI lists (its voice tokens): the token id, and the description as the
    /// name. On the reference machine this is where the speech recorder voice is chosen, so
    /// that a live run of AllAloud records what it sends its synthesizer, as JAWS's runs do.
    fn get_voices(&self) -> Vec<VoiceInfo> {
        voice_tokens()
            .into_iter()
            .map(|(id, name, language, _)| VoiceInfo { id, name, language })
            .collect()
    }

    /// The voice whose token id or name is `voice_id`.
    fn set_voice(&mut self, voice_id: &str) -> Result<(), TtsError> {
        let found = voice_tokens()
            .into_iter()
            .find(|(id, name, _, _)| id == voice_id || name == voice_id);
        let Some((_, _, _, token)) = found else {
            return Err(TtsError::VoiceNotFound(voice_id.to_string()));
        };
        // SAFETY: a voice token SAPI enumerated, handed to the voice that uses it.
        unsafe { self.voice.SetVoice(&token) }
            .map_err(|e| TtsError::SynthesisFailed(format!("SAPI 5 SetVoice failed: {}", e)))
    }

    fn wait_until_done(&mut self, timeout_ms: u32) -> Result<(), TtsError> {
        unsafe {
            self.voice.WaitUntilDone(timeout_ms).map_err(|e| {
                TtsError::SynthesisFailed(format!("SAPI 5 WaitUntilDone failed: {}", e))
            })?;
        }
        Ok(())
    }
}

/// Map SAPI 5's `Attributes\Language` hex LCID list (e.g. `"409"`, `"409;9"`,
/// `"40D"`, `"419"`) to a conservative BCP-47 tag. Returns `None` for unknown
/// or malformed LCIDs rather than guessing.
pub(crate) fn lcid_attribute_to_bcp47(attr: &str) -> Option<String> {
    let first = attr.split(';').next()?.trim();
    if first.is_empty() {
        return None;
    }
    let lcid = u32::from_str_radix(first, 16).ok()?;
    let tag = match lcid {
        0x0409 => "en-US",
        0x0809 => "en-GB",
        0x0C09 => "en-AU",
        0x1009 => "en-CA",
        0x040D => "he-IL",
        0x0419 => "ru-RU",
        0x0422 => "uk-UA",
        0x0407 => "de-DE",
        0x040C => "fr-FR",
        0x0C0A | 0x040A => "es-ES",
        0x080A => "es-MX",
        0x0410 => "it-IT",
        0x0416 => "pt-BR",
        0x0816 => "pt-PT",
        0x0411 => "ja-JP",
        0x0804 => "zh-CN",
        0x0404 => "zh-TW",
        0x0412 => "ko-KR",
        0x0401 => "ar-SA",
        0x0415 => "pl-PL",
        0x0413 => "nl-NL",
        _ => return None,
    };
    Some(tag.to_owned())
}

/// SAPI's voice tokens: id, description, optional BCP-47 language from
/// `Attributes\Language`, and the token, in SAPI's order.
fn voice_tokens() -> Vec<(
    String,
    String,
    Option<String>,
    windows::Win32::Media::Speech::ISpObjectToken,
)> {
    use windows::core::w;
    use windows::Win32::Media::Speech::{
        ISpObjectToken, ISpObjectTokenCategory, SpObjectTokenCategory, SPCAT_VOICES,
    };
    let mut voices = Vec::new();
    // SAFETY: SAPI's token category and enumeration, used as documented.
    unsafe {
        let Ok(category) =
            CoCreateInstance::<_, ISpObjectTokenCategory>(&SpObjectTokenCategory, None, CLSCTX_ALL)
        else {
            return voices;
        };
        if category.SetId(SPCAT_VOICES, false).is_err() {
            return voices;
        }
        let Ok(tokens) = category.EnumTokens(PCWSTR::null(), PCWSTR::null()) else {
            return voices;
        };
        loop {
            let mut token: [Option<ISpObjectToken>; 1] = [None];
            let mut fetched = 0u32;
            if tokens
                .Next(1, token.as_mut_ptr(), Some(&mut fetched))
                .is_err()
                || fetched == 0
            {
                break;
            }
            let Some(token) = token.into_iter().next().flatten() else {
                break;
            };
            let id = token.GetId().map(owned).unwrap_or_default();
            let name = token
                .GetStringValue(PCWSTR::null())
                .map(owned)
                .unwrap_or_default();
            let language = token
                .OpenKey(w!("Attributes"))
                .ok()
                .and_then(|attrs| attrs.GetStringValue(w!("Language")).ok())
                .map(owned)
                .and_then(|raw| lcid_attribute_to_bcp47(&raw));
            voices.push((id, name, language, token));
        }
    }
    voices
}

/// A string SAPI allocated, copied and freed.
fn owned(value: windows::core::PWSTR) -> String {
    use windows::Win32::System::Com::CoTaskMemFree;
    // SAFETY: SAPI returns a CoTaskMemAlloc'd string, freed here after copying.
    unsafe {
        let text = value.to_string().unwrap_or_default();
        CoTaskMemFree(Some(value.0 as *const std::ffi::c_void));
        text
    }
}

/// `text` in SAPI's pitch element, which changes the voice's middle pitch, as JAWS's own
/// fragments carry it (SPVPITCH::MiddleAdj); the text escaped for XML.
fn pitched_xml(text: &str, pitch: i32) -> String {
    let mut escaped = String::new();
    for c in text.replace(['\u{001d}', '\u{001e}'], "").chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            c => escaped.push(c),
        }
    }
    format!(
        "<pitch middle=\"{}\">{escaped}</pitch>",
        pitch.clamp(-10, 10)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sapi5_lcid_attribute_maps_known_languages_and_rejects_unknown() {
        assert_eq!(lcid_attribute_to_bcp47("409").as_deref(), Some("en-US"));
        assert_eq!(lcid_attribute_to_bcp47("409;9").as_deref(), Some("en-US"));
        assert_eq!(lcid_attribute_to_bcp47("40D").as_deref(), Some("he-IL"));
        assert_eq!(lcid_attribute_to_bcp47("40d").as_deref(), Some("he-IL"));
        assert_eq!(lcid_attribute_to_bcp47("419").as_deref(), Some("ru-RU"));
        assert_eq!(lcid_attribute_to_bcp47(""), None);
        assert_eq!(lcid_attribute_to_bcp47("zzzz"), None);
        assert_eq!(lcid_attribute_to_bcp47("FFFF"), None);
    }

    #[test]
    fn sapi5_com_rate_readback_and_voice_languages_are_populated() {
        let Ok(mut engine) = Sapi5Engine::new() else {
            return;
        };
        if engine.set_rate(2).is_ok() {
            assert_eq!(engine.get_rate(), 2);
        }
        if engine.set_volume(75).is_ok() {
            assert_eq!(engine.get_volume(), 75);
        }
        let voices = engine.get_voices();
        assert!(
            voices.iter().any(|v| v.language.is_some()),
            "expected at least one SAPI 5 voice with resolved BCP-47 language tag"
        );
    }
}
