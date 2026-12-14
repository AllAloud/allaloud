//! Speech: the synthesizer speaking, with the voice settings applied to it, and the speech log
//! (Okur's record of what it said, beside JAWS's speech history).

pub mod output_port;
pub mod selected_profile;
pub mod thread;

pub use thread::{MarkReport, SpeechIdle, SpeechThread};

use crate::synthesizer::{
    NativeOperationIdentity, NativePlaybackControl, NoSpeechEngine, SynthesizerFactory, TtsEngine,
    TtsError, VoiceInfo,
};
use okur_core::settings::Synthesizer;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Synthesizers that are all silent: for tests, and for the speech thread until it has made
/// the platform's.
#[derive(Debug, Default, Clone, Copy)]
pub struct SilentSynthesizers;

impl SynthesizerFactory for SilentSynthesizers {
    fn make(&self, _kind: Synthesizer) -> Result<Box<dyn TtsEngine>, TtsError> {
        Ok(Box::new(NoSpeechEngine::new()))
    }
}

// Process-local identity of the actual selected manager configuration.
// No registry or native resource is created by this counter.
static NEXT_MANAGER_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn next_manager_revision() -> u64 {
    use std::sync::atomic::Ordering;
    NEXT_MANAGER_REVISION
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
        .unwrap_or(0)
}

/// Synthesizer manager managing the active TTS engine and runtime fallback.
pub struct TtsManager {
    /// Where its synthesizers come from: the platform's.
    synthesizers: Arc<dyn SynthesizerFactory>,
    manager_revision: Arc<std::sync::atomic::AtomicU64>,
    engine: Box<dyn TtsEngine>,
    // A temporary audition owns a separate engine; restoring the configured
    // voice must not destroy the sample while it is still rendering.
    preview: Option<(Box<dyn TtsEngine>, std::time::Instant)>,
    /// The synthesizer asked for, and the voice chosen by name (the synthesizer's default
    /// when none), as the settings last set them.
    kind: Synthesizer,
    voice: Option<String>,
    /// Which symbols the synthesizer is given by name (the voice settings' punctuation).
    punctuation: okur_core::settings::Punctuation,
    /// Capitals read alone or spelled at a raised pitch (the voice settings' Caps Indicate).
    pub(crate) indicate_caps: bool,
    /// Capitalized words raised while Say All reads (the voice settings' Indicate Caps During
    /// Say All).
    pub(crate) say_all_caps: bool,
    /// The pitch everything is said at (the voice context's), a capital's raise added to it.
    pub(crate) pitch: i32,
    /// How running text is given to the voice (the voice settings' Text Processing).
    pub(crate) text: okur_core::settings::TextProcessing,
    /// The speech dictionary's rules ([`okur_core::dictionary`]).
    pub(crate) dictionary: std::sync::Arc<[okur_core::dictionary::DictionaryEntry]>,
    /// The voice settings last applied, so that a change applies only what differs.
    applied: Option<okur_core::settings::VoiceSettings>,
    /// The voice settings as configured, every voice context's.
    settings: Option<okur_core::settings::VoiceSettings>,
    /// The voice context speaking now, and the cursor's, which speaks all but typing echo.
    context: okur_core::settings::VoiceContext,
    pub(crate) cursor: okur_core::settings::VoiceContext,
    /// The synthesizer's voices, enumerated once for it: a voice context's voice is found
    /// there at each switch, which on SAPI enumerated its voices every time.
    voice_list: Option<Vec<VoiceInfo>>,
    /// The synthesizer's calls that failed in a row: after [`RESTART_AFTER`] it is started
    /// anew.
    pub(crate) failed_in_a_row: u32,
    pub(crate) recovery_attempts: u8,
    /// A requested provider replaced by another after failure. Do not
    /// re-enter it on every context change; explicit new voice settings may retry.
    not_started: Option<Synthesizer>,
    // Portable input admission is based on a verified original provider.
    // Legacy fallback cannot re-establish that authority after provider loss.
    pub(crate) portable_strict: bool,
    pub(crate) portable_profile_failed: bool,
}

/// A synthesizer whose calls failed this many times in a row is started anew: a dead one (a
/// OneCore worker gone) was silent for the rest of the session (performance review
/// 2026-10-25, finding 13).
pub(crate) const RESTART_AFTER: u32 = 5;

impl TtsManager {
    /// A manager speaking with `synthesizers`' synthesizer of `engine_type`.
    pub fn new(
        synthesizers: Arc<dyn SynthesizerFactory>,
        engine_type: Synthesizer,
    ) -> Result<Self, TtsError> {
        let engine = synthesizers.make(engine_type)?;
        Ok(Self::with_engine(synthesizers, engine, engine_type))
    }

    /// The portable launcher never substitutes a different selected provider
    /// or treats a queued Configure as startup success. The actual factory
    /// owns the native verification, including the initial cursor context.
    pub(crate) fn verified_startup(
        synthesizers: Arc<dyn SynthesizerFactory>,
        settings: &okur_core::settings::VoiceSettings,
    ) -> Result<Self, TtsError> {
        let effective = settings.in_context(okur_core::settings::VoiceContext::PcCursor);
        let engine = synthesizers.make_verified_startup(&effective)?;
        if engine.name() == "No Speech" || !engine.worker_healthy() {
            return Err(TtsError::InitFailed("portable speech unavailable".into()));
        }
        let mut manager = Self::with_engine(synthesizers, engine, settings.synthesizer);
        manager.voice = effective.voice.clone();
        manager.pitch = effective.pitch;
        manager.punctuation = effective.punctuation;
        manager.indicate_caps = effective.indicate_caps;
        manager.say_all_caps = effective.say_all_caps;
        manager.text = effective.text;
        manager.applied = Some(effective);
        manager.settings = Some(settings.clone());
        manager.portable_strict = true;
        Ok(manager)
    }

    /// A manager whose synthesizers are all silent.
    pub fn silent() -> Self {
        Self::with_engine(
            Arc::new(SilentSynthesizers),
            Box::new(NoSpeechEngine::new()),
            Synthesizer::NoSpeech,
        )
    }

    /// The synthesizer chosen, or, when it does not start, the first that does (the platform's
    /// `Auto`, then no speech): Okur started at sign-in with OneCore chosen, whose start can take longer
    /// than its 5 s, ended at once, mute and with no word of why (performance review
    /// 2026-11-02, speech finding 1).
    pub fn starting(synthesizers: Arc<dyn SynthesizerFactory>, engine_type: Synthesizer) -> Self {
        let error = match synthesizers.make(engine_type) {
            Ok(engine) => return Self::with_engine(synthesizers, engine, engine_type),
            Err(e) => e,
        };
        tracing::warn!(%error, kind = ?engine_type, "the synthesizer chosen did not start");
        let (engine, kind) = match synthesizers.make(Synthesizer::Auto) {
            Ok(engine) => (engine, Synthesizer::Auto),
            Err(error) => {
                tracing::warn!(%error, "no synthesizer started");
                let none: Box<dyn TtsEngine> = Box::new(NoSpeechEngine::new());
                (none, Synthesizer::NoSpeech)
            }
        };
        tracing::warn!(
            speaking = engine.name(),
            "speaking with another synthesizer"
        );
        Self {
            not_started: Some(engine_type),
            ..Self::with_engine(synthesizers, engine, kind)
        }
    }

    pub(crate) fn with_engine(
        synthesizers: Arc<dyn SynthesizerFactory>,
        engine: Box<dyn TtsEngine>,
        engine_type: Synthesizer,
    ) -> Self {
        Self {
            synthesizers,
            manager_revision: Arc::new(std::sync::atomic::AtomicU64::new(next_manager_revision())),
            engine,
            preview: None,
            kind: engine_type,
            voice: None,
            punctuation: okur_core::settings::Punctuation::default(),
            indicate_caps: true,
            say_all_caps: false,
            pitch: 0,
            text: okur_core::settings::TextProcessing::default(),
            dictionary: std::sync::Arc::new([]),
            applied: None,
            settings: None,
            context: okur_core::settings::VoiceContext::PcCursor,
            cursor: okur_core::settings::VoiceContext::PcCursor,
            voice_list: None,
            failed_in_a_row: 0,
            recovery_attempts: 0,
            not_started: None,
            portable_strict: false,
            portable_profile_failed: false,
        }
    }

    /// One restart of the current provider, then a platform-specific alternate.
    /// Never silently recover to No Speech unless it was explicitly selected.
    pub(crate) fn restart(&mut self) -> bool {
        self.manager_revision.store(
            next_manager_revision(),
            std::sync::atomic::Ordering::Release,
        );
        self.failed_in_a_row = 0;
        if self.portable_strict {
            // No second owner or silent fallback while the original native
            // provider's failure/drain is unestablished. The speech worker
            // faults the session and the host releases keyboard interception.
            tracing::error!(
                "verified portable provider lost; restart requires a new user-controlled session"
            );
            return false;
        }
        if self.cancel_preview().is_err() {
            return false;
        }
        if self.recovery_attempts >= 2 || self.not_started.is_some() {
            tracing::error!("speech recovery exhausted");
            return false;
        }
        self.recovery_attempts += 1;
        let requested = self.kind;
        let intentional_silence = requested == Synthesizer::NoSpeech;
        let audible = |engine: &dyn TtsEngine| intentional_silence || engine.name() != "No Speech";
        let replacement = if self.recovery_attempts == 1 {
            self.synthesizers
                .make(requested)
                .ok()
                .filter(|engine| audible(engine.as_ref()))
        } else {
            None
        };
        let used_alternate = replacement.is_none();
        let replacement = replacement.or_else(|| {
            self.recovery_attempts = 2;
            self.synthesizers
                .recover(self.engine.name())
                .ok()
                .filter(|engine| audible(engine.as_ref()))
        });
        let Some(engine) = replacement else {
            tracing::error!("no working speech provider could be initialized");
            return false;
        };
        tracing::warn!(kind = ?requested, provider = engine.name(), "speech provider recovered");
        self.engine = engine;
        self.voice_list = None;
        self.voice = None;
        self.applied = None;
        self.not_started = used_alternate.then_some(requested);
        if let Some(settings) = self.settings.clone() {
            self.apply(&settings.in_context(self.context));
        }

        true
    }

    /// Speaks from now on in `context`'s voice, set if it is not the one speaking.
    pub(crate) fn use_context(&mut self, context: okur_core::settings::VoiceContext) {
        if context == self.context {
            return;
        }
        self.context = context;
        if let Some(settings) = self.settings.clone() {
            self.apply(&settings.in_context(context));
        }
    }

    /// Speaks text using the active synthesizer, given it as JAWS gives its own, at the
    /// punctuation level ([`okur_core::pronounce::spoken`]).
    pub fn speak(&mut self, text: &str, interrupt: bool) -> Result<(), TtsError> {
        let level = self.punctuation;
        self.speak_at(text, level, interrupt)
    }

    /// Speaks text with every symbol named: a selection, a word read on its own.
    pub fn speak_symbols(&mut self, text: &str, interrupt: bool) -> Result<(), TtsError> {
        self.engine.speak(
            &okur_core::pronounce::spoken_symbols_in(text, self.text, &self.dictionary),
            interrupt,
        )
    }

    fn speak_at(
        &mut self,
        text: &str,
        level: okur_core::settings::Punctuation,
        interrupt: bool,
    ) -> Result<(), TtsError> {
        self.engine.speak(
            &okur_core::pronounce::spoken_in(text, level, self.text, &self.dictionary),
            interrupt,
        )
    }

    /// Immediately stops speech.
    pub fn stop(&mut self) -> Result<(), TtsError> {
        self.cancel_preview()?;
        self.engine.stop()
    }

    /// Pauses ongoing speech.
    pub fn pause(&mut self) -> Result<(), TtsError> {
        self.engine.pause()
    }

    /// Resumes paused speech.
    pub fn resume(&mut self) -> Result<(), TtsError> {
        self.engine.resume()
    }

    /// Sets speech rate (-10 to 10).
    pub fn set_rate(&mut self, rate: i32) -> Result<(), TtsError> {
        self.manager_revision.store(
            next_manager_revision(),
            std::sync::atomic::Ordering::Release,
        );
        self.engine.set_rate(rate)
    }

    /// Gets current speech rate.
    pub fn get_rate(&self) -> i32 {
        self.engine.get_rate()
    }

    /// Sets volume (0 to 100).
    pub fn set_volume(&mut self, volume: u16) -> Result<(), TtsError> {
        self.manager_revision.store(
            next_manager_revision(),
            std::sync::atomic::Ordering::Release,
        );
        self.engine.set_volume(volume)
    }

    /// Gets current volume (0 to 100).
    pub fn get_volume(&self) -> u16 {
        self.engine.get_volume()
    }

    /// Returns whether the synthesizer is currently outputting speech.
    pub fn is_speaking(&self) -> bool {
        self.preview
            .as_ref()
            .is_some_and(|(preview, _)| preview.is_speaking())
            || self.engine.is_speaking()
    }

    /// Returns the name of the currently active TTS driver.
    pub fn engine_name(&self) -> &str {
        self.engine.name()
    }

    /// Returns available voices.
    pub fn get_voices(&self) -> Vec<VoiceInfo> {
        self.engine.get_voices()
    }

    /// Sets active voice by identifier.
    pub fn set_voice(&mut self, voice_id: &str) -> Result<(), TtsError> {
        self.manager_revision.store(
            next_manager_revision(),
            std::sync::atomic::Ordering::Release,
        );
        self.engine.set_voice(voice_id)
    }

    /// Selected route owner has already retired/drained the old route.
    /// Apply the exact locally permitted voice once on the existing TTS
    /// owner. A failed native call is not grounds to try another voice:
    /// its outcome may be unknown. The owner must report independent
    /// selected-route health after success; this is not audio evidence.
    pub fn configure_recovery_voice<'a>(
        &mut self,
        catalog: &'a [VoiceInfo],
        requested: &str,
        permitted_fallback: Option<&str>,
    ) -> Result<
        crate::synthesizer::VoiceRecoverySelection<'a>,
        okur_core::semantic_contract::ErrorCode,
    > {
        use crate::synthesizer::VoiceRecoverySelection;
        use okur_core::semantic_contract::ErrorCode;
        let choice = crate::synthesizer::recovery_voice(catalog, requested, permitted_fallback)?;
        let id = match choice {
            VoiceRecoverySelection::Requested(id)
            | VoiceRecoverySelection::ExplicitFallback(id) => id,
        };
        // Do not report NoSpeech as a successfully selected voice.
        if self.kind == Synthesizer::NoSpeech || self.engine.name() == "No Speech" {
            return Err(ErrorCode::Unsupported);
        }
        // The native call may have changed the backend even on error.
        // Invalidate the legacy applied-settings/catalog cache rather
        // than claiming that its earlier selection is still installed.
        // Keep the requested persistent settings untouched.
        self.manager_revision.store(
            next_manager_revision(),
            std::sync::atomic::Ordering::Release,
        );
        self.applied = None;
        self.voice_list = None;
        self.voice = None;
        self.engine
            .set_voice(id)
            .map_err(|_| ErrorCode::OutcomeUnknown)?;
        self.voice = Some(id.to_owned());
        Ok(choice)
    }

    /// Borrow the selected owner's existing pronunciation profile.
    /// Route identity must describe the actual current backend/settings
    /// revision; a change retires the old route before reconfiguration.
    /// The fixture rejects multipart capitals and engines without
    /// genuine start-mark capability rather than fabricating progress.
    fn fenced_preparation(
        &self,
        route: output_port::Route,
        marked: bool,
        stage_limit: usize,
    ) -> Result<output_port::NativePreparation<'_>, okur_core::semantic_contract::ErrorCode> {
        use okur_core::semantic_contract::ErrorCode;
        if self.kind == Synthesizer::NoSpeech
            || self.engine.name() == "No Speech"
            || self.preview.is_some()
            || (marked && (self.say_all_caps || !self.engine.follows_marks()))
        {
            return Err(ErrorCode::Unsupported);
        }
        Ok(output_port::NativePreparation {
            profile: output_port::NativePronunciation {
                form: output_port::SpeechForm::Running,
                route,
                manager_revision: self
                    .manager_revision
                    .load(std::sync::atomic::Ordering::Acquire),
                level: self.punctuation,
                processing: self.text,
                pitch: self.pitch,
            },
            dictionary: &self.dictionary,
            stage_limit,
        })
    }

    /// Identity of this manager only. The native profile transaction still
    /// requires exact readback, original release and independent health.
    pub(super) fn selected_profile_identity(
        &self,
    ) -> Result<
        (u64, std::sync::Weak<std::sync::atomic::AtomicU64>),
        okur_core::semantic_contract::ErrorCode,
    > {
        if self.kind != Synthesizer::Sapi5
            || self.engine.name() == "No Speech"
            || self.not_started.is_some()
            || self.preview.is_some()
        {
            return Err(okur_core::semantic_contract::ErrorCode::Unsupported);
        }
        Ok((
            self.manager_revision
                .load(std::sync::atomic::Ordering::Acquire),
            Arc::downgrade(&self.manager_revision),
        ))
    }

    /// Existing TTS owner prepares an ordinary presentation under its
    /// original route and the same W2 ledger reservation. No native call
    /// or speech history side effect during preparation.
    #[allow(clippy::too_many_arguments)]
    pub fn queue_fenced_speech(
        &self,
        port: &output_port::OutputPort,
        route: output_port::Route,
        origin: &output_port::OutputOrigin,
        priority: output_port::Priority,
        text: &str,
        marks: &[output_port::SpeechMark],
        stage_limit: usize,
    ) -> Result<output_port::OutputTag, okur_core::semantic_contract::ErrorCode> {
        port.submit_pronounced(
            origin,
            priority,
            text,
            marks,
            self.fenced_preparation(route, !marks.is_empty(), stage_limit)?,
        )
    }

    /// Reserve a single-use CPU preparation while borrowing the native
    /// owner briefly. The resulting job has no engine borrow and can run
    /// independently; its exact manager revision must still be current
    /// at final publication. The caller owns the source text/mark lifetime.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_fenced_speech<'a>(
        &self,
        port: &output_port::OutputPort,
        route: output_port::Route,
        origin: &'a output_port::OutputOrigin,
        priority: output_port::Priority,
        text: &'a str,
        marks: &'a [output_port::SpeechMark],
        stage_limit: usize,
    ) -> Result<output_port::FencedSpeechPreparation<'a>, okur_core::semantic_contract::ErrorCode>
    {
        port.prepare_detached(
            origin,
            priority,
            text,
            marks,
            self.fenced_preparation(route, !marks.is_empty(), stage_limit)?,
            &self.dictionary,
            &self.manager_revision,
        )
    }

    /// Existing semantic owner selects character/phonetic/symbol
    /// presentation explicitly. The same original detached preparation,
    /// manager revision and ledger apply. No implicit history eligibility,
    /// typing echo policy, command authority or marked reading progress.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_fenced_presentation<'a>(
        &self,
        port: &output_port::OutputPort,
        route: output_port::Route,
        origin: &'a output_port::OutputOrigin,
        priority: output_port::Priority,
        text: &'a str,
        form: output_port::SpeechForm,
        stage_limit: usize,
    ) -> Result<output_port::FencedSpeechPreparation<'a>, okur_core::semantic_contract::ErrorCode>
    {
        let mut preparation = self.fenced_preparation(route, false, stage_limit)?;
        preparation.profile.form = form;
        if matches!(
            form,
            output_port::SpeechForm::Character | output_port::SpeechForm::Phonetic
        ) {
            preparation.profile.pitch = self
                .pitch
                .saturating_add(okur_core::pronounce::character_pitch(
                    text,
                    self.indicate_caps,
                ))
                .clamp(-10, 10);
        }
        port.prepare_detached(
            origin,
            priority,
            text,
            &[],
            preparation,
            &self.dictionary,
            &self.manager_revision,
        )
    }

    /// Explicit trusted presentation-owner opt-in, in addition to the
    /// user's existing history setting. No automatic eligibility from
    /// text or notification identity. The original generation is
    /// sampled before rendering and recorded only at native invocation.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_fenced_history<'a>(
        &self,
        port: &output_port::OutputPort,
        route: output_port::Route,
        origin: &'a output_port::OutputOrigin,
        priority: output_port::Priority,
        text: &'a str,
        stage_limit: usize,
    ) -> Result<output_port::FencedSpeechPreparation<'a>, okur_core::semantic_contract::ErrorCode>
    {
        port.prepare_detached_with_history(
            origin,
            priority,
            text,
            &[],
            self.fenced_preparation(route, false, stage_limit)?,
            &self.dictionary,
            &self.manager_revision,
            true,
        )
    }

    /// A charged reading job exclusively borrows the original semantic
    /// cursor, not the TTS manager. Drop/Busy/stale never advances its
    /// producer position. The native mark remains the cursor fence.
    pub fn prepare_fenced_page_unit<'a, 'cursor>(
        &self,
        port: &output_port::OutputPort,
        route: output_port::Route,
        reading: &'a mut output_port::FencedPageReading<'cursor>,
        stage_limit: usize,
    ) -> Result<
        output_port::FencedPagePreparation<'a, 'cursor>,
        okur_core::semantic_contract::ErrorCode,
    > {
        port.prepare_detached_page(
            reading,
            self.fenced_preparation(route, true, stage_limit)?,
            &self.dictionary,
            &self.manager_revision,
        )
    }

    /// Same logical Line/Paragraph/Sentence producer and cursor binding,
    /// with the actual selected profile's native-ready speech.
    pub fn queue_fenced_page_unit(
        &self,
        port: &output_port::OutputPort,
        route: output_port::Route,
        reading: &mut output_port::FencedPageReading<'_>,
        stage_limit: usize,
    ) -> Result<output_port::OutputTag, okur_core::semantic_contract::ErrorCode> {
        port.submit_next_pronounced_page_line(
            reading,
            self.fenced_preparation(route, true, stage_limit)?,
        )
    }

    /// Reserve the selected native owner's additional operation
    /// backing before constructing it. The caller supplies measured
    /// supported capacities, not an opaque OS-allocation estimate.
    /// No extra queue or budget; Busy means allocate nothing and keep
    /// the original dispatch. Keep the token until actual drain.
    pub fn reserve_fenced_native_backing(
        &self,
        port: &output_port::OutputPort,
        route: output_port::Route,
        dispatch: &output_port::NativeDispatch,
        bytes: usize,
    ) -> Result<output_port::NativeBackingReservation, okur_core::semantic_contract::ErrorCode>
    {
        let revision = self
            .manager_revision
            .load(std::sync::atomic::Ordering::Acquire);
        dispatch.reserve_backing(port, route, revision, bytes)
    }

    /// Execute exactly one existing native TTS method for the original
    /// prepared payload. No second pronunciation, automatic fallback,
    /// retry, implicit interrupt or fabricated playback acknowledgement.
    /// The one native owner serializes this with its actual backend
    /// identity, device configuration and handle lifecycle. Independent
    /// native cancellation/terminal evidence is still required.
    pub fn invoke_fenced_speech(
        &mut self,
        port: &output_port::OutputPort,
        route: output_port::Route,
        dispatch: &mut output_port::NativeDispatch,
    ) -> Result<(), okur_core::semantic_contract::ErrorCode> {
        use okur_core::semantic_contract::ErrorCode;
        if self.kind == Synthesizer::NoSpeech
            || self.engine.name() == "No Speech"
            || self.preview.is_some()
            || (!dispatch.marks().is_empty() && (self.say_all_caps || !self.engine.follows_marks()))
        {
            return Err(ErrorCode::Unsupported);
        }
        let revision = self
            .manager_revision
            .load(std::sync::atomic::Ordering::Acquire);
        let identity = NativeOperationIdentity::new(dispatch.tag(), revision);
        dispatch.invoke_prepared(port, route, revision, |text, mark, pitch| {
            self.engine.speak_tagged(identity, text, mark, pitch)
        })
    }

    /// Existing selected native owner executes the exact cancellation
    /// request once. Native providers must separately qualify that
    /// their stop is scoped to their own operation/client and establish
    /// actual terminal release. A return is not proof of acoustic stop.
    pub fn cancel_fenced_speech(
        &mut self,
        port: &output_port::OutputPort,
        original_route: output_port::Route,
        dispatch: &mut output_port::NativeDispatch,
    ) -> Result<(), okur_core::semantic_contract::ErrorCode> {
        let revision = self
            .manager_revision
            .load(std::sync::atomic::Ordering::Acquire);
        let identity = NativeOperationIdentity::new(dispatch.tag(), revision);
        dispatch.invoke_cancel(port, original_route, revision, || {
            self.engine
                .control_tagged(identity, NativePlaybackControl::Stop)
        })
    }

    /// Apply the existing authorized pause/resume request to this exact
    /// native-owned utterance. Its effect remains pending until an
    /// independently observed Paused/Resumed receipt is reduced.
    pub fn pause_fenced_speech(
        &mut self,
        port: &output_port::OutputPort,
        route: output_port::Route,
        dispatch: &mut output_port::NativeDispatch,
    ) -> Result<(), okur_core::semantic_contract::ErrorCode> {
        let revision = self
            .manager_revision
            .load(std::sync::atomic::Ordering::Acquire);
        let identity = NativeOperationIdentity::new(dispatch.tag(), revision);
        dispatch.invoke_playback_control(port, route, revision, true, || {
            self.engine
                .control_tagged(identity, NativePlaybackControl::Pause)
        })
    }

    pub fn resume_fenced_speech(
        &mut self,
        port: &output_port::OutputPort,
        route: output_port::Route,
        dispatch: &mut output_port::NativeDispatch,
    ) -> Result<(), okur_core::semantic_contract::ErrorCode> {
        let revision = self
            .manager_revision
            .load(std::sync::atomic::Ordering::Acquire);
        let identity = NativeOperationIdentity::new(dispatch.tag(), revision);
        dispatch.invoke_playback_control(port, route, revision, false, || {
            self.engine
                .control_tagged(identity, NativePlaybackControl::Resume)
        })
    }

    /// Blocks until ongoing speech finishes rendering or until timeout.
    pub fn wait_until_done(&mut self, timeout_ms: u32) -> Result<(), TtsError> {
        self.engine.wait_until_done(timeout_ms)
    }

    /// Resolve an exact ID first; a display name must be unambiguous.
    fn resolve_voice(voices: &[VoiceInfo], wanted: &str) -> Option<String> {
        voices
            .iter()
            .find(|voice| voice.id == wanted)
            .or_else(|| {
                let mut names = voices.iter().filter(|voice| voice.name == wanted);
                let first = names.next()?;
                names.next().is_none().then_some(first)
            })
            .map(|voice| voice.id.clone())
    }

    pub(crate) fn cancel_preview(&mut self) -> Result<(), TtsError> {
        if let Some((mut preview, _)) = self.preview.take() {
            preview.stop()?;
        }
        Ok(())
    }

    pub(crate) fn start_preview(
        &mut self,
        voice: &okur_core::settings::VoiceSettings,
        text: &str,
    ) -> Result<(), TtsError> {
        self.manager_revision.store(
            next_manager_revision(),
            std::sync::atomic::Ordering::Release,
        );
        self.cancel_preview()?;
        self.engine.stop()?;
        let mut preview = self.synthesizers.make(voice.synthesizer)?;
        if voice.synthesizer != Synthesizer::NoSpeech && preview.name() == "No Speech" {
            return Err(TtsError::InitFailed(
                "preview provider has no speech".into(),
            ));
        }
        if let Some(wanted) = &voice.voice {
            let exact = Self::resolve_voice(&preview.get_voices(), wanted)
                .ok_or_else(|| TtsError::VoiceNotFound(wanted.clone()))?;
            preview.set_voice(&exact)?;
        }
        preview.set_rate(voice.rate)?;
        preview.set_volume(voice.volume)?;
        let sample =
            okur_core::pronounce::spoken_in(text, voice.punctuation, voice.text, &self.dictionary);
        preview.speak_pitched(&sample, voice.pitch, true)?;
        self.preview = Some((preview, std::time::Instant::now()));
        Ok(())
    }

    /// Native calls stay on the guarded speech worker. A failed preview is
    /// not a reason to replace a healthy primary provider.
    pub(crate) fn poll_preview(&mut self) -> Result<(), TtsError> {
        let Some((preview, started)) = self.preview.as_ref() else {
            return Ok(());
        };
        if !preview.worker_healthy() || started.elapsed() >= std::time::Duration::from_secs(30) {
            self.cancel_preview()?;
            return self.engine.speak("Voice preview unavailable.", true);
        }
        if !preview.is_speaking() {
            self.preview = None;
        }
        Ok(())
    }

    /// Replaces the active engine; the next voice settings are applied to it in full.
    pub fn set_engine(&mut self, engine: Box<dyn TtsEngine>) {
        self.manager_revision.store(
            next_manager_revision(),
            std::sync::atomic::Ordering::Release,
        );
        self.engine = engine;
        self.applied = None;
    }
}

impl okur_core::speech::SpeechOutput for TtsManager {
    fn set_dictionary(&mut self, entries: &[okur_core::dictionary::DictionaryEntry]) {
        self.manager_revision.store(
            next_manager_revision(),
            std::sync::atomic::Ordering::Release,
        );
        self.dictionary = entries.into();
    }

    /// Typing echo: kept out of the speech log, as JAWS keeps it out of its history; a capital
    /// at a raised pitch [obs, 406/s13].
    fn speak_echo(&mut self, text: &str) {
        let _ = self.engine.speak_pitched(
            &okur_core::pronounce::character(text),
            okur_core::pronounce::character_pitch(text, self.indicate_caps),
            true,
        );
    }

    fn speak(&mut self, text: &str, interrupt: bool) {
        let _ = self.speak(text, interrupt);
    }

    fn speak_symbols(&mut self, text: &str, interrupt: bool) {
        let _ = TtsManager::speak_symbols(self, text, interrupt);
    }

    /// The synthesizer says the character's name.
    fn speak_character(&mut self, text: &str, interrupt: bool) {
        let _ = self.engine.speak_pitched(
            &okur_core::pronounce::character(text),
            okur_core::pronounce::character_pitch(text, self.indicate_caps),
            interrupt,
        );
    }

    /// The synthesizer is given the spelled characters in parts, capitals raised.
    fn speak_spelled(&mut self, text: &str, interrupt: bool) {
        for (i, (part, pitch)) in okur_core::pronounce::spelled_parts(text, self.indicate_caps)
            .into_iter()
            .enumerate()
        {
            let _ = self.engine.speak_pitched(&part, pitch, interrupt && i == 0);
        }
    }

    /// The synthesizer spells the selection.
    fn speak_spelled_selection(&mut self, text: &str, interrupt: bool) {
        for (i, (part, pitch)) in okur_core::pronounce::spelled_parts(text, self.indicate_caps)
            .into_iter()
            .enumerate()
        {
            let _ = self.engine.speak_pitched(&part, pitch, interrupt && i == 0);
        }
    }

    /// The synthesizer says the character's phonetic word.
    fn speak_phonetic(&mut self, text: &str, interrupt: bool) {
        let _ = self.engine.speak_pitched(
            &okur_core::pronounce::phonetic(text),
            okur_core::pronounce::character_pitch(text, self.indicate_caps),
            interrupt,
        );
    }

    fn stop(&mut self) {
        let _ = self.stop();
    }

    fn is_speaking(&self) -> bool {
        self.is_speaking()
    }

    fn voices(&self) -> Vec<String> {
        self.get_voices().into_iter().map(|v| v.name).collect()
    }

    /// A new synthesizer, or a voice back to the synthesizer's default, starts the
    /// synthesizer anew; then the voice, rate and volume are set.
    /// Applies what differs from the voice settings last applied. A level of punctuation
    /// (Insert+Shift+2, or a site's own) is the manager's alone; a new rate or volume is set on
    /// the voice; only another synthesizer or voice starts or chooses it, which on SAPI
    /// enumerates its voices and can reload one (responsiveness review, 2026-10-19).
    fn configure(&mut self, voice: &okur_core::settings::VoiceSettings) {
        if self.portable_strict {
            self.settings = Some(voice.clone());
            self.apply(&voice.in_context(self.context));
            return;
        }
        let changed_identity = self.settings.as_ref().is_some_and(|old| {
            old.synthesizer != voice.synthesizer
                || old.voice != voice.voice
                || okur_core::settings::VoiceContext::ALL
                    .iter()
                    .any(|&context| {
                        old.contexts.get(context).voice != voice.contexts.get(context).voice
                    })
        });
        if changed_identity {
            self.applied = None;
            self.recovery_attempts = 0;
            if self.not_started.is_some() && voice.synthesizer == self.kind {
                // The logical kind can still name the provider that failed.
                // Reopen it only on a real user voice identity change.
                match self.synthesizers.make(voice.synthesizer) {
                    Ok(engine)
                        if engine.name() != "No Speech"
                            || voice.synthesizer == Synthesizer::NoSpeech =>
                    {
                        self.engine = engine;
                        self.voice_list = None;
                        self.voice = None;
                        self.not_started = None;
                    }
                    _ => tracing::warn!("requested speech provider is still unavailable"),
                }
            } else {
                self.not_started = None;
            }
        }
        self.settings = Some(voice.clone());
        self.apply(&voice.in_context(self.context));
    }

    fn set_cursor_voice(&mut self, context: okur_core::settings::VoiceContext) {
        self.cursor = context;
        self.use_context(context);
    }
}

impl TtsManager {
    /// Sets the voice of one context: what differs from the voice last applied.
    fn apply(&mut self, voice: &okur_core::settings::VoiceSettings) {
        self.manager_revision.store(
            next_manager_revision(),
            std::sync::atomic::Ordering::Release,
        );
        if self.portable_strict {
            if self.portable_profile_failed {
                return;
            }
            // Do not restart or substitute a provider from an ordinary
            // context transition. Explicit provider changes require a fresh
            // admission; a native setter failure is a session fault.
            if self.kind != voice.synthesizer {
                tracing::error!("portable provider change requires a fresh session");
                self.portable_profile_failed = true;
                return;
            }
            let same_native = self.applied.as_ref().is_some_and(|applied| {
                applied.synthesizer == voice.synthesizer
                    && applied.voice == voice.voice
                    && applied.rate == voice.rate
                    && applied.volume == voice.volume
            });
            if !same_native && self.engine.reconfigure_verified(voice).is_err() {
                tracing::error!("portable original profile change not verified");
                self.portable_profile_failed = true;
                return;
            }
            self.voice = voice.voice.clone();
            self.applied = Some(voice.clone());
            self.pitch = voice.pitch;
            self.punctuation = voice.punctuation;
            self.indicate_caps = voice.indicate_caps;
            self.say_all_caps = voice.say_all_caps;
            self.text = voice.text;
            return;
        }
        self.pitch = voice.pitch;
        self.punctuation = voice.punctuation;
        self.indicate_caps = voice.indicate_caps;
        self.say_all_caps = voice.say_all_caps;
        self.text = voice.text;
        let applied = self.applied.replace(voice.clone());
        if let Some(applied) =
            applied.filter(|a| a.synthesizer == voice.synthesizer && a.voice == voice.voice)
        {
            if applied.rate != voice.rate {
                let _ = self.set_rate(voice.rate);
            }
            if applied.volume != voice.volume {
                let _ = self.set_volume(voice.volume);
            }
            return;
        }
        let kind = voice.synthesizer;
        // Back to the synthesizer's own voice: set again by its id, where the synthesizer
        // tells it. Started anew at each such switch, a context's voice (the keyboard's)
        // cost a new synthesizer after every echoed key, and OneCore's old one talked on
        // (performance review 2026-10-25, finding 3).
        let back_to_default = voice.voice.is_none() && self.voice.is_some();
        let default = self.engine.default_voice().filter(|_| back_to_default);
        let mut started = false;
        if self.not_started == Some(kind) {
            // Never search the alternate provider for a failed provider's ID.
            let _ = self.set_rate(voice.rate);
            let _ = self.set_volume(voice.volume);
            return;
        }
        if kind != self.kind || (back_to_default && default.is_none()) {
            match self.synthesizers.make(kind) {
                Ok(engine) => {
                    self.engine = engine;
                    self.kind = kind;
                    self.voice_list = None;
                    self.voice = None;
                    started = true;
                }
                Err(e) => {
                    tracing::warn!(error = %e, ?kind, "synthesizer did not start; retaining available provider");
                    self.not_started = Some(kind);
                    let _ = self.engine.speak(
                        "Selected speech provider unavailable. Using available speech.",
                        true,
                    );
                    let _ = self.set_rate(voice.rate);
                    let _ = self.set_volume(voice.volume);
                    return;
                }
            }
        }
        let wanted = voice.voice.clone().or_else(|| default.filter(|_| !started));
        if let Some(name) = &wanted {
            if self.voice_list.is_none() {
                self.voice_list = Some(self.engine.get_voices());
            }
            let found = self
                .voice_list
                .as_deref()
                .and_then(|voices| Self::resolve_voice(voices, name));
            match found {
                Some(found) => match self.set_voice(&found) {
                    Ok(()) => self.voice = voice.voice.clone(),
                    Err(error) => {
                        tracing::warn!(%error, %name, "voice not set; using available speech");
                        if let Ok(replacement) = self.synthesizers.recover(self.engine.name()) {
                            if replacement.name() != "No Speech" {
                                self.engine = replacement;
                                self.not_started = Some(kind);
                                self.voice_list = None;
                                self.voice = None;
                            }
                        }
                        let _ = self
                            .engine
                            .speak("Selected voice unavailable. Using available speech.", true);
                    }
                },
                None => {
                    tracing::warn!(%name, "no such voice; using available speech");
                    if let Some(default) = self.engine.default_voice() {
                        let _ = self.engine.set_voice(&default);
                    }
                    self.voice = None;
                    let _ = self
                        .engine
                        .speak("Selected voice unavailable. Using available speech.", true);
                }
            }
        } else {
            self.voice = None;
        }
        self.punctuation = voice.punctuation;
        let _ = self.set_rate(voice.rate);
        let _ = self.set_volume(voice.volume);
    }
}

/// Kind of entry in the speech log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeechLogKind {
    Speak,
    Stop,
}

/// One speech log entry. `text` is the exact engine output, including the
/// `\u{1d}`/`\u{1e}` role markers, so it can be compared against JAWS speech history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpeechLogEntry {
    pub t_ms: u128,
    pub kind: SpeechLogKind,
    pub interrupt: bool,
    pub text: String,
}

/// Append-only JSON Lines speech log, kept open for the lifetime of the manager.
#[derive(Debug)]
pub struct SpeechLog {
    file: std::fs::File,
}

impl SpeechLog {
    /// Opens (creating if needed) the log at `path` for appending.
    pub fn open(path: impl AsRef<std::path::Path>) -> std::io::Result<Self> {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        Ok(Self { file })
    }

    fn record(&mut self, kind: SpeechLogKind, text: &str, interrupt: bool) {
        use std::io::Write;
        let entry = SpeechLogEntry {
            t_ms: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0),
            kind,
            interrupt,
            text: text.to_owned(),
        };
        if let Ok(mut line) = serde_json::to_string(&entry) {
            line.push('\n');
            let _ = self.file.write_all(line.as_bytes());
        }
    }

    /// Reads every entry from the log at `path`, skipping malformed lines.
    pub fn read(path: impl AsRef<std::path::Path>) -> std::io::Result<Vec<SpeechLogEntry>> {
        let content = std::fs::read_to_string(path)?;
        Ok(content
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Synthesizers whose `failing` kind does not start, noting each kind asked for.
    struct Trying {
        failing: Synthesizer,
        tries: Mutex<Vec<Synthesizer>>,
    }

    impl SynthesizerFactory for Trying {
        fn make(&self, kind: Synthesizer) -> Result<Box<dyn TtsEngine>, TtsError> {
            if let Ok(mut tries) = self.tries.lock() {
                tries.push(kind);
            }
            if kind == self.failing {
                return Err(TtsError::InitFailed("timed out".into()));
            }
            Ok(Box::new(NoSpeechEngine::new()))
        }
    }

    #[test]
    fn portable_verified_startup_refuses_compatibility_fallback_and_preserves_profile(
    ) -> Result<(), String> {
        use okur_core::settings::{VoiceContext, VoiceSettings};
        let mut voice = VoiceSettings {
            synthesizer: Synthesizer::Sapi5,
            voice: Some("exact-saved-id".into()),
            rate: 2,
            volume: 76,
            ..VoiceSettings::default()
        };
        voice.contexts.get_mut(VoiceContext::PcCursor).rate = Some(3);
        let original = voice.clone();
        let legacy = Arc::new(Trying {
            failing: Synthesizer::Sapi5,
            tries: Mutex::default(),
        });
        assert!(TtsManager::verified_startup(legacy.clone(), &voice).is_err());
        assert!(legacy
            .tries
            .lock()
            .map_err(|_| "legacy test mutex")?
            .is_empty());

        #[derive(Default)]
        struct Refusing {
            requested: Mutex<Vec<VoiceSettings>>,
            legacy_calls: std::sync::atomic::AtomicUsize,
        }
        impl SynthesizerFactory for Refusing {
            fn make(&self, _: Synthesizer) -> Result<Box<dyn TtsEngine>, TtsError> {
                self.legacy_calls
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                Err(TtsError::Unsupported("unexpected legacy fallback".into()))
            }
            fn make_verified_startup(
                &self,
                voice: &VoiceSettings,
            ) -> Result<Box<dyn TtsEngine>, TtsError> {
                self.requested
                    .lock()
                    .map_err(|_| TtsError::InitFailed("test mutex poisoned".into()))?
                    .push(voice.clone());
                // Even a returned silent engine must not grant input readiness.
                Ok(Box::new(NoSpeechEngine::new()))
            }
        }
        let refusing = Arc::new(Refusing::default());
        assert!(TtsManager::verified_startup(refusing.clone(), &voice).is_err());
        assert_eq!(
            *refusing
                .requested
                .lock()
                .map_err(|_| "requested test mutex")?,
            vec![voice.in_context(VoiceContext::PcCursor)]
        );
        assert_eq!(voice, original);
        assert_eq!(
            refusing
                .legacy_calls
                .load(std::sync::atomic::Ordering::Relaxed),
            0
        );
        Ok(())
    }

    #[test]
    fn portable_provider_loss_does_not_try_legacy_restart_or_alternate() -> Result<(), String> {
        let factory = Arc::new(Trying {
            failing: Synthesizer::Sapi5,
            tries: Mutex::default(),
        });
        let mut tts = TtsManager::with_engine(
            factory.clone(),
            Box::new(NoSpeechEngine::new()),
            Synthesizer::Sapi5,
        );
        // Isolate the recovery policy from native startup, which has its
        // own exact-provider admission tests.
        tts.portable_strict = true;
        let settings = okur_core::settings::VoiceSettings {
            synthesizer: Synthesizer::Sapi5,
            voice: Some("synthetic-exact-saved-id".into()),
            rate: 2,
            ..Default::default()
        };
        tts.settings = Some(settings.clone());
        assert!(!tts.restart());
        assert!(!tts.restart());
        assert!(factory
            .tries
            .lock()
            .map_err(|_| "recovery test mutex")?
            .is_empty());
        assert_eq!(tts.settings, Some(settings));
        assert_eq!(tts.recovery_attempts, 0);
        Ok(())
    }

    /// A synthesizer chosen that does not start: the first that does speaks instead, and the
    /// settings applied right after do not wait for the chosen one again; later ones try it.
    #[test]
    fn a_synthesizer_that_does_not_start_gives_way() {
        let trying = Arc::new(Trying {
            failing: Synthesizer::OneCore,
            tries: Mutex::default(),
        });
        let tts = TtsManager::starting(trying.clone(), Synthesizer::OneCore);
        assert_eq!(tts.kind, Synthesizer::Auto);
        assert_eq!(tts.not_started, Some(Synthesizer::OneCore));
        let tried = trying.tries.lock().map(|t| t.clone()).unwrap_or_default();
        assert_eq!(tried, vec![Synthesizer::OneCore, Synthesizer::Auto]);
        // One that starts is the one chosen.
        let tts = TtsManager::starting(trying, Synthesizer::Sapi5);
        assert_eq!(tts.kind, Synthesizer::Sapi5);
        assert_eq!(tts.not_started, None);
    }

    #[test]
    fn recovery_voice_requires_exact_installed_identity_and_explicit_fallback() {
        use crate::synthesizer::{recovery_voice, VoiceRecoverySelection};
        use okur_core::semantic_contract::ErrorCode;
        let mut catalog = vec![
            VoiceInfo {
                id: "local-one".into(),
                name: "Same".into(),
                language: None,
            },
            VoiceInfo {
                id: "local-two".into(),
                name: "Same".into(),
                language: None,
            },
            VoiceInfo {
                id: "third".into(),
                name: "local-one".into(),
                language: None,
            },
        ];
        assert_eq!(
            recovery_voice(&catalog, "local-one", Some("local-two")),
            Ok(VoiceRecoverySelection::Requested("local-one"))
        );
        assert_eq!(
            recovery_voice(&catalog, "Same", None),
            Err(ErrorCode::ProviderLost)
        );
        assert_eq!(
            recovery_voice(&catalog, "removed", Some("local-two")),
            Ok(VoiceRecoverySelection::ExplicitFallback("local-two"))
        );
        assert_eq!(
            recovery_voice(&catalog, "removed", Some("missing")),
            Err(ErrorCode::ProviderLost)
        );
        catalog.push(VoiceInfo {
            id: "local-one".into(),
            name: "duplicate ID".into(),
            language: None,
        });
        assert_eq!(
            recovery_voice(&catalog, "local-one", Some("local-two")),
            Err(ErrorCode::InvalidVersion)
        );
        assert_eq!(
            TtsManager::silent().configure_recovery_voice(&catalog, "local-two", None),
            Err(ErrorCode::Unsupported)
        );
    }

    #[test]
    fn exact_recovery_executes_once_and_preserves_saved_settings_on_unknown_effect() {
        use crate::synthesizer::VoiceRecoverySelection;
        use okur_core::semantic_contract::ErrorCode;
        use okur_core::settings::VoiceSettings;

        struct VoiceProbe {
            calls: Arc<Mutex<Vec<String>>>,
            fail: bool,
            unexpected: Arc<std::sync::atomic::AtomicUsize>,
        }
        impl TtsEngine for VoiceProbe {
            fn name(&self) -> &str {
                "Synthetic installed voice fixture"
            }
            fn speak(&mut self, _: &str, _: bool) -> Result<(), TtsError> {
                self.unexpected
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                Err(TtsError::SynthesisFailed(
                    "unexpected synthetic speech".into(),
                ))
            }
            fn stop(&mut self) -> Result<(), TtsError> {
                Ok(())
            }
            fn pause(&mut self) -> Result<(), TtsError> {
                Ok(())
            }
            fn resume(&mut self) -> Result<(), TtsError> {
                Ok(())
            }
            fn set_rate(&mut self, _: i32) -> Result<(), TtsError> {
                Ok(())
            }
            fn get_rate(&self) -> i32 {
                0
            }
            fn set_volume(&mut self, _: u16) -> Result<(), TtsError> {
                Ok(())
            }
            fn get_volume(&self) -> u16 {
                100
            }
            fn is_speaking(&self) -> bool {
                false
            }
            fn get_voices(&self) -> Vec<VoiceInfo> {
                self.unexpected
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                Vec::new()
            }
            fn set_voice(&mut self, id: &str) -> Result<(), TtsError> {
                self.calls
                    .lock()
                    .map_err(|_| TtsError::InitFailed("fixture".into()))?
                    .push(id.to_owned());
                if self.fail {
                    Err(TtsError::SynthesisFailed("synthetic unknown effect".into()))
                } else {
                    Ok(())
                }
            }
            fn wait_until_done(&mut self, _: u32) -> Result<(), TtsError> {
                Ok(())
            }
        }
        let catalog = [
            VoiceInfo {
                id: "local-a".into(),
                name: "Same".into(),
                language: None,
            },
            VoiceInfo {
                id: "local-b".into(),
                name: "Same".into(),
                language: None,
            },
        ];
        for fail in [false, true] {
            let calls = Arc::new(Mutex::new(Vec::new()));
            let unexpected = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let factory = Arc::new(Trying {
                failing: Synthesizer::Auto,
                tries: Mutex::default(),
            });
            let mut tts = TtsManager::with_engine(
                factory.clone(),
                Box::new(VoiceProbe {
                    calls: calls.clone(),
                    fail,
                    unexpected: unexpected.clone(),
                }),
                Synthesizer::Auto,
            );
            let saved = VoiceSettings {
                voice: Some("removed".into()),
                ..Default::default()
            };
            tts.settings = Some(saved.clone());
            tts.applied = Some(saved.clone());
            tts.voice = Some("old".into());
            tts.voice_list = Some(catalog.to_vec());
            assert_eq!(
                tts.configure_recovery_voice(&catalog, "removed", None),
                Err(ErrorCode::ProviderLost)
            );
            assert!(calls.lock().map(|c| c.is_empty()).unwrap_or(false));
            assert_eq!(tts.voice.as_deref(), Some("old"));
            let result = tts.configure_recovery_voice(&catalog, "removed", Some("local-b"));
            if fail {
                assert_eq!(result, Err(ErrorCode::OutcomeUnknown));
                assert_eq!(tts.voice, None);
            } else {
                assert_eq!(
                    result,
                    Ok(VoiceRecoverySelection::ExplicitFallback("local-b"))
                );
                assert_eq!(tts.voice.as_deref(), Some("local-b"));
            }
            assert_eq!(
                calls.lock().map(|c| c.clone()).ok(),
                Some(vec!["local-b".into()])
            );
            assert!(factory.tries.lock().map(|c| c.is_empty()).unwrap_or(false));
            assert_eq!(unexpected.load(std::sync::atomic::Ordering::Relaxed), 0);
            assert!(tts.applied.is_none());
            assert!(tts.voice_list.is_none());
            assert_eq!(
                tts.settings.as_ref().and_then(|s| s.voice.as_deref()),
                Some("removed")
            );
        }
    }

    #[test]
    fn exact_voice_id_wins_and_ambiguous_name_is_rejected() {
        let voices = vec![
            VoiceInfo {
                id: "local".into(),
                name: "Natural".into(),
                language: None,
            },
            VoiceInfo {
                id: "cloud".into(),
                name: "Natural".into(),
                language: None,
            },
            VoiceInfo {
                id: "other".into(),
                name: "local".into(),
                language: None,
            },
        ];
        assert_eq!(
            TtsManager::resolve_voice(&voices, "local").as_deref(),
            Some("local")
        );
        assert_eq!(TtsManager::resolve_voice(&voices, "Natural"), None);
        assert_eq!(TtsManager::resolve_voice(&voices, "absent"), None);
    }

    #[test]
    fn unavailable_provider_does_not_reload_on_context_changes() {
        use okur_core::settings::{VoiceContext, VoiceSettings};
        use okur_core::speech::SpeechOutput;
        let factory = Arc::new(Trying {
            failing: Synthesizer::Sapi5,
            tries: Mutex::default(),
        });
        let mut tts = TtsManager::starting(factory.clone(), Synthesizer::Sapi5);
        let mut settings = VoiceSettings {
            synthesizer: Synthesizer::Sapi5,
            voice: Some("missing".into()),
            ..Default::default()
        };
        settings.contexts.keyboard.voice = Some("another".into());
        tts.configure(&settings);
        tts.use_context(VoiceContext::Keyboard);
        tts.use_context(VoiceContext::PcCursor);
        assert_eq!(
            factory.tries.lock().map(|v| v.clone()).ok(),
            Some(vec![Synthesizer::Sapi5, Synthesizer::Auto])
        );
        assert_eq!(tts.not_started, Some(Synthesizer::Sapi5));
        assert!(!tts.restart());
    }

    #[test]
    fn test_no_speech_engine_lifecycle() {
        let mut engine = NoSpeechEngine::new();
        assert_eq!(engine.name(), "No Speech");
        assert_eq!(engine.last_spoken(), None);

        // Speak utterance with JAWS control formatting tokens
        assert!(engine
            .speak(" \u{001d} heading level 1 \u{001e} System Overview", false)
            .is_ok());
        assert_eq!(
            engine.last_spoken(),
            Some("  heading level 1  System Overview")
        );
        assert_eq!(engine.history().len(), 1);

        // Second utterance with interruption
        assert!(engine.speak("Second Line", true).is_ok());
        assert_eq!(engine.last_spoken(), Some("Second Line"));
        assert_eq!(engine.history().len(), 2);

        // Rate and volume clamping
        assert!(engine.set_rate(15).is_ok());
        assert_eq!(engine.get_rate(), 10);
        assert!(engine.set_rate(-20).is_ok());
        assert_eq!(engine.get_rate(), -10);

        assert!(engine.set_volume(150).is_ok());
        assert_eq!(engine.get_volume(), 100);

        // Clear history
        engine.clear_history();
        assert_eq!(engine.history().len(), 0);
        assert_eq!(engine.last_spoken(), None);
    }

    #[test]
    fn test_tts_manager_with_no_speech() {
        let mgr = TtsManager::new(Arc::new(SilentSynthesizers), Synthesizer::NoSpeech);
        assert!(mgr.is_ok(), "Manager creation should succeed");
        if let Ok(mut mgr) = mgr {
            assert_eq!(mgr.engine_name(), "No Speech");

            assert!(mgr.speak("Hello world", false).is_ok());
            assert!(mgr.stop().is_ok());
            assert!(mgr.pause().is_ok());
            assert!(mgr.resume().is_ok());
        }
    }
}
