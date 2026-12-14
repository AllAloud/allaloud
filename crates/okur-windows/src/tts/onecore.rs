//! OneCore voices: Windows 10 and 11's `Windows.Media.SpeechSynthesis`, the voices NVDA
//! defaults to.
//!
//! SAPI 5 adds noticeable latency between a key press and speech. Here each utterance is
//! synthesized to PCM in memory, its leading silence is trimmed, and it is played through our
//! own WASAPI shared-mode stream. So speech starts as soon as synthesis returns, and stopping
//! resets the stream's buffer at once. A generation counter makes an interrupting utterance or
//! a stop discard everything queued or playing before it.

/// A WAV stream's PCM format and samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WavFormat {
    pub channels: u16,
    pub sample_rate: u32,
    pub bits_per_sample: u16,
    pub block_align: u16,
}

/// The format and the `data` chunk of a RIFF WAVE file (what OneCore synthesizes).
pub fn parse_wav(bytes: &[u8]) -> Option<(WavFormat, &[u8])> {
    if bytes.get(0..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let u16_at = |at: usize| {
        Some(u16::from_le_bytes(
            bytes.get(at..at.checked_add(2)?)?.try_into().ok()?,
        ))
    };
    let u32_at = |at: usize| {
        Some(u32::from_le_bytes(
            bytes.get(at..at.checked_add(4)?)?.try_into().ok()?,
        ))
    };
    let mut format = None;
    let mut at = 12usize;
    while let (Some(id), Some(len)) = (
        bytes.get(at..at.checked_add(4)?),
        u32_at(at.checked_add(4)?),
    ) {
        let body = at.checked_add(8)?;
        let len = usize::try_from(len).ok()?;
        let end = body.checked_add(len)?;
        match id {
            b"fmt " => {
                // WASAPI below opens PCM, not float/compressed WAV. Validate
                // the format before constructing native format/size arguments.
                if len < 16 || end > bytes.len() || u16_at(body)? != 1 {
                    return None;
                }
                let channels = u16_at(body + 2)?;
                let sample_rate = u32_at(body + 4)?;
                let average_bytes = u32_at(body + 8)?;
                let block_align = u16_at(body + 12)?;
                let bits_per_sample = u16_at(body + 14)?;
                if !(1..=8).contains(&channels)
                    || !(8_000..=192_000).contains(&sample_rate)
                    || !matches!(bits_per_sample, 8 | 16 | 24 | 32)
                    || channels.checked_mul(bits_per_sample / 8)? != block_align
                    || sample_rate.checked_mul(u32::from(block_align))? != average_bytes
                {
                    return None;
                }
                format = Some(WavFormat {
                    channels,
                    sample_rate,
                    bits_per_sample,
                    block_align,
                });
            }
            b"data" => {
                let format: WavFormat = format?;
                // Streaming writers may leave the size unset or larger than
                // the received bytes. Keep only complete PCM frames.
                let data = bytes.get(body..end.min(bytes.len()))?;
                let frame = usize::from(format.block_align);
                if data.is_empty() || data.len() % frame != 0 {
                    return None;
                }
                return Some((format, data));
            }
            _ => {}
        }
        // Chunks are padded to an even size. Refuse overflowing/truncated headers.
        at = end.checked_add(len & 1)?;
    }
    None
}

/// `pcm` without its leading near-silence (16-bit samples quieter than `threshold`), so
/// speech starts at once. Whole frames are kept.
pub fn trim_leading_silence(pcm: &[u8], format: WavFormat, threshold: i16) -> &[u8] {
    if format.bits_per_sample != 16 || format.block_align == 0 {
        return pcm;
    }
    let frame = usize::from(format.block_align);
    let first_loud = pcm
        .as_chunks::<2>()
        .0
        .iter()
        .position(|s| i16::from_le_bytes(*s).unsigned_abs() >= threshold.unsigned_abs())
        .map_or(pcm.len(), |sample| sample * 2);
    pcm.get(first_loud - first_loud % frame..)
        .unwrap_or_default()
}

/// Longest piece of text synthesized at once: the voice starts after the first piece.
const MAX_CHUNK_CHARS: usize = 160;

/// An utterance split for synthesis: by line, and long lines after sentence ends (or at a
/// space). Synthesis takes time in proportion to the text, so a long utterance (Say All, a
/// whole page) synthesized in one piece would delay its first word, and an interruption
/// could not stop the synthesis already running.
pub fn speech_chunks(text: &str) -> Vec<String> {
    let mut chunks = Vec::new();
    for line in text.split(['\n', '\r', '\u{2028}', '\u{2029}']) {
        let mut current = String::new();
        let mut count = 0usize;
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            current.push(c);
            count += 1;
            let at_space = chars.peek().is_some_and(|n| n.is_whitespace());
            let sentence_end = matches!(c, '.' | '!' | '?' | ';' | ':') && at_space;
            if (sentence_end && count >= MAX_CHUNK_CHARS / 3)
                || (count >= MAX_CHUNK_CHARS && c.is_whitespace())
                || count >= MAX_CHUNK_CHARS * 2
            {
                chunks.push(std::mem::take(&mut current));
                count = 0;
            }
        }
        chunks.push(current);
    }
    chunks.retain(|c| !c.trim().is_empty());
    chunks
}

/// What an utterance handed to OneCore's worker answers, by the utterances in a row before it
/// that the worker could not speak: an error while it fails, counted toward the
/// synthesizer's restart.
fn failures_told(failures: u32) -> Result<(), crate::tts::TtsError> {
    match failures {
        0 => Ok(()),
        failed => Err(crate::tts::TtsError::SynthesisFailed(format!(
            "OneCore could not speak {failed} utterances in a row"
        ))),
    }
}

/// Our -10..10 rate scale as OneCore's speaking rate (0.5 to 6, 1 is normal).
pub fn speaking_rate(rate: i32) -> f64 {
    let rate = f64::from(rate.clamp(-10, 10));
    if rate >= 0.0 {
        1.0 + rate * 0.2
    } else {
        1.0 + rate * 0.05
    }
}

/// A pitch change on SAPI's scale (-10 to 10) as OneCore's audio pitch (0 to 2, 1 is
/// normal): +4, a capital letter, is 1.4.
pub fn audio_pitch(pitch: i32) -> f64 {
    1.0 + f64::from(pitch.clamp(-10, 10)) / 10.0
}

pub use engine::OneCoreEngine;

mod engine {
    use super::{
        audio_pitch, parse_wav, speaking_rate, speech_chunks, trim_leading_silence, WavFormat,
    };
    use crate::tts::{TtsEngine, TtsError, VoiceInfo};
    use okur_core::settings::VoiceSettings;
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
    use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, SyncSender};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    use windows::core::{implement, HSTRING, PCWSTR};
    use windows::Media::SpeechSynthesis::{
        SpeechAppendedSilence, SpeechPunctuationSilence, SpeechSynthesisStream, SpeechSynthesizer,
    };
    use windows::Storage::Streams::DataReader;
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::Media::Audio::{
        eConsole, eRender, EDataFlow, ERole, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator,
        IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator,
        AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
        AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, DEVICE_STATE, WAVEFORMATEX,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
    use windows_future::AsyncStatus;

    /// The playback buffer: 60 ms, in 100 ns units.
    const BUFFER_DURATION: i64 = 600_000;
    const POLL: Duration = Duration::from_millis(4);
    /// Samples quieter than this before speech are dropped.
    const SILENCE_THRESHOLD: i16 = 256;
    /// How often a synthesis in flight checks for an interruption.
    const SYNTHESIS_POLL: Duration = Duration::from_millis(2);

    enum Command {
        Speak {
            text: String,
            /// The pitch change, on SAPI's scale.
            pitch: i32,
            generation: u64,
            /// When the engine was asked to speak it, for the debug log's latency.
            asked: Instant,
            /// A Say All part's mark, recorded as the worker starts it.
            mark: Option<u64>,
        },
        Voice(String),
        Rate(f64),
        Volume(f64),
        VerifiedProfile(Box<VoiceSettings>, Sender<Result<(), TtsError>>),
    }

    #[derive(Default)]
    struct Shared {
        /// Raised by every interrupt and stop; work from an older generation is dropped.
        generation: AtomicU64,
        /// Utterances sent and not yet played or dropped.
        pending: AtomicUsize,
        /// The latest Say All part started, plus one (0: none since it was last read).
        reached: AtomicU64,
        /// Windows' default output changed: the next utterance opens a stream on it.
        device_changed: AtomicBool,
        /// Utterances in a row the worker could not speak (synthesis, its stream or the
        /// device failed); none since the last one spoken.
        failures: AtomicU32,
        stopped: AtomicBool,
        confirmed: AtomicBool,
        busy_since: Mutex<Option<Instant>>,
        // Content-free stage of the original initialization, observable
        // even when a native call never returns before its deadline.
        startup_stage: AtomicU32,
    }

    const PROVIDER_DEADLINE: Duration = Duration::from_secs(30);

    impl Shared {
        fn healthy(&self) -> bool {
            let stalled = self
                .busy_since
                .try_lock()
                .is_ok_and(|since| since.is_some_and(|at| at.elapsed() >= PROVIDER_DEADLINE));
            if stalled || self.failures.load(Ordering::Acquire) >= 5 {
                self.stop_worker();
            }
            !self.stopped.load(Ordering::Acquire)
        }

        fn stop_worker(&self) {
            if !self.stopped.swap(true, Ordering::AcqRel) {
                self.generation.fetch_add(1, Ordering::SeqCst);
            }
        }

        fn progress(&self) {
            if let Ok(mut since) = self.busy_since.lock() {
                *since = Some(Instant::now());
            }
        }
    }

    struct NativeWork<'a>(&'a Shared);
    impl<'a> NativeWork<'a> {
        fn begin(shared: &'a Shared) -> Self {
            shared.progress();
            Self(shared)
        }
    }
    impl Drop for NativeWork<'_> {
        fn drop(&mut self) {
            if let Ok(mut since) = self.0.busy_since.lock() {
                *since = None;
            }
        }
    }

    struct WorkerExit(Arc<Shared>);
    impl Drop for WorkerExit {
        fn drop(&mut self) {
            self.0.stop_worker();
        }
    }

    /// Tells the worker that Windows' default output changed. Its stream stayed on the device
    /// it first opened: plugged-in headphones or a Bluetooth headset made the new default,
    /// and Okur went on speaking through the speakers, in an office or a meeting (performance
    /// review 2026-11-02, speech finding 3; 2026-10-25 item 14).
    #[implement(IMMNotificationClient)]
    struct DeviceWatch(Arc<Shared>);

    impl IMMNotificationClient_Impl for DeviceWatch_Impl {
        fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
            Ok(())
        }

        fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
            Ok(())
        }

        fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
            Ok(())
        }

        fn OnDefaultDeviceChanged(
            &self,
            flow: EDataFlow,
            role: ERole,
            _: &PCWSTR,
        ) -> windows::core::Result<()> {
            if flow == eRender && role == eConsole {
                self.0.device_changed.store(true, Ordering::SeqCst);
            }
            Ok(())
        }

        fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
            Ok(())
        }
    }

    /// What the worker reports as it starts: the voices, and the one it started with.
    type Started = (Vec<VoiceInfo>, Option<String>);

    /// A synthesizer replaced (another synthesizer, or voice settings that start one anew)
    /// says nothing more: its worker drops what it had queued, as an interruption's raised
    /// generation makes it, and ends with its channel (performance review 2026-10-25,
    /// finding 3).
    impl Drop for OneCoreEngine {
        fn drop(&mut self) {
            self.shared.stop_worker();
        }
    }

    /// The OneCore speech driver: a worker thread synthesizes and plays utterances in order.
    pub struct OneCoreEngine {
        commands: SyncSender<Command>,
        shared: Arc<Shared>,
        voices: Vec<VoiceInfo>,
        /// The voice it started with, the system's default, by id.
        default_voice: Option<String>,
        rate: i32,
        volume: u16,
    }

    impl OneCoreEngine {
        /// Starts the worker; fails when OneCore speech or its voices are unavailable.
        /// Enumerate installed WinRT voices without creating a playback worker.
        pub(crate) fn installed_voices() -> Option<Vec<VoiceInfo>> {
            let _apartment = crate::com::Mta::enter().ok()?;
            Some(voice_list(SpeechSynthesizer::AllVoices().ok()?))
        }

        pub fn new() -> Result<Self, TtsError> {
            Self::start_worker(None)
        }

        pub(crate) fn verified_startup(settings: &VoiceSettings) -> Result<Self, TtsError> {
            Self::start_worker(Some(settings.clone()))
        }

        fn start_worker(settings: Option<VoiceSettings>) -> Result<Self, TtsError> {
            Self::start_worker_with_deadline(settings, Duration::from_secs(5))
        }

        fn start_worker_with_deadline(
            settings: Option<VoiceSettings>,
            readiness: Duration,
        ) -> Result<Self, TtsError> {
            let rate = settings.as_ref().map_or(0, |voice| voice.rate);
            let volume = settings.as_ref().map_or(100, |voice| voice.volume);
            let (tx, rx) = sync_channel::<Command>(512);
            let (ready_tx, ready_rx) = channel::<Result<Started, TtsError>>();
            let shared = Arc::new(Shared::default());
            let worker_shared = shared.clone();
            std::thread::Builder::new()
                .name("onecore-speech".into())
                .spawn(move || worker(rx, worker_shared, ready_tx, settings))
                .map_err(|e| TtsError::InitFailed(format!("OneCore worker: {e}")))?;
            let (voices, default_voice) = ready_rx.recv_timeout(readiness).map_err(|error| {
                let stage = shared.startup_stage.load(Ordering::Acquire);
                shared.stop_worker();
                tracing::error!(stage, %error, "OneCore original worker readiness unavailable");
                TtsError::InitFailed(format!(
                    "OneCore original worker readiness unavailable: stage={stage} ({error})"
                ))
            })??;
            Ok(Self {
                commands: tx,
                shared,
                voices,
                default_voice,
                rate,
                volume,
            })
        }

        /// Sends an utterance to the worker, after an interruption's raised generation.
        fn queue(
            &mut self,
            text: &str,
            pitch: i32,
            interrupt: bool,
            mark: Option<u64>,
        ) -> Result<(), TtsError> {
            let generation = if interrupt {
                self.shared.generation.fetch_add(1, Ordering::SeqCst) + 1
            } else {
                self.shared.generation.load(Ordering::SeqCst)
            };
            let clean = text.replace(['\u{001d}', '\u{001e}'], "");
            // An empty Say All part is still started, so reading goes on past it.
            if clean.trim().is_empty() && mark.is_none() {
                return Ok(());
            }
            self.shared.pending.fetch_add(1, Ordering::SeqCst);
            let sent = self.send(Command::Speak {
                text: clean,
                pitch,
                generation,
                asked: Instant::now(),
                mark,
            });
            if sent.is_err() {
                self.shared.pending.fetch_sub(1, Ordering::SeqCst);
            }
            sent?;
            // The worker speaks after this returns: its failures are told with the next
            // utterances, counted toward the synthesizer's restart. They were only logged, and
            // a synthesizer that kept failing was silent for the session (performance review
            // 2026-11-02, speech finding 4).
            super::failures_told(self.shared.failures.load(Ordering::SeqCst))
        }

        fn send(&self, command: Command) -> Result<(), TtsError> {
            if !self.shared.healthy() {
                return Err(TtsError::SynthesisFailed("OneCore worker unhealthy".into()));
            }
            self.commands.try_send(command).map_err(|error| {
                // Interrupt obsolete queued work, never wait for native playback.
                self.shared.stop_worker();
                TtsError::SynthesisFailed(
                    match error {
                        std::sync::mpsc::TrySendError::Full(_) => "OneCore queue exhausted",
                        std::sync::mpsc::TrySendError::Disconnected(_) => "OneCore worker stopped",
                    }
                    .into(),
                )
            })
        }
    }

    fn voice_list(
        voices: impl IntoIterator<Item = windows::Media::SpeechSynthesis::VoiceInformation>,
    ) -> Vec<VoiceInfo> {
        voices
            .into_iter()
            .filter_map(|v| {
                Some(VoiceInfo {
                    id: v.Id().ok()?.to_string(),
                    name: v.DisplayName().ok()?.to_string(),
                    language: v.Language().ok().map(|l| l.to_string()),
                })
            })
            .collect()
    }

    type Synthesis = windows_future::IAsyncOperation<SpeechSynthesisStream>;

    /// Starts synthesizing `text` in the background.
    fn start(synth: &SpeechSynthesizer, text: &str) -> Option<Synthesis> {
        synth
            .SynthesizeTextToStreamAsync(&HSTRING::from(text))
            .map_err(|e| tracing::warn!("OneCore synthesis failed to start: {e}"))
            .ok()
    }

    /// The WAV a synthesis produced, or `None` when it failed or speech was interrupted
    /// first: an interrupted synthesis is cancelled instead of waited for, so a long stale
    /// utterance never holds up the next one.
    fn finish(op: &Synthesis, cancelled: &dyn Fn() -> bool) -> Option<Vec<u8>> {
        loop {
            match op.Status() {
                Ok(AsyncStatus::Started) => {
                    if cancelled() {
                        let _ = op.Cancel();
                        return None;
                    }
                    std::thread::sleep(SYNTHESIS_POLL);
                }
                Ok(AsyncStatus::Completed) => break,
                other => {
                    tracing::warn!("OneCore synthesis ended with {other:?}");
                    return None;
                }
            }
        }
        let read = || -> windows::core::Result<Vec<u8>> {
            let stream = op.GetResults()?;
            const MAX_WAV_BYTES: u64 = 32 * 1024 * 1024;
            let size = stream.Size()?;
            if size > MAX_WAV_BYTES {
                return Err(windows::core::Error::from_hresult(windows::core::HRESULT(
                    0x80070057u32 as i32,
                )));
            }
            let size = size as u32;
            let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
            let load = reader.LoadAsync(size)?;
            // DataReader's async load is a separate operation. Do not join
            // an obsolete stream indefinitely after synthesis completed.
            let loaded = loop {
                if cancelled() {
                    let _ = load.Cancel();
                    return Ok(Vec::new());
                }
                match load.Status()? {
                    AsyncStatus::Started => std::thread::sleep(SYNTHESIS_POLL),
                    AsyncStatus::Completed => break load.GetResults()?,
                    _ => {
                        return Err(windows::core::Error::from_hresult(windows::core::HRESULT(
                            0x80004005u32 as i32,
                        )))
                    }
                }
            };
            if loaded > size {
                return Err(windows::core::Error::from_hresult(windows::core::HRESULT(
                    0x80070057u32 as i32,
                )));
            }
            let mut bytes = vec![0u8; usize::try_from(loaded).unwrap_or(0)];
            reader.ReadBytes(&mut bytes)?;
            Ok(bytes)
        };
        read()
            .map_err(|e| tracing::warn!("OneCore stream read failed: {e}"))
            .ok()
    }

    /// Speaks an utterance chunk by chunk: the next chunk is synthesized while the current
    /// one plays, and an interruption stops playback and cancels the synthesis in flight.
    /// False where it could not be spoken (an interruption is no failure).
    fn speak_chunks(
        synth: &SpeechSynthesizer,
        output: &mut Option<Output>,
        chunks: &[String],
        cancelled: &dyn Fn() -> bool,
        asked: Instant,
        shared: &Shared,
    ) -> bool {
        let started = Instant::now();
        let mut spoken = true;
        let mut first_audio = Some((asked, started));
        let mut next = chunks.first().and_then(|c| start(synth, c));
        for index in 0..chunks.len() {
            if cancelled() {
                break;
            }
            shared.progress();
            let Some(op) = next.take() else {
                spoken = cancelled();
                break;
            };
            let Some(wav) = finish(&op, cancelled) else {
                spoken = cancelled();
                break;
            };
            if cancelled() {
                break;
            }
            shared.progress();
            next = chunks.get(index + 1).and_then(|c| start(synth, c));
            let Some((format, pcm)) = parse_wav(&wav) else {
                spoken = false;
                break;
            };
            let pcm = trim_leading_silence(pcm, format, SILENCE_THRESHOLD);
            if output.as_ref().is_none_or(|o| o.format != format) {
                if let Some(old) = output.take() {
                    old.stop();
                }
                *output = Output::open(format)
                    .map_err(|e| tracing::warn!("audio output: {e}"))
                    .ok();
            }
            let Some(out) = output.as_ref() else {
                spoken = false;
                break;
            };
            let last = index + 1 == chunks.len();
            if let Err(e) = out.play(pcm, cancelled, last, shared, &mut first_audio) {
                tracing::warn!("audio playback: {e}");
                *output = None;
                spoken = false;
                break;
            }
            if cancelled() {
                break;
            }
            shared.progress();
        }
        if let Some(op) = next {
            let _ = op.Cancel();
        }
        if let Some(out) = output.as_ref() {
            out.stop();
        }
        spoken
    }

    /// A WASAPI shared-mode stream on the default output, for one PCM format.
    struct Output {
        format: WavFormat,
        client: IAudioClient,
        render: IAudioRenderClient,
        frames: u32,
        /// The stream is started (between chunks of an utterance).
        running: std::cell::Cell<bool>,
    }

    impl Output {
        fn open(format: WavFormat) -> windows::core::Result<Self> {
            let wave = WAVEFORMATEX {
                wFormatTag: 1, // WAVE_FORMAT_PCM
                nChannels: format.channels,
                nSamplesPerSec: format.sample_rate,
                nAvgBytesPerSec: format.sample_rate * u32::from(format.block_align),
                nBlockAlign: format.block_align,
                wBitsPerSample: format.bits_per_sample,
                cbSize: 0,
            };
            // SAFETY: WASAPI activation and initialization with a valid format.
            unsafe {
                let report = |stage: &'static str, error: windows::core::Error| {
                    tracing::warn!(
                        stage,
                        hresult = error.code().0,
                        "OneCore render prerequisite failed"
                    );
                    error
                };
                let enumerator: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                        .map_err(|e| report("enumerator", e))?;
                let device = enumerator
                    .GetDefaultAudioEndpoint(eRender, eConsole)
                    .map_err(|e| report("default-render-endpoint", e))?;
                let client: IAudioClient = device
                    .Activate(CLSCTX_ALL, None)
                    .map_err(|e| report("activate-audio-client", e))?;
                client
                    .Initialize(
                        AUDCLNT_SHAREMODE_SHARED,
                        AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                        BUFFER_DURATION,
                        0,
                        &wave,
                        None,
                    )
                    .map_err(|e| report("initialize-audio-client", e))?;
                let frames = client
                    .GetBufferSize()
                    .map_err(|e| report("buffer-size", e))?;
                let render: IAudioRenderClient = client
                    .GetService()
                    .map_err(|e| report("render-service", e))?;
                Ok(Self {
                    format,
                    client,
                    render,
                    frames,
                    running: std::cell::Cell::new(false),
                })
            }
        }

        /// Queues `pcm` for playback, starting the stream if needed, until all of it is
        /// written, or until `cancelled` (then buffered audio is dropped at once). With
        /// `drain`, also waits until the device has played it (the utterance's last chunk);
        /// otherwise the stream keeps running for the next chunk, without a gap.
        fn play(
            &self,
            pcm: &[u8],
            cancelled: &dyn Fn() -> bool,
            drain: bool,
            shared: &Shared,
            first_audio: &mut Option<(Instant, Instant)>,
        ) -> windows::core::Result<()> {
            let frame = usize::from(self.format.block_align.max(1));
            let mut pending = pcm;
            let mut last_padding = self.frames;
            // SAFETY: the render buffer is written within the frames WASAPI granted.
            unsafe {
                if !self.running.get() {
                    self.client.Start()?;
                    self.running.set(true);
                }
                loop {
                    if cancelled() {
                        self.stop();
                        return Ok(());
                    }
                    let padding = self.client.GetCurrentPadding()?;
                    if padding < last_padding {
                        // Actual drain progress, not the act of polling a stuck device.
                        shared.progress();
                    }
                    last_padding = padding;
                    if pending.len() < frame {
                        // Drained once the device has played what is queued.
                        if !drain || padding == 0 {
                            break;
                        }
                        std::thread::sleep(POLL);
                        continue;
                    }
                    let free = self.frames.saturating_sub(padding);
                    let n = (pending.len() / frame).min(usize::try_from(free).unwrap_or(0));
                    if n == 0 {
                        std::thread::sleep(POLL);
                        continue;
                    }
                    let count = u32::try_from(n).unwrap_or(0);
                    let buffer = self.render.GetBuffer(count)?;
                    let (now, rest) = pending.split_at(n * frame);
                    std::ptr::copy_nonoverlapping(now.as_ptr(), buffer, now.len());
                    self.render.ReleaseBuffer(count, 0)?;
                    shared.progress();
                    shared.confirmed.store(true, Ordering::Release);
                    if let Some((asked, started)) = first_audio.take() {
                        // First successful submission to WASAPI, not estimated audible onset.
                        tracing::debug!(
                            ms = asked.elapsed().as_millis(),
                            synthesis_ms = started.elapsed().as_millis(),
                            "speech audio started"
                        );
                    }
                    pending = rest;
                }
            }
            Ok(())
        }

        /// Stops the stream and drops whatever it still holds.
        fn stop(&self) {
            if self.running.replace(false) {
                // SAFETY: plain calls on a valid, started client.
                unsafe {
                    let _ = self.client.Stop();
                    let _ = self.client.Reset();
                }
            }
        }
    }

    // This is executed by the original OneCore worker before it announces
    // readiness. It does not play speech or alter Windows defaults.
    fn apply_exact_profile(
        synth: &SpeechSynthesizer,
        default: Option<&str>,
        settings: &VoiceSettings,
    ) -> Result<(), TtsError> {
        let fail = |stage: &'static str| {
            tracing::error!(stage, "OneCore portable profile refused");
            TtsError::InitFailed(format!("OneCore portable profile: {stage}"))
        };
        if !(-10..=10).contains(&settings.rate) || settings.volume > 100 {
            return Err(fail("profile-bounds"));
        }
        let id = settings
            .voice
            .as_deref()
            .or(default)
            .ok_or_else(|| fail("default-token"))?;
        if id.is_empty() || id.len() > 4096 || id.contains('\0') {
            return Err(fail("token-bounds"));
        }
        let mut matched = None;
        for token in SpeechSynthesizer::AllVoices().map_err(|_| fail("voice-catalog"))? {
            let actual = token
                .Id()
                .map_err(|_| fail("catalog-token-readback"))?
                .to_string();
            if actual == id && matched.replace(token).is_some() {
                return Err(fail("duplicate-token"));
            }
        }
        let token = matched.ok_or_else(|| fail("token-not-installed"))?;
        if synth
            .Voice()
            .and_then(|v| v.Id())
            .map_err(|_| fail("read-voice"))?
            != id
        {
            synth.SetVoice(&token).map_err(|_| fail("set-voice"))?;
        }
        let options = synth.Options().map_err(|_| fail("native-options"))?;
        let rate = speaking_rate(settings.rate);
        let volume = f64::from(settings.volume) / 100.0;
        options
            .SetSpeakingRate(rate)
            .map_err(|_| fail("set-rate"))?;
        options
            .SetAudioVolume(volume)
            .map_err(|_| fail("set-volume"))?;
        let actual_rate = options.SpeakingRate().map_err(|_| fail("read-rate"))?;
        let actual_volume = options.AudioVolume().map_err(|_| fail("read-volume"))?;
        if synth
            .Voice()
            .and_then(|v| v.Id())
            .map_err(|_| fail("read-voice"))?
            != id
        {
            return Err(fail("voice-mismatch"));
        }
        if !actual_rate.is_finite() || (actual_rate - rate).abs() > 1e-6 {
            return Err(fail("rate-mismatch"));
        }
        if !actual_volume.is_finite() || (actual_volume - volume).abs() > 1e-6 {
            return Err(fail("volume-mismatch"));
        }
        Ok(())
    }

    fn prepare_startup(
        synth: &SpeechSynthesizer,
        default: Option<&str>,
        settings: &VoiceSettings,
    ) -> Result<Output, TtsError> {
        apply_exact_profile(synth, default, settings)?;
        let fail = |stage: &'static str| {
            tracing::error!(stage, "OneCore portable readiness refused");
            TtsError::InitFailed(format!("OneCore portable readiness: {stage}"))
        };
        // Establish actual stream format and initialize the default WASAPI
        // client without submitting any sample audio.
        let deadline = Instant::now() + Duration::from_secs(3);
        let sample = start(synth, "AllAloud").ok_or_else(|| fail("synthesis-start"))?;
        let bytes = finish(&sample, &|| Instant::now() >= deadline)
            .ok_or_else(|| fail("synthesis-completion"))?;
        let (format, _) = parse_wav(&bytes).ok_or_else(|| fail("pcm-format"))?;
        if Instant::now() >= deadline {
            return Err(fail("synthesis-deadline"));
        }
        Output::open(format).map_err(|error| {
            // HRESULT is a numeric diagnostic, not a provider/endpoint ID.
            tracing::error!(
                hresult = error.code().0,
                "OneCore default render initialization failed"
            );
            fail("render-initialize")
        })
    }

    fn worker(
        commands: Receiver<Command>,
        shared: Arc<Shared>,
        ready: Sender<Result<Started, TtsError>>,
        settings: Option<VoiceSettings>,
    ) {
        let _exit = WorkerExit(shared.clone());
        let startup_work = NativeWork::begin(&shared);
        shared.startup_stage.store(1, Ordering::Release);
        let _apartment = match crate::com::Mta::enter() {
            Ok(apartment) => apartment,
            Err(error) => {
                let _ = ready.send(Err(TtsError::InitFailed(error.to_string())));
                return;
            }
        };
        shared.startup_stage.store(2, Ordering::Release);
        let started = SpeechSynthesizer::new().and_then(|synth| {
            shared.startup_stage.store(3, Ordering::Release);
            let voices = voice_list(SpeechSynthesizer::AllVoices()?);
            Ok((synth, voices))
        });
        let mut output: Option<Output> = None;
        let original_default;
        let synth = match started {
            Ok((synth, voices)) if !voices.is_empty() => {
                shared.startup_stage.store(4, Ordering::Release);
                // No silence padded after each utterance or at punctuation, as NVDA sets it:
                // the next utterance follows at once (Windows 10 1803 and later).
                if let Ok(options) = synth.Options() {
                    let _ = options.SetAppendedSilence(SpeechAppendedSilence::Min);
                    let _ = options.SetPunctuationSilence(SpeechPunctuationSilence::Min);
                }
                let default = synth
                    .Voice()
                    .and_then(|v| v.Id())
                    .ok()
                    .map(|id| id.to_string());
                original_default = default.clone();
                if let Some(settings) = settings.as_ref() {
                    shared.startup_stage.store(5, Ordering::Release);
                    match prepare_startup(&synth, default.as_deref(), settings) {
                        Ok(prepared) => output = Some(prepared),
                        Err(error) => {
                            let _ = ready.send(Err(error));
                            return;
                        }
                    }
                }
                shared.startup_stage.store(6, Ordering::Release);
                if !shared.healthy() || ready.send(Ok((voices, default))).is_err() {
                    return;
                }
                synth
            }
            Ok(_) => {
                let _ = ready.send(Err(TtsError::InitFailed("no OneCore voices".into())));
                return;
            }
            Err(e) => {
                let _ = ready.send(Err(TtsError::InitFailed(format!("OneCore: {e}"))));
                return;
            }
        };
        // SAFETY: COM calls on this thread's apartment; the watch is removed below.
        let watch: IMMNotificationClient = DeviceWatch(shared.clone()).into();
        let devices: Option<IMMDeviceEnumerator> =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok();
        let watching = devices.as_ref().is_some_and(|devices| {
            // SAFETY: a valid enumerator and client, alive while registered.
            unsafe { devices.RegisterEndpointNotificationCallback(&watch) }
                .map_err(|e| tracing::warn!("default output not watched: {e}"))
                .is_ok()
        });
        drop(startup_work);
        for command in commands {
            if shared.stopped.load(Ordering::Acquire) {
                break;
            }
            let _work = NativeWork::begin(&shared);
            match command {
                Command::Speak {
                    text,
                    pitch,
                    generation,
                    asked,
                    mark,
                } => {
                    let cancelled = || shared.generation.load(Ordering::SeqCst) != generation;
                    if cancelled() {
                        shared.pending.fetch_sub(1, Ordering::SeqCst);
                        continue;
                    }
                    if let Some(mark) = mark {
                        shared.reached.store(mark + 1, Ordering::SeqCst);
                    }
                    // A changed pitch (a capital letter) holds for this utterance only.
                    let set_pitch = |value: f64| {
                        if let Err(e) = synth.Options().and_then(|o| o.SetAudioPitch(value)) {
                            tracing::warn!("OneCore pitch: {e}");
                        }
                    };
                    if pitch != 0 {
                        set_pitch(audio_pitch(pitch));
                    }
                    // Another default output: the stream opens anew on it.
                    if shared.device_changed.swap(false, Ordering::SeqCst) {
                        if let Some(old) = output.take() {
                            old.stop();
                        }
                        tracing::debug!("default output changed: the stream opens anew");
                    }
                    // A panic in a WinRT or WASAPI call left the utterance pending, and
                    // Okur seemed to speak for good: it counts as one not spoken.
                    let spoken = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        speak_chunks(
                            &synth,
                            &mut output,
                            &speech_chunks(&text),
                            &cancelled,
                            asked,
                            &shared,
                        )
                    }))
                    .unwrap_or_else(|_| {
                        shared.stop_worker();
                        tracing::error!("OneCore speech panicked");
                        output = None;
                        false
                    });
                    if !cancelled() {
                        if spoken {
                            shared.failures.store(0, Ordering::SeqCst);
                        } else {
                            shared.failures.fetch_add(1, Ordering::SeqCst);
                        }
                    }
                    if pitch != 0 {
                        set_pitch(1.0);
                    }
                    shared.pending.fetch_sub(1, Ordering::SeqCst);
                }
                Command::Voice(id) => {
                    let found = SpeechSynthesizer::AllVoices().ok().and_then(|voices| {
                        voices.into_iter().find(|v| {
                            v.Id().is_ok_and(|i| i == id.as_str())
                                || v.DisplayName().is_ok_and(|n| {
                                    n.to_string().to_lowercase().contains(&id.to_lowercase())
                                })
                        })
                    });
                    match found.map(|v| synth.SetVoice(&v)) {
                        Some(Ok(())) => {}
                        Some(Err(e)) => tracing::warn!("OneCore voice {id}: {e}"),
                        None => tracing::warn!("OneCore voice {id} not found"),
                    }
                }
                Command::Rate(rate) => {
                    if let Err(e) = synth.Options().and_then(|o| o.SetSpeakingRate(rate)) {
                        tracing::warn!("OneCore rate: {e}");
                    }
                }
                Command::Volume(volume) => {
                    if let Err(e) = synth.Options().and_then(|o| o.SetAudioVolume(volume)) {
                        tracing::warn!("OneCore volume: {e}");
                    }
                }
                Command::VerifiedProfile(settings, reply) => {
                    let result =
                        apply_exact_profile(&synth, original_default.as_deref(), &settings);
                    if result.is_err() {
                        shared.stop_worker();
                    }
                    let _ = reply.send(result);
                }
            }
        }
        if let Some(devices) = devices.filter(|_| watching) {
            // SAFETY: the client registered above.
            let _ = unsafe { devices.UnregisterEndpointNotificationCallback(&watch) };
        }
    }

    impl TtsEngine for OneCoreEngine {
        fn name(&self) -> &str {
            "OneCore"
        }

        fn default_voice(&self) -> Option<String> {
            self.default_voice.clone()
        }

        fn speak(&mut self, text: &str, interrupt: bool) -> Result<(), TtsError> {
            self.speak_pitched(text, 0, interrupt)
        }

        fn speak_pitched(
            &mut self,
            text: &str,
            pitch: i32,
            interrupt: bool,
        ) -> Result<(), TtsError> {
            self.queue(text, pitch, interrupt, None)
        }

        fn speak_marked(
            &mut self,
            text: &str,
            mark: u64,
            pitch: i32,
            interrupt: bool,
        ) -> Result<(), TtsError> {
            self.queue(text, pitch, interrupt, Some(mark))
        }

        fn reached(&mut self) -> Option<u64> {
            self.shared.reached.swap(0, Ordering::SeqCst).checked_sub(1)
        }

        fn follows_marks(&self) -> bool {
            true
        }
        fn stop(&mut self) -> Result<(), TtsError> {
            self.shared.generation.fetch_add(1, Ordering::SeqCst);
            self.shared.reached.store(0, Ordering::SeqCst);
            Ok(())
        }

        fn pause(&mut self) -> Result<(), TtsError> {
            Err(TtsError::Unsupported("OneCore pause".into()))
        }

        fn resume(&mut self) -> Result<(), TtsError> {
            Err(TtsError::Unsupported("OneCore resume".into()))
        }

        fn set_rate(&mut self, rate: i32) -> Result<(), TtsError> {
            self.rate = rate.clamp(-10, 10);
            self.send(Command::Rate(speaking_rate(self.rate)))
        }

        fn reconfigure_verified(&mut self, voice: &VoiceSettings) -> Result<(), TtsError> {
            use okur_core::settings::Synthesizer;
            if !matches!(voice.synthesizer, Synthesizer::OneCore | Synthesizer::Auto)
                || (voice.synthesizer == Synthesizer::Auto && voice.voice.is_some())
            {
                return Err(TtsError::Unsupported(
                    "OneCore original provider change".into(),
                ));
            }
            self.stop()?;
            self.wait_until_done(750)?;
            let (tx, rx) = channel();
            self.send(Command::VerifiedProfile(Box::new(voice.clone()), tx))?;
            match rx.recv_timeout(Duration::from_millis(1000)) {
                Ok(Ok(())) if self.shared.healthy() => {
                    self.rate = voice.rate;
                    self.volume = voice.volume;
                    Ok(())
                }
                _ => {
                    self.shared.stop_worker();
                    Err(TtsError::SynthesisFailed(
                        "OneCore original profile readback unavailable".into(),
                    ))
                }
            }
        }

        fn get_rate(&self) -> i32 {
            self.rate
        }

        fn set_volume(&mut self, volume: u16) -> Result<(), TtsError> {
            self.volume = volume.min(100);
            self.send(Command::Volume(f64::from(self.volume) / 100.0))
        }

        fn get_volume(&self) -> u16 {
            self.volume
        }

        fn is_speaking(&self) -> bool {
            self.shared.healthy() && self.shared.pending.load(Ordering::SeqCst) > 0
        }

        fn worker_healthy(&self) -> bool {
            self.shared.healthy()
        }

        fn recovery_confirmed(&self) -> bool {
            self.shared.confirmed.load(Ordering::Acquire)
        }

        fn get_voices(&self) -> Vec<VoiceInfo> {
            self.voices.clone()
        }

        fn set_voice(&mut self, voice_id: &str) -> Result<(), TtsError> {
            let wanted = voice_id.to_lowercase();
            if !self
                .voices
                .iter()
                .any(|v| v.id == voice_id || v.name.to_lowercase().contains(&wanted))
            {
                return Err(TtsError::VoiceNotFound(voice_id.to_owned()));
            }
            self.send(Command::Voice(voice_id.to_owned()))
        }

        fn wait_until_done(&mut self, timeout_ms: u32) -> Result<(), TtsError> {
            let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms));
            loop {
                if !self.shared.healthy() {
                    return Err(TtsError::SynthesisFailed(
                        "OneCore completion worker unavailable".into(),
                    ));
                }
                if self.shared.pending.load(Ordering::SeqCst) == 0 {
                    return Ok(());
                }
                if Instant::now() >= deadline {
                    return Err(TtsError::SynthesisFailed(
                        "OneCore completion deadline exceeded".into(),
                    ));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
    #[cfg(test)]
    mod health_tests {
        use super::*;

        #[test]
        fn native_onecore_exact_profile_acknowledges_on_original_worker() -> Result<(), String> {
            use okur_core::settings::Synthesizer;
            let _audio = crate::TEST_AUDIO_LOCK
                .lock()
                .map_err(|_| "audio fixture lock")?;
            // This test qualifies the actual original worker's profile
            // transition, not startup latency. Give CI's contended WinRT
            // fixture setup a separate 15s bound. Ordinary and verified
            // portable startup keep their existing five-second deadline.
            let mut engine =
                OneCoreEngine::start_worker_with_deadline(None, Duration::from_secs(15))
                    .map_err(|e| e.to_string())?;
            let original = engine
                .default_voice()
                .ok_or("original OneCore default missing")?;
            let profile = VoiceSettings {
                synthesizer: Synthesizer::OneCore,
                voice: Some(original),
                rate: 2,
                volume: 73,
                ..Default::default()
            };
            engine
                .reconfigure_verified(&profile)
                .map_err(|e| e.to_string())?;
            assert_eq!((engine.get_rate(), engine.get_volume()), (2, 73));
            let missing = VoiceSettings {
                voice: Some("AllAloud-private-nonexistent-OneCore-token".into()),
                ..profile
            };
            assert!(engine.reconfigure_verified(&missing).is_err());
            assert!(!engine.worker_healthy());
            assert_eq!((engine.get_rate(), engine.get_volume()), (2, 73));
            Ok(())
        }

        #[test]
        fn a_stalled_native_worker_is_latched_and_cancelled() {
            let shared = Shared::default();
            assert!(shared.healthy());
            if let Ok(mut since) = shared.busy_since.lock() {
                *since = Instant::now().checked_sub(PROVIDER_DEADLINE + Duration::from_secs(1));
            }
            assert!(!shared.healthy());
            assert_eq!(shared.generation.load(Ordering::Acquire), 1);
            shared.progress();
            assert!(!shared.healthy());
            assert_eq!(shared.generation.load(Ordering::Acquire), 1);
        }

        #[test]
        fn worker_exit_is_observable_while_idle() {
            let shared = Arc::new(Shared::default());
            {
                let _exit = WorkerExit(shared.clone());
                assert!(shared.healthy());
                assert!(!shared.confirmed.load(Ordering::Acquire));
            }
            assert!(!shared.healthy());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The worker's failures in a row are told with the next utterances, as errors the
    /// synthesizer's restart counts; one spoken clears them.
    #[test]
    fn onecores_failures_are_told() {
        assert!(failures_told(0).is_ok());
        assert!(failures_told(1).is_err());
        assert!(failures_told(7).is_err());
    }

    fn wav(samples: &[i16]) -> Vec<u8> {
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&1u16.to_le_bytes()); // mono
        out.extend_from_slice(&22_050u32.to_le_bytes());
        out.extend_from_slice(&44_100u32.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        // An unknown odd-sized chunk before the data, padded to even.
        out.extend_from_slice(b"LIST");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&[1, 2, 3, 0]);
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&data);
        out
    }

    #[test]
    fn wav_data_is_found_after_other_chunks() {
        let bytes = wav(&[0, 10, -4000, 7000]);
        let (format, pcm) = parse_wav(&bytes).unwrap_or((
            WavFormat {
                channels: 0,
                sample_rate: 0,
                bits_per_sample: 0,
                block_align: 0,
            },
            &[],
        ));
        assert_eq!(
            format,
            WavFormat {
                channels: 1,
                sample_rate: 22_050,
                bits_per_sample: 16,
                block_align: 2
            }
        );
        assert_eq!(pcm.len(), 8);
        assert_eq!(trim_leading_silence(pcm, format, 256).len(), 4);
        assert!(parse_wav(b"RIFF\0\0\0\0WAVX").is_none());
    }

    #[test]
    fn wav_rejects_invalid_pcm_layouts() {
        let original = wav(&[0, 1, -1, 10]);
        // Format tag, channels, sample rate, byte rate, frame size, bit depth.
        for (offset, replacement) in [
            (20, &[3, 0][..]),
            (22, &[0, 0][..]),
            (24, &[255, 255, 255, 255][..]),
            (28, &[0, 0, 0, 0][..]),
            (32, &[0, 0][..]),
            (34, &[15, 0][..]),
            (16, &[2, 0, 0, 0][..]),
        ] {
            let mut bytes = original.clone();
            if let Some(target) = bytes.get_mut(offset..offset + replacement.len()) {
                target.copy_from_slice(replacement);
            }
            assert!(parse_wav(&bytes).is_none(), "invalid field at {offset}");
        }
        let mut partial = original.clone();
        partial.pop();
        assert!(parse_wav(&partial).is_none());
        for len in 0..original.len() {
            let _ = parse_wav(original.get(..len).unwrap_or_default());
        }
    }

    #[test]
    fn utterances_split_by_line_and_long_sentences() {
        assert_eq!(
            speech_chunks("Title is\nSR Editor Fixture"),
            ["Title is", "SR Editor Fixture"]
        );
        assert_eq!(speech_chunks("left paren"), ["left paren"]);
        assert!(speech_chunks(" \n\n ").is_empty());
        let sentence = "The library will stay open late on weekdays from April onward. ";
        let long = sentence.repeat(6);
        let chunks = speech_chunks(&long);
        assert!(chunks.len() >= 3, "{chunks:?}");
        assert!(chunks
            .iter()
            .all(|c| c.chars().count() <= MAX_CHUNK_CHARS * 2));
        assert_eq!(chunks.concat(), long.trim_end());
        // A long run without sentence ends still breaks, at a space.
        let words = "word ".repeat(100);
        assert!(speech_chunks(&words).len() >= 3);
        let token = "界".repeat(MAX_CHUNK_CHARS * 10);
        let chunks = speech_chunks(&token);
        assert!(chunks
            .iter()
            .all(|c| c.chars().count() <= MAX_CHUNK_CHARS * 2));
        assert_eq!(chunks.concat(), token);
    }

    #[test]
    fn rates_map_onto_onecore_speeds() {
        assert!((speaking_rate(0) - 1.0).abs() < f64::EPSILON);
        assert!((speaking_rate(10) - 3.0).abs() < 1e-9);
        assert!((speaking_rate(-10) - 0.5).abs() < 1e-9);
        assert!((speaking_rate(99) - 3.0).abs() < 1e-9);
    }

    #[test]
    fn pitch_changes_map_onto_onecore_pitch() {
        assert!((audio_pitch(0) - 1.0).abs() < f64::EPSILON);
        assert!((audio_pitch(4) - 1.4).abs() < 1e-9);
        assert!((audio_pitch(-10)).abs() < 1e-9);
        assert!((audio_pitch(20) - 2.0).abs() < 1e-9);
    }
}
