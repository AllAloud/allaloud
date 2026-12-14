use super::{TtsEngine, TtsError, VoiceInfo};

use windows::{
    core::PCWSTR,
    Win32::{
        Media::Speech::{
            ISpVoice, SpVoice, SPF_ASYNC, SPF_IS_NOT_XML, SPF_IS_XML, SPF_PURGEBEFORESPEAK,
            SPRS_DONE, SPVOICESTATUS,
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
    /// Diagnostic only: render one explicitly selected installed voice through
    /// the same SAPI driver as live speech, without requiring an audio endpoint.
    /// Run in a disposable lab process with an external process deadline.
    pub fn render_sample(
        voice_id: &str,
        text: &str,
        path: &std::path::Path,
    ) -> Result<(), TtsError> {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::Media::Audio::WAVEFORMATEX;
        use windows::Win32::Media::Speech::{ISpStream, SpStream, SPFM_CREATE_ALWAYS};
        let error =
            |e: windows::core::Error| TtsError::SynthesisFailed(format!("SAPI sample: {e}"));
        if path.exists() {
            return Err(TtsError::SynthesisFailed(
                "sample output already exists".into(),
            ));
        }
        let _apartment = crate::com::Mta::enter().map_err(error)?;
        let mut engine = Self::new()?;
        engine.set_voice(voice_id)?;
        let observed = unsafe { engine.voice.GetVoice() }
            .and_then(|token| unsafe { token.GetId() })
            .map(owned)
            .map_err(error)?;
        if observed != voice_id {
            return Err(TtsError::SynthesisFailed(
                "sample exact selected voice identity mismatch".into(),
            ));
        }
        let filename: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // SPDFID_WaveFormatEx, defined in the Windows SDK's sapi.h.
        let wave_id = windows::core::GUID::from_u128(0xc31adbae_527f_4ff5_a230_f62bb61ff70c);
        let wave = WAVEFORMATEX {
            wFormatTag: 1,
            nChannels: 1,
            nSamplesPerSec: 24_000,
            nAvgBytesPerSec: 48_000,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        // SAFETY: valid COM apartment, initialized wave format and GUID, and
        // null-terminated filename. The stream stays alive through rendering.
        unsafe {
            let stream: ISpStream = CoCreateInstance(&SpStream, None, CLSCTX_ALL).map_err(error)?;
            stream
                .BindToFile(
                    PCWSTR(filename.as_ptr()),
                    SPFM_CREATE_ALWAYS,
                    Some(&wave_id),
                    Some(&wave),
                    0,
                )
                .map_err(error)?;
            let rendered = (|| {
                engine.voice.SetOutput(&stream, false).map_err(error)?;
                engine.speak(text, true)?;
                engine.wait_until_done(30_000)?;
                if engine.is_speaking() {
                    let _ = engine.stop();
                    return Err(TtsError::SynthesisFailed(
                        "sample synthesis did not finish".into(),
                    ));
                }
                Ok(())
            })();
            // Drop the voice before closing its output stream.
            drop(engine);
            let closed = stream.Close().map_err(error);
            rendered.and(closed)
        }
    }

    /// Creates and initializes a new Windows SAPI 5 voice instance.
    pub fn new() -> Result<Self, TtsError> {
        crate::com::init_mta();
        Self::new_on_initialized_mta()
    }

    fn new_on_initialized_mta() -> Result<Self, TtsError> {
        unsafe {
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
            self.voice
                .Speak(PCWSTR(empty.as_ptr()), flags, None)
                .map_err(|e| TtsError::SynthesisFailed(format!("SAPI 5 purge failed: {e}")))?;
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

    fn reconfigure_verified(
        &mut self,
        voice: &okur_core::settings::VoiceSettings,
    ) -> Result<(), TtsError> {
        if voice.synthesizer != okur_core::settings::Synthesizer::Sapi5 {
            return Err(TtsError::Unsupported(
                "SAPI original provider change".into(),
            ));
        }
        profile::reconfigure_exact(self, voice)
    }

    fn get_rate(&self) -> i32 {
        self.rate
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
        self.volume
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
    /// that a live run of Okur records what it sends its synthesizer, as JAWS's runs do.
    fn get_voices(&self) -> Vec<VoiceInfo> {
        voice_tokens()
            .into_iter()
            .map(|(id, name, _)| VoiceInfo {
                id,
                name,
                language: None,
            })
            .collect()
    }

    /// The voice whose token id or name is `voice_id`.
    fn set_voice(&mut self, voice_id: &str) -> Result<(), TtsError> {
        let tokens = voice_tokens();
        let found = tokens.iter().find(|(id, _, _)| id == voice_id).or_else(|| {
            let mut names = tokens.iter().filter(|(_, name, _)| name == voice_id);
            let first = names.next()?;
            names.next().is_none().then_some(first)
        });
        let Some((_, _, token)) = found else {
            return Err(TtsError::VoiceNotFound(voice_id.to_string()));
        };
        // SAFETY: a voice token SAPI enumerated, handed to the voice that uses it.
        unsafe { self.voice.SetVoice(token) }
            .map_err(|e| TtsError::SynthesisFailed(format!("SAPI 5 SetVoice failed: {}", e)))
    }

    fn wait_until_done(&mut self, timeout_ms: u32) -> Result<(), TtsError> {
        unsafe {
            self.voice.WaitUntilDone(timeout_ms).map_err(|e| {
                TtsError::SynthesisFailed(format!("SAPI 5 WaitUntilDone failed: {}", e))
            })?;
            // The projected Result<()> also accepts S_FALSE (timeout).
            // Require actual original voice completion and successful status.
            let mut status = SPVOICESTATUS::default();
            self.voice
                .GetStatus(&mut status, std::ptr::null_mut())
                .map_err(|_| {
                    TtsError::SynthesisFailed("SAPI 5 completion status unavailable".into())
                })?;
            status
                .hrLastResult
                .ok()
                .map_err(|_| TtsError::SynthesisFailed("SAPI 5 native completion failed".into()))?;
            if status.dwRunningState != SPRS_DONE.0 as u32 {
                return Err(TtsError::SynthesisFailed(
                    "SAPI 5 completion not established".into(),
                ));
            }
        }
        Ok(())
    }
}

/// Discover registered tokens without selecting or synthesizing a voice.
pub(super) fn installed_voices() -> Option<Vec<VoiceInfo>> {
    let _apartment = crate::com::Mta::enter().ok()?;
    Some(
        voice_tokens()
            .into_iter()
            .filter(|(id, name, _)| !id.is_empty() && !name.is_empty())
            .map(|(id, name, token)| VoiceInfo {
                id,
                name: catalog_name(name, natural_voice_type(&token).as_deref()),
                language: None,
            })
            .collect(),
    )
}

/// The beta launcher probes only explicitly local Narrator tokens. The
/// metadata is a provider assertion, not a security or offline guarantee.
pub fn preferred_natural_voice() -> Option<VoiceInfo> {
    let _apartment = crate::com::Mta::enter().ok()?;
    let candidates = voice_tokens().into_iter().filter_map(|(id, name, token)| {
        if id.is_empty() || name.is_empty() {
            return None;
        }
        let kind = natural_voice_type(&token)?;
        let rank = natural_voice_rank(&id, &name, &kind)?;
        Some((
            rank,
            name.to_lowercase(),
            id.clone(),
            VoiceInfo {
                id,
                name,
                language: None,
            },
        ))
    });
    candidates
        .min_by(|a, b| (&a.0, &a.1, &a.2).cmp(&(&b.0, &b.1, &b.2)))
        .map(|(_, _, _, voice)| voice)
}

fn natural_voice_rank(id: &str, name: &str, kind: &str) -> Option<u8> {
    let has = |word: &str| {
        kind.split(';')
            .any(|part| part.trim().eq_ignore_ascii_case(word))
    };
    if !has("Narrator") || !has("Local") || has("Cloud") {
        return None;
    }
    let name = name.to_ascii_lowercase();
    // HD remains explicitly selectable in the ordinary voice catalog.
    // Do not auto-select it after the founder's ARM64 listening comparison.
    let hd_name = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| word == "hd");
    let hd_token = id.rsplit('\\').next().is_some_and(|token| {
        token
            .split('.')
            .any(|part| part.to_ascii_lowercase().ends_with("hd"))
    });
    if hd_name || hd_token {
        return None;
    }
    // Every automatic selection still requires the isolated PCM probe.
    Some(if name.contains("aria") {
        0
    } else if name.contains("jenny") {
        1
    } else if name.contains("guy") {
        2
    } else {
        3
    })
}

/// Optional metadata exposed by NaturalVoiceSAPIAdapter's public SAPI tokens.
/// This is a provider assertion, not proof that the installed engine is offline.
fn natural_voice_type(token: &windows::Win32::Media::Speech::ISpObjectToken) -> Option<String> {
    use windows::core::w;
    // SAFETY: query a valid enumerated SAPI token's attributes; no activation.
    unsafe {
        let attrs = token.OpenKey(w!("Attributes")).ok()?;
        attrs.GetStringValue(w!("NaturalVoiceType")).ok().map(owned)
    }
}

fn catalog_name(name: String, kind: Option<&str>) -> String {
    let has = |word: &str| {
        kind.is_some_and(|k| {
            k.split(';')
                .any(|part| part.trim().eq_ignore_ascii_case(word))
        })
    };
    if has("Cloud") {
        format!("{name} (online, provider-reported)")
    } else if has("Local") {
        format!("{name} (local, provider-reported)")
    } else {
        name
    }
}

/// SAPI's voice tokens: id, description and the token, in SAPI's order.
fn voice_tokens() -> Vec<(
    String,
    String,
    windows::Win32::Media::Speech::ISpObjectToken,
)> {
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
        for _ in 0..4096 {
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
            voices.push((id, name, token));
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
mod catalog_tests {
    use super::catalog_name;
    #[test]
    fn natural_default_rejects_cloud_and_unknown_tokens() {
        use super::natural_voice_rank;
        assert_eq!(
            natural_voice_rank("Aria.2", "Aria", "Narrator;Local"),
            Some(0)
        );
        assert_eq!(
            natural_voice_rank("Jenny.1", "Jenny", "Narrator;Local"),
            Some(1)
        );
        assert_eq!(
            natural_voice_rank("Guy.1", "Guy", "Narrator;Local"),
            Some(2)
        );
        assert_eq!(
            natural_voice_rank("Other.1", "Other", "Narrator;Local"),
            Some(3)
        );
        assert_eq!(
            natural_voice_rank("Jenny.1", "Jenny", "Narrator;Local;Cloud"),
            None
        );
        assert_eq!(natural_voice_rank("Jenny.1", "Jenny", "Edge;Cloud"), None);
        assert_eq!(natural_voice_rank("Jenny.1", "Jenny", "Local"), None);
        assert_eq!(natural_voice_rank("Jenny.1", "Jenny", ""), None);
    }

    #[test]
    fn natural_default_excludes_hd_even_when_description_omits_hd() {
        use super::natural_voice_rank;
        assert_eq!(
            natural_voice_rank(
                "MicrosoftWindows.Voice.en-US.AvaHD.1",
                "Microsoft Ava (Natural HD) - English (United States)",
                "Narrator;Local"
            ),
            None
        );
        assert_eq!(
            natural_voice_rank(
                "MicrosoftWindows.Voice.en-US.AvaHD.1",
                "Ava",
                "Narrator;Local"
            ),
            None
        );
        assert_eq!(
            natural_voice_rank("unknown", "Jenny (Natural HD)", "Narrator;Local"),
            None
        );
        assert_eq!(
            natural_voice_rank(
                "MicrosoftWindows.Voice.en-US.Aria.2",
                "Microsoft Aria (Natural)",
                "Narrator;Local"
            ),
            Some(0)
        );
    }

    #[test]
    fn natural_voice_labels_distinguish_local_cloud_and_unknown() {
        assert_eq!(
            catalog_name("Aria".into(), Some("Narrator;Local")),
            "Aria (local, provider-reported)"
        );
        assert_eq!(
            catalog_name("Aria".into(), Some("Edge;Cloud")),
            "Aria (online, provider-reported)"
        );
        assert_eq!(
            catalog_name("Aria".into(), Some("Local;Cloud")),
            "Aria (online, provider-reported)"
        );
        assert_eq!(catalog_name("David".into(), None), "David");
    }
}

#[path = "sapi5/tagged/endpoint.rs"]
mod endpoint;
#[path = "sapi5/tagged/profile.rs"]
mod profile;

#[cfg(feature = "native-preview-qualification")]
pub(crate) mod tagged;

impl Sapi5Engine {
    pub(crate) fn verified_startup(
        settings: &okur_core::settings::VoiceSettings,
    ) -> Result<Self, TtsError> {
        crate::com::init_mta();
        let engine =
            profile::select_exact(settings.voice.as_deref(), settings.rate, settings.volume)?;
        // Check the actual selected audio route, not only a cached engine name.
        let _endpoint = endpoint::EndpointIdentity::open(&engine)?;
        profile::observed(
            &engine,
            &okur_core::settings::selected_profile::SelectedProfile {
                voice_id: settings.voice.clone(),
                rate: settings.rate,
                volume: settings.volume,
            },
        )?;
        Ok(engine)
    }
}
