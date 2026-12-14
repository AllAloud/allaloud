//! A system's speech synthesizers, and the silent one that stands in for them.

use okur_core::settings::Synthesizer;
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum TtsError {
    #[error("Synthesis failed: {0}")]
    SynthesisFailed(String),
    #[error("Initialization failed: {0}")]
    InitFailed(String),
    #[error("Voice not found: {0}")]
    VoiceNotFound(String),
    #[error("Unsupported operation: {0}")]
    Unsupported(String),
}

/// Metadata description for an installed synthesizer voice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceInfo {
    pub id: String,
    pub name: String,
    pub language: Option<String>,
}

/// Recovery uses the exact installed provider ID, never an ambiguous
/// display name. The already enumerated catalog belongs to the native
/// owner and must contain only currently installed, permitted voices.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VoiceRecoverySelection<'a> {
    Requested(&'a str),
    ExplicitFallback(&'a str),
}

/// Select from the selected backend's existing local catalog. Absence
/// is a typed failure unless the owner has explicitly approved a local
/// fallback ID. No download, network, enumeration, or native call here.
pub fn recovery_voice<'a>(
    catalog: &'a [VoiceInfo],
    requested: &str,
    permitted_fallback: Option<&str>,
) -> Result<VoiceRecoverySelection<'a>, okur_core::semantic_contract::ErrorCode> {
    use okur_core::semantic_contract::ErrorCode;
    let find = |id: &str| {
        let mut matches = catalog
            .iter()
            .filter(|voice| voice.id == id && !voice.id.is_empty());
        let first = matches.next();
        if matches.next().is_some() {
            Err(ErrorCode::InvalidVersion)
        } else {
            Ok(first.map(|voice| voice.id.as_str()))
        }
    };
    if let Some(id) = find(requested)? {
        return Ok(VoiceRecoverySelection::Requested(id));
    }
    if let Some(id) = permitted_fallback {
        if let Some(id) = find(id)? {
            return Ok(VoiceRecoverySelection::ExplicitFallback(id));
        }
    }
    Err(ErrorCode::ProviderLost)
}

/// Content-free identity of an exact W2-owned native operation. The
/// native owner binds its own real synthesizer/utterance/stream handle
/// to this identity, including speech with no logical start mark.
/// Copying this value does not grant invocation or callback authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeOperationIdentity {
    tag: crate::speech::output_port::OutputTag,
    manager_revision: u64,
}

impl NativeOperationIdentity {
    pub(crate) fn new(tag: crate::speech::output_port::OutputTag, manager_revision: u64) -> Self {
        Self {
            tag,
            manager_revision,
        }
    }
    pub fn tag(self) -> crate::speech::output_port::OutputTag {
        self.tag
    }
    pub fn manager_revision(self) -> u64 {
        self.manager_revision
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativePlaybackControl {
    Stop,
    Pause,
    Resume,
}

/// Common abstraction for Text-To-Speech synthesizers.
pub trait TtsEngine: Send + Sync {
    /// The human-readable name of the synthesizer (e.g., "SAPI 5", "No Speech").
    fn name(&self) -> &str;

    /// The voice the synthesizer started with, its system default, by id: a voice context
    /// without a voice of its own goes back to it. `None` where the synthesizer cannot tell,
    /// and it is then started anew.
    fn default_voice(&self) -> Option<String> {
        None
    }

    /// Synthesizes and outputs speech.
    /// If `interrupt` is true, cancels any ongoing speech immediately before speaking.
    fn speak(&mut self, text: &str, interrupt: bool) -> Result<(), TtsError>;

    /// Speaks `text` with its pitch changed by `pitch` on SAPI's scale (-10 to 10): a capital
    /// letter read alone. Synthesizers without pitch control speak it unchanged.
    fn speak_pitched(&mut self, text: &str, pitch: i32, interrupt: bool) -> Result<(), TtsError> {
        let _ = pitch;
        self.speak(text, interrupt)
    }

    /// Speaks one part of a continuous reading (Say All) behind what is speaking, at the voice
    /// context's `pitch`; [`TtsEngine::reached`] gives `mark` back once the synthesizer starts
    /// it.
    fn speak_marked(
        &mut self,
        text: &str,
        mark: u64,
        pitch: i32,
        interrupt: bool,
    ) -> Result<(), TtsError> {
        let _ = mark;
        self.speak_pitched(text, pitch, interrupt)
    }

    /// Exact W2 native invocation, called only after the final shared
    /// fence, on the actual native owner thread. An implementation
    /// claiming tagged support must bind the supplied identity to the
    /// real operation and invoke here, not enqueue unfenced work for
    /// later execution. Return is never evidence of playback.
    ///
    /// Compatibility default for existing controlled fixtures and
    /// legacy drivers. This default does NOT qualify native identity,
    /// thread affinity, callbacks or resource release.
    fn speak_tagged(
        &mut self,
        identity: NativeOperationIdentity,
        text: &str,
        start_mark: Option<u64>,
        pitch: i32,
    ) -> Result<(), TtsError> {
        let _ = identity;
        match start_mark {
            Some(mark) => self.speak_marked(text, mark, pitch, false),
            None => self.speak_pitched(text, pitch, false),
        }
    }

    /// Exact original control identity after the W2 control fence.
    /// A native implementation must establish actual handle ownership
    /// and scoped effect independently. Compatibility default only;
    /// no native scope or terminal evidence inferred from method return.
    fn control_tagged(
        &mut self,
        identity: NativeOperationIdentity,
        control: NativePlaybackControl,
    ) -> Result<(), TtsError> {
        let _ = identity;
        match control {
            NativePlaybackControl::Stop => self.stop(),
            NativePlaybackControl::Pause => self.pause(),
            NativePlaybackControl::Resume => self.resume(),
        }
    }

    /// The mark of the latest part the synthesizer has started since the last call, for a
    /// synthesizer that [`TtsEngine::follows_marks`].
    fn reached(&mut self) -> Option<u64> {
        None
    }

    /// Whether [`TtsEngine::reached`] follows the parts as they are spoken. Otherwise a part
    /// counts as reached once it is handed over.
    fn follows_marks(&self) -> bool {
        false
    }

    /// Cancels/stops any ongoing speech immediately.
    fn stop(&mut self) -> Result<(), TtsError>;

    /// Pauses ongoing speech.
    fn pause(&mut self) -> Result<(), TtsError>;

    /// Resumes paused speech.
    fn resume(&mut self) -> Result<(), TtsError>;

    /// Sets speech rate (-10 to 10 for SAPI 5, or normalized scale).
    fn set_rate(&mut self, rate: i32) -> Result<(), TtsError>;

    /// Apply an exact portable profile on the already admitted native owner.
    /// Returning success requires native readback, not cached properties or
    /// queued setters. Compatibility providers cannot certify it.
    fn reconfigure_verified(
        &mut self,
        _voice: &okur_core::settings::VoiceSettings,
    ) -> Result<(), TtsError> {
        Err(TtsError::Unsupported(
            "verified portable profile change".into(),
        ))
    }

    /// Gets the current speech rate.
    fn get_rate(&self) -> i32;

    /// Sets volume (0 to 100).
    fn set_volume(&mut self, volume: u16) -> Result<(), TtsError>;

    /// Gets the current volume (0 to 100).
    fn get_volume(&self) -> u16;

    /// Returns whether the synthesizer is currently speaking audio.
    fn is_speaking(&self) -> bool;

    /// Health of a nested asynchronous provider. Implementations must not
    /// call a native interface here; the worker may be blocked inside it.
    fn worker_healthy(&self) -> bool {
        true
    }

    /// Whether a successful speak call is enough to reset the recovery budget.
    /// An asynchronous provider can require confirmed playback instead.
    fn recovery_confirmed(&self) -> bool {
        true
    }

    /// Retrieves available voices.
    fn get_voices(&self) -> Vec<VoiceInfo>;

    /// Sets active voice by ID or name.
    fn set_voice(&mut self, voice_id: &str) -> Result<(), TtsError>;

    /// Blocks until any ongoing speech is completely rendered or until timeout.
    fn wait_until_done(&mut self, timeout_ms: u32) -> Result<(), TtsError>;
}

/// Makes a system's synthesizers, on the thread that calls them: the speech thread.
pub trait SynthesizerFactory: Send + Sync {
    /// A synthesizer of `kind`; `Auto` is the system's first that starts.
    fn make(&self, kind: Synthesizer) -> Result<Box<dyn TtsEngine>, TtsError>;

    /// Explicit portable startup: construct and verify the requested native
    /// profile on the original speech owner, before keyboard admission.
    /// A compatibility factory cannot certify cached values or queued writes.
    fn make_verified_startup(
        &self,
        _voice: &okur_core::settings::VoiceSettings,
    ) -> Result<Box<dyn TtsEngine>, TtsError> {
        Err(TtsError::Unsupported(
            "verified portable speech startup".into(),
        ))
    }

    /// Optional discovery without starting the active playback engine. Called
    /// only from a separate catalog worker, after an explicit UI request.
    fn supports_voice_catalog(&self) -> bool {
        false
    }
    fn voice_catalog(&self, _kind: Synthesizer) -> Option<Vec<VoiceInfo>> {
        None
    }

    /// Alternate provider after a failed restart. Platforms may choose a
    /// different backend; the default is the platform's automatic choice.
    fn recover(&self, _failed: &str) -> Result<Box<dyn TtsEngine>, TtsError> {
        self.make(Synthesizer::Auto)
    }
}

/// A silent TTS driver matching JAWS "No Speech" and NVDA "Silence" driver.
///
/// This engine is cross-platform, produces no audio, and records spoken utterances
/// into an in-memory buffer. It isolates automated differential tests from speaker noise
/// and provides an inspection buffer for braille display synchronization or testing.
#[derive(Debug, Clone)]
pub struct NoSpeechEngine {
    rate: i32,
    volume: u16,
    is_paused: bool,
    history: Vec<String>,
    current_voice: String,
}

impl Default for NoSpeechEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl NoSpeechEngine {
    pub fn new() -> Self {
        Self {
            rate: 0,
            volume: 100,
            is_paused: false,
            history: Vec::new(),
            current_voice: "No Speech".to_string(),
        }
    }

    /// Returns the most recently spoken utterance, if any.
    pub fn last_spoken(&self) -> Option<&str> {
        self.history.last().map(|s| s.as_str())
    }

    /// Returns the most recent 512 utterances (at most 32 KiB each).
    /// Full diagnostic speech history is available through the explicit speech log.
    pub fn history(&self) -> &[String] {
        &self.history
    }

    /// Clears the recorded speech history.
    pub fn clear_history(&mut self) {
        self.history.clear();
    }
}

impl TtsEngine for NoSpeechEngine {
    fn name(&self) -> &str {
        "No Speech"
    }

    fn speak(&mut self, text: &str, interrupt: bool) -> Result<(), TtsError> {
        if interrupt {
            // Interruption clears current active output
        }
        // Clean speech text of internal JAWS delimiters (\u{001d}, \u{001e})
        const HISTORY_LIMIT: usize = 512;
        const ENTRY_LIMIT: usize = 32 * 1024;
        let mut end = text.len().min(ENTRY_LIMIT);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let clean = text
            .get(..end)
            .unwrap_or_default()
            .replace(['\u{001d}', '\u{001e}'], "");
        if self.history.len() >= HISTORY_LIMIT {
            self.history.remove(0);
        }
        self.history.push(clean);
        Ok(())
    }

    fn stop(&mut self) -> Result<(), TtsError> {
        Ok(())
    }

    fn pause(&mut self) -> Result<(), TtsError> {
        self.is_paused = true;
        Ok(())
    }

    fn resume(&mut self) -> Result<(), TtsError> {
        self.is_paused = false;
        Ok(())
    }

    fn set_rate(&mut self, rate: i32) -> Result<(), TtsError> {
        self.rate = rate.clamp(-10, 10);
        Ok(())
    }

    fn get_rate(&self) -> i32 {
        self.rate
    }

    fn set_volume(&mut self, volume: u16) -> Result<(), TtsError> {
        self.volume = volume.min(100);
        Ok(())
    }

    fn get_volume(&self) -> u16 {
        self.volume
    }

    fn is_speaking(&self) -> bool {
        false
    }

    fn get_voices(&self) -> Vec<VoiceInfo> {
        vec![VoiceInfo {
            id: "no-speech".to_string(),
            name: "No Speech (Silent Output)".to_string(),
            language: Some("en-US".to_string()),
        }]
    }

    fn set_voice(&mut self, voice_id: &str) -> Result<(), TtsError> {
        if voice_id == "no-speech" {
            self.current_voice = voice_id.to_string();
            Ok(())
        } else {
            Err(TtsError::VoiceNotFound(voice_id.to_string()))
        }
    }

    fn wait_until_done(&mut self, _timeout_ms: u32) -> Result<(), TtsError> {
        Ok(())
    }
}
