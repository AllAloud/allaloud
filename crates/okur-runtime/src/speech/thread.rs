//! Speech on a thread of its own. The engine stops and starts speech while it handles a key,
//! inside the low-level keyboard hook, and a synthesizer can take long to stop: SAPI's purge
//! took 750 ms on old-pc (2026-10-18). That held the hook past Windows' limit, and the key went
//! on to the application (Space on an edit toggled the check box that had the focus). Here the
//! engine's speech calls are queued, in order, to a thread that talks to the synthesizer. The
//! speech log is still written when a call is made, so key-to-speech timings keep their meaning.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, sync_channel, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use okur_core::speech::SpeechOutput;

use super::{SpeechLog, SpeechLogKind, TtsManager};

enum Request {
    Speak(String, bool),
    /// One of Okur's own messages, in the Tutor and Message voice.
    Message(String, bool),
    /// Text with every symbol named: a selection, a word read on its own.
    Symbols(String, bool),
    Character(String, bool),
    /// Typing echo: a character, or a word, in the keyboard's voice.
    Echo(String),
    /// The cursor whose voice reads from now on.
    Cursor(okur_core::settings::VoiceContext),
    /// A character spelled phonetically (Say Character twice).
    Phonetic(String, bool),
    /// A text spelled (Say Word or Say Line twice).
    Spelled(String, bool),
    /// A part of a Say All, whose mark goes back to the engine as the synthesizer starts it.
    Marked(String, u64, bool),
    Stop,
    /// Host-only final native completion check; never a keyboard command.
    VerifyDrain(std::sync::mpsc::Sender<bool>),
    Configure(Box<okur_core::settings::VoiceSettings>),
    Preview(Box<okur_core::settings::VoiceSettings>, String),
    /// The speech dictionary's rules from now on.
    Dictionary(std::sync::Arc<[okur_core::dictionary::DictionaryEntry]>),
}

/// How many utterances the Speech History keeps (JAWS's help gives 50 and 500 [S3, H14]).
const HISTORY: usize = 50;

/// The most of one utterance the Speech History keeps, in bytes: Say Clipboard speaks the
/// whole clipboard, and fifty of them were kept whole (performance review 2026-10-23, T20).
const HISTORY_ENTRY: usize = 32 * 1024;

/// How often the synthesizer is asked how far a Say All has got.
const MARK_POLL: Duration = Duration::from_millis(20);
/// Polls without progress, and without speech, after which a Say All is taken to be over.
const IDLE_POLLS: u32 = 25;

/// Where a Say All part's mark goes once the synthesizer has started it.
pub type MarkReport = Box<dyn Fn(u64) + Send>;

/// The longest part of a text given to the synthesizer at once, in bytes.
const PART: usize = 2000;

/// `text` in parts of whole lines of about [`PART`] bytes (a longer line is a part of its own):
/// Say All from the top of a page was one utterance of 430 KB, pronounced whole (24 ms
/// optimized, 565 ms in a debug build) before the first word (responsiveness review,
/// 2026-10-19).
fn parts(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let mut end = 0;
        for (i, _) in rest.match_indices('\n') {
            if i > PART && end > 0 {
                break;
            }
            end = i + 1;
        }
        if end == 0 || rest.len() <= PART {
            end = rest.len();
        }
        let (part, after) = rest.split_at(end);
        rest = after;
        Some(part)
    })
}

/// How long a stop waits for the speech that follows it: a key stops speech, then its command
/// speaks with an interruption, which stops speech too. Taken together, the synthesizer
/// purges once (SAPI's purge took 750 ms on old-pc).
const STOP_GRACE: std::time::Duration = std::time::Duration::from_millis(3);

impl Request {
    /// Whether the request cuts off all speech before it.
    /// Whether the request says something (muted speech leaves it out).
    fn speaks(&self) -> bool {
        !matches!(
            self,
            Request::Stop
                | Request::VerifyDrain(_)
                | Request::Configure(_)
                | Request::Dictionary(_)
                | Request::Cursor(_)
        )
    }

    fn interrupts(&self) -> bool {
        match self {
            Request::Stop | Request::Echo(_) | Request::Preview(..) => true,
            Request::Speak(_, interrupt)
            | Request::Message(_, interrupt)
            | Request::Symbols(_, interrupt)
            | Request::Character(_, interrupt)
            | Request::Phonetic(_, interrupt)
            | Request::Spelled(_, interrupt)
            | Request::Marked(_, _, interrupt) => *interrupt,
            Request::VerifyDrain(_)
            | Request::Configure(_)
            | Request::Dictionary(_)
            | Request::Cursor(_) => false,
        }
    }

    /// `first` and every request queued behind it; a stop alone waits briefly for the speech
    /// that usually follows it.
    fn batch(first: Request, queue: &std::sync::mpsc::Receiver<Request>) -> Vec<Request> {
        let mut batch = vec![first];
        const MAX_BATCH: usize = 512;
        batch.extend(queue.try_iter().take(MAX_BATCH - 1));
        if batch.len() < MAX_BATCH && matches!(batch.last(), Some(Request::Stop)) {
            if let Ok(next) = queue.recv_timeout(STOP_GRACE) {
                batch.push(next);
                batch.extend(queue.try_iter().take(MAX_BATCH.saturating_sub(batch.len())));
            }
        }
        batch
    }

    /// The requests of `batch` worth carrying out: from the last one that cuts off speech on
    /// (what came before it would be cut off at once), with the voice changes before it, in
    /// order. A held arrow key queued speech faster than SAPI could stop it, and the speech
    /// lagged further and further behind the keys (responsiveness review, 2026-10-19).
    fn superseding(batch: Vec<Request>) -> impl Iterator<Item = Request> {
        let cut = batch.iter().rposition(Request::interrupts).unwrap_or(0);
        batch
            .into_iter()
            .enumerate()
            .filter(move |(i, request)| {
                *i >= cut
                    || matches!(
                        request,
                        Request::VerifyDrain(_)
                            | Request::Configure(_)
                            | Request::Dictionary(_)
                            | Request::Cursor(_)
                    )
            })
            .map(|(_, request)| request)
    }
}

/// How long after a key's name the speech that would cut it off follows it instead: the
/// key's own speech comes within it (Home's character after a read of the field).
const KEY_LABEL_HOLD: Duration = Duration::from_millis(400);

/// A key's name said by typing echo, and what comes after it: JAWS says "Home", then "I"
/// [obs, 1146/s13], so the first speech that would cut the name off within
/// [`KEY_LABEL_HOLD`] follows it instead. Another key's echo, or a stop, ends the wait.
#[derive(Debug, Default)]
struct KeyLabelHold {
    said_at: Option<std::time::Instant>,
}

impl KeyLabelHold {
    /// A key's name is being said, at `now`.
    fn label(&mut self, now: std::time::Instant) {
        self.said_at = Some(now);
    }

    /// `request` as it is to be sent at `now`.
    fn pass(&mut self, request: Request, now: std::time::Instant) -> Request {
        if matches!(
            request,
            Request::Stop | Request::Echo(_) | Request::Preview(..)
        ) {
            self.said_at = None;
            return request;
        }
        let held = self
            .said_at
            .is_some_and(|at| now.saturating_duration_since(at) < KEY_LABEL_HOLD);
        if held && request.interrupts() {
            self.said_at = None;
            return request.queued();
        }
        request
    }
}

impl Request {
    /// The request without its interruption: it follows what is being said.
    fn queued(self) -> Self {
        match self {
            Request::Speak(text, _) => Request::Speak(text, false),
            Request::Message(text, _) => Request::Message(text, false),
            Request::Symbols(text, _) => Request::Symbols(text, false),
            Request::Character(text, _) => Request::Character(text, false),
            Request::Phonetic(text, _) => Request::Phonetic(text, false),
            Request::Spelled(text, _) => Request::Spelled(text, false),
            Request::Marked(text, mark, _) => Request::Marked(text, mark, false),
            other => other,
        }
    }
}

// This is a fault deadline for native work, not for the duration of audio.
const SPEECH_WORK_DEADLINE: Duration = Duration::from_secs(15);

struct NativeWork<'a>(&'a Mutex<Option<Instant>>);
impl<'a> NativeWork<'a> {
    fn begin(state: &'a Mutex<Option<Instant>>) -> Self {
        if let Ok(mut since) = state.lock() {
            *since = Some(Instant::now());
        }
        Self(state)
    }
}
impl Drop for NativeWork<'_> {
    fn drop(&mut self) {
        if let Ok(mut since) = self.0.lock() {
            *since = None;
        }
    }
}

fn speech_healthy(healthy: &AtomicBool, busy_since: &Mutex<Option<Instant>>) -> bool {
    if busy_since
        .try_lock()
        .is_ok_and(|since| since.is_some_and(|at| at.elapsed() >= SPEECH_WORK_DEADLINE))
        && healthy.swap(false, Ordering::AcqRel)
    {
        tracing::error!("speech native work exceeded deadline; releasing keyboard");
    }
    healthy.load(Ordering::Acquire)
}

type CatalogKind = okur_core::settings::Synthesizer;
type CatalogVoice = okur_core::speech::InstalledVoice;
// None represents a pending query; completed empty results are not retried
// on every idle tick. Only four provider kinds exist.
type CatalogCache = Arc<Mutex<Vec<(CatalogKind, Option<Vec<CatalogVoice>>)>>>;
fn catalog_worker(
    factory: Arc<dyn crate::SynthesizerFactory>,
    requests: std::sync::mpsc::Receiver<CatalogKind>,
    cache: CatalogCache,
) {
    while let Ok(kind) = requests.recv() {
        let voices =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| factory.voice_catalog(kind)))
                .ok()
                .flatten()
                .unwrap_or_default()
                .into_iter()
                .take(4096)
                .map(|v| CatalogVoice {
                    id: v.id,
                    name: v.name,
                })
                .collect();
        if let Ok(mut known) = cache.lock() {
            if let Some(entry) = known.iter_mut().find(|(k, _)| *k == kind) {
                entry.1 = Some(voices);
            }
        }
    }
}

/// A [`TtsManager`] driven from its own thread.
pub struct SpeechThread {
    requests: Arc<SyncSender<Request>>,
    healthy: Arc<AtomicBool>,
    busy_since: Arc<Mutex<Option<Instant>>>,
    playing: Arc<AtomicBool>,
    startup_name: String,
    tts: Arc<Mutex<TtsManager>>,
    /// Requests sent and not yet carried out: speech asked for is speech going on.
    pending: Arc<AtomicUsize>,
    /// Requests sent that cut off speech: a long text being handed over in parts stops at the
    /// next part when one comes.
    interruptions: Arc<AtomicU64>,
    log: Option<SpeechLog>,
    /// The synthesizer's voices, read when it starts: the settings dialog asks for them in
    /// the keyboard hook, and reading them there waited behind the synthesizer (a SAPI purge)
    /// and then enumerated SAPI's voices (responsiveness review, 2026-10-19).
    voices: Arc<Mutex<Vec<String>>>,
    catalog_enabled: Arc<AtomicBool>,
    catalog_requests: SyncSender<CatalogKind>,
    catalogs: CatalogCache,
    /// Where a Say All part's mark goes as the synthesizer starts it.
    report_to: Arc<Mutex<Option<MarkReport>>>,
    /// Speech muted (Insert+Space, S): nothing is sent or logged.
    /// Speech On Demand between its commands: kept, not spoken.
    unspoken: bool,
    // Explicit compatibility lane in a shared native-output host.
    // The selected OutputPort owner, not this silent legacy worker, owns
    // voice configuration and preview. Ordinary speech remains unchanged.
    shared_output_compatibility: bool,
    /// What was said lately, for the Speech History viewer.
    recent: std::collections::VecDeque<String>,
    /// A key's name just said, which the speech after it follows.
    key_label: Mutex<KeyLabelHold>,
}

impl SpeechThread {
    /// Starts the speech thread, with the synthesizers `build` makes there, and waits until it
    /// has: a synthesizer is made on the thread that calls it, as its restarts and its
    /// changes are. The speech `log` stays with the caller.
    pub fn start(
        log: Option<SpeechLog>,
        build: impl FnOnce() -> TtsManager + Send + 'static,
    ) -> Self {
        Self::start_with_timeout(log, build, Duration::from_secs(15))
    }

    pub(crate) fn start_shared_compatibility() -> Self {
        let mut thread = Self::start(None, TtsManager::silent);
        thread.shared_output_compatibility = true;
        thread
    }

    fn start_with_timeout(
        log: Option<SpeechLog>,
        build: impl FnOnce() -> TtsManager + Send + 'static,
        timeout: Duration,
    ) -> Self {
        let voices = Arc::new(Mutex::new(Vec::new()));
        let catalog_enabled = Arc::new(AtomicBool::new(false));
        let worker_catalog_enabled = catalog_enabled.clone();
        let (catalog_requests, catalog_rx) = sync_channel::<CatalogKind>(4);
        let catalogs: CatalogCache = Arc::new(Mutex::new(Vec::new()));
        let worker_catalogs = catalogs.clone();
        // Silent until the thread has made its synthesizer.
        let tts = Arc::new(Mutex::new(TtsManager::silent()));
        let (made_tx, made_rx) = channel::<Option<String>>();
        let healthy = Arc::new(AtomicBool::new(true));
        let worker_health = healthy.clone();
        let busy_since = Arc::new(Mutex::new(None));
        let worker_busy = busy_since.clone();
        let playing = Arc::new(AtomicBool::new(false));
        let worker_playing = playing.clone();
        let pending = Arc::new(AtomicUsize::new(0));
        let interruptions = Arc::new(AtomicU64::new(0));
        let worker_interruptions = Arc::clone(&interruptions);
        let (requests, received) = sync_channel::<Request>(512);
        let (worker_tts, worker_pending) = (Arc::clone(&tts), Arc::clone(&pending));
        let worker_voices = Arc::clone(&voices);
        let report_to: Arc<Mutex<Option<MarkReport>>> = Arc::new(Mutex::new(None));
        let worker_report = Arc::clone(&report_to);
        let started = std::thread::Builder::new()
            .name("okur-speech".to_owned())
            .spawn(move || {
                // Any exit, including an unwind while polling native marks, is observable.
                struct HealthGuard(Arc<AtomicBool>);
                impl Drop for HealthGuard {
                    fn drop(&mut self) {
                        self.0.store(false, Ordering::Release);
                    }
                }
                let _health_guard = HealthGuard(worker_health.clone());
                let name = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(build)) {
                    Ok(made) => {
                        let name = made.engine_name().to_owned();
                        if made.synthesizers.supports_voice_catalog() {
                            let factory = made.synthesizers.clone();
                            if std::thread::Builder::new()
                                .name("okur-voice-catalog".into())
                                .spawn(move || catalog_worker(factory, catalog_rx, worker_catalogs))
                                .is_ok()
                            {
                                worker_catalog_enabled.store(true, Ordering::Release);
                            }
                        }
                        if let Ok(mut known) = worker_voices.lock() {
                            *known = SpeechOutput::voices(&made);
                        }
                        if let Ok(mut tts) = worker_tts.lock() {
                            *tts = made;
                        }
                        Some(name)
                    }
                    Err(_) => {
                        tracing::error!("the synthesizer's start panicked: no speech");
                        None
                    }
                };
                if made_tx.send(name).is_err() || !worker_health.load(Ordering::Acquire) {
                    return;
                }
                // Say All parts whose start the synthesizer reports are out, and the polls
                // since it last made progress.
                let mut following = false;
                let mut idle = 0;
                while worker_health.load(Ordering::Acquire) {
                    let next = if following || worker_playing.load(Ordering::Acquire) {
                        match received.recv_timeout(MARK_POLL) {
                            Ok(request) => Some(request),
                            Err(RecvTimeoutError::Timeout) => None,
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    } else {
                        // Even a silent nested worker can die after startup
                        // or while applying settings. Poll its local health,
                        // never a native call, while no speech is requested.
                        match received.recv_timeout(Duration::from_millis(250)) {
                            Ok(request) => Some(request),
                            Err(RecvTimeoutError::Timeout) => None,
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    };
                    if let Some(first) = next {
                        let _native_work = NativeWork::begin(&worker_busy);
                        // A provider panic or exhausted recovery faults the session.
                        // Continuing with a poisoned provider could leave keys intercepted
                        // but no speech.
                        let batch = Request::batch(first, &received);
                        let count = batch.len();
                        let spoke = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            carry_out(
                                batch,
                                &worker_interruptions,
                                &worker_tts,
                                &worker_voices,
                                &worker_report,
                                &mut following,
                            )
                        }));
                        // Counted out whatever happened in it: a batch that panicked left Okur
                        // speaking forever, its live regions and its exit waiting on it
                        // (performance review 2026-10-25, finding 5).
                        if !matches!(spoke, Ok(true)) {
                            worker_health.store(false, Ordering::Release);
                            worker_interruptions.fetch_add(1, Ordering::SeqCst);
                            worker_pending.fetch_sub(count, Ordering::SeqCst);
                            tracing::error!(
                                "speech work or recovery failed; reader must release keyboard"
                            );
                            break;
                        }
                        let speaking = worker_tts.lock().is_ok_and(|tts| tts.is_speaking());
                        worker_playing.store(speaking, Ordering::Release);
                        worker_pending.fetch_sub(count, Ordering::SeqCst);
                        idle = 0;
                    }
                    {
                        let _native_work = NativeWork::begin(&worker_busy);
                        if !poll_provider(&worker_tts, &worker_voices, &mut following) {
                            worker_health.store(false, Ordering::Release);
                            worker_interruptions.fetch_add(1, Ordering::SeqCst);
                            worker_playing.store(false, Ordering::Release);
                            break;
                        }
                    }
                    if following || worker_playing.load(Ordering::Acquire) {
                        let _native_work = NativeWork::begin(&worker_busy);
                        let Ok(mut tts) = worker_tts.lock() else {
                            continue;
                        };
                        let reached = if following {
                            tts.engine.reached()
                        } else {
                            None
                        };
                        let speaking = tts.is_speaking();
                        worker_playing.store(speaking, Ordering::Release);
                        if following {
                            match reached {
                                Some(mark) => {
                                    idle = 0;
                                    report(&worker_report, mark);
                                }
                                None if speaking => idle = 0,
                                None => {
                                    idle += 1;
                                    following = idle < IDLE_POLLS;
                                }
                            }
                        }
                    }
                }
            });
        let startup_name = match started {
            Ok(_) => match made_rx.recv_timeout(timeout) {
                Ok(Some(name)) => name,
                _ => {
                    tracing::error!("speech initialization failed or timed out");
                    healthy.store(false, Ordering::Release);
                    "No Speech".to_owned()
                }
            },
            Err(e) => {
                tracing::error!(error = %e, "the speech thread did not start: no speech");
                healthy.store(false, Ordering::Release);
                "No Speech".to_owned()
            }
        };
        Self {
            requests: Arc::new(requests),
            healthy,
            busy_since,
            playing,
            startup_name,
            tts,
            pending,
            interruptions,
            log,
            voices,
            catalog_enabled,
            catalog_requests,
            catalogs,
            report_to,
            unspoken: false,
            shared_output_compatibility: false,
            recent: std::collections::VecDeque::new(),
            key_label: Mutex::new(KeyLabelHold::default()),
        }
    }

    /// Sends each Say All part's mark to `report` once the synthesizer has started the part.
    /// Until this is called the engine hands a Say All over whole.
    pub fn report_marks(&self, report: MarkReport) {
        if let Ok(mut to) = self.report_to.lock() {
            *to = Some(report);
        }
    }

    /// The name of the synthesizer speaking.
    pub fn engine_name(&self) -> String {
        self.tts
            .try_lock()
            .map(|tts| tts.engine_name().to_owned())
            .unwrap_or_else(|_| self.startup_name.clone())
    }

    /// Whether startup completed and a live worker still accepts requests.
    pub fn is_healthy(&self) -> bool {
        speech_healthy(&self.healthy, &self.busy_since)
    }

    /// What tells when speech has ended, kept by the host once the engine owns the thread.
    pub fn idle(&self) -> SpeechIdle {
        SpeechIdle {
            requests: Arc::downgrade(&self.requests),
            healthy: self.healthy.clone(),
            busy_since: self.busy_since.clone(),
            playing: self.playing.clone(),
            pending: Arc::clone(&self.pending),
        }
    }
}

/// Whether the speech thread has said everything it was asked to: Okur's last words as it
/// exits are heard before it goes.
#[derive(Clone)]
pub struct SpeechIdle {
    requests: std::sync::Weak<SyncSender<Request>>,
    healthy: Arc<AtomicBool>,
    busy_since: Arc<Mutex<Option<Instant>>>,
    playing: Arc<AtomicBool>,
    pending: Arc<AtomicUsize>,
}

impl SpeechIdle {
    pub fn is_healthy(&self) -> bool {
        speech_healthy(&self.healthy, &self.busy_since)
    }

    /// Ask the existing native speech owner, on its own thread, for a final
    /// completion observation. Only the retired portable host calls this,
    /// after ordinary queue settlement; this does not certify owner teardown.
    pub(crate) fn verify_native_drain(&self, limit: Duration) -> bool {
        if !self.is_healthy()
            || self.pending.load(Ordering::SeqCst) != 0
            || self.playing.load(Ordering::Acquire)
        {
            return false;
        }
        let Some(requests) = self.requests.upgrade() else {
            return false;
        };
        let (tx, rx) = channel();
        self.pending.fetch_add(1, Ordering::SeqCst);
        if requests.try_send(Request::VerifyDrain(tx)).is_err() {
            self.pending.fetch_sub(1, Ordering::SeqCst);
            return false;
        }
        let deadline = Instant::now() + limit;
        if !rx.recv_timeout(limit).unwrap_or(false) {
            return false;
        }
        self.wait(deadline.saturating_duration_since(Instant::now()))
    }

    /// Waits until nothing is queued and the synthesizer is silent, at most `limit`: true
    /// when it was.
    pub fn wait(&self, limit: Duration) -> bool {
        let until = std::time::Instant::now() + limit;
        loop {
            if !self.is_healthy() {
                return false;
            }
            let silent =
                self.pending.load(Ordering::SeqCst) == 0 && !self.playing.load(Ordering::Acquire);
            if silent {
                return true;
            }
            if std::time::Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Inspect nested provider health on the speech thread, including while idle.
fn poll_provider(
    worker_tts: &Mutex<TtsManager>,
    worker_voices: &Mutex<Vec<String>>,
    following: &mut bool,
) -> bool {
    let Ok(mut tts) = worker_tts.lock() else {
        return false;
    };
    if tts.portable_profile_failed || tts.poll_preview().is_err() {
        return false;
    }
    if tts.engine.worker_healthy() {
        return true;
    }
    *following = false;
    if !tts.restart() {
        return false;
    }
    if let Ok(mut known) = worker_voices.lock() {
        *known = SpeechOutput::voices(&*tts);
    }
    true
}

/// Carries out `batch` on the synthesizer, but for what an interruption in it supersedes.
/// `following`: Say All parts whose start the synthesizer reports are out.
/// `interruptions` counts the requests sent that cut off speech: one sent after the batch
/// was taken stops a long text between its parts.
fn carry_out(
    batch: Vec<Request>,
    interruptions: &AtomicU64,
    worker_tts: &Mutex<TtsManager>,
    worker_voices: &Mutex<Vec<String>>,
    worker_report: &Mutex<Option<MarkReport>>,
    following: &mut bool,
) -> bool {
    // A final host barrier followed by later requests cannot certify drain.
    if batch
        .iter()
        .position(|request| matches!(request, Request::VerifyDrain(_)))
        .is_some_and(|at| at + 1 != batch.len())
    {
        return false;
    }
    let generation = interruptions.load(Ordering::SeqCst);
    for request in Request::superseding(batch) {
        let Ok(mut guard) = worker_tts.lock() else {
            continue;
        };
        let tts = &mut *guard;
        if tts.portable_profile_failed {
            return false;
        }
        if (request.speaks() || matches!(request, Request::Stop | Request::Configure(_)))
            && tts.cancel_preview().is_err()
        {
            return false;
        }
        // Speech that interrupts ends the Say All before it.
        if request.interrupts() {
            *following = false;
        }
        // Typing echo in the keyboard's voice, all else in the cursor's.
        if request.speaks() && !matches!(request, Request::Preview(..)) {
            let context = match request {
                Request::Echo(_) => okur_core::settings::VoiceContext::Keyboard,
                Request::Message(..) => okur_core::settings::VoiceContext::Message,
                _ => tts.cursor,
            };
            tts.use_context(context);
            if tts.portable_profile_failed {
                return false;
            }
        }
        let indicate_caps = tts.indicate_caps;
        let pitch = tts.pitch;
        // A capital's raise on the context's pitch.
        let raised = |text: &str| {
            pitch
                .saturating_add(okur_core::pronounce::character_pitch(text, indicate_caps))
                .clamp(-10, 10)
        };
        let speaks = request.speaks() && !matches!(request, Request::Preview(..));
        match request {
            Request::Preview(voice, text) => {
                if let Err(error) = tts.start_preview(&voice, &text) {
                    tracing::warn!(%error, "voice preview failed");
                    logged(
                        &mut tts.failed_in_a_row,
                        tts.engine.speak("Voice preview unavailable.", true),
                        "preview fallback",
                    );
                }
            }
            Request::Marked(text, mark, interrupt) => {
                let spoken = okur_core::pronounce::spoken_in(
                    &text,
                    tts.punctuation,
                    tts.text,
                    &tts.dictionary,
                );
                // Capitalized words raised, each a part of its own behind the part's mark.
                let parts = if tts.say_all_caps {
                    okur_core::pronounce::capital_word_parts(&spoken)
                } else {
                    vec![(spoken, 0)]
                };
                for (i, (part, raise)) in parts.into_iter().enumerate() {
                    let at = pitch.saturating_add(raise).clamp(-10, 10);
                    let said = if i == 0 {
                        tts.engine.speak_marked(&part, mark, at, interrupt)
                    } else {
                        tts.engine.speak_pitched(&part, at, false)
                    };
                    logged(&mut tts.failed_in_a_row, said, "speak_marked");
                }
                tracing::debug!(
                    mark,
                    follows = tts.engine.follows_marks(),
                    "Say All part handed over"
                );
                if tts.engine.follows_marks() {
                    *following = true;
                } else {
                    report(worker_report, mark);
                }
            }
            Request::Speak(text, interrupt) | Request::Message(text, interrupt) => {
                // Long text (Say All) in parts, so that speech starts after the
                // first part's pronunciation, not the whole text's.
                for (i, part) in parts(&text).enumerate() {
                    // A stop or speech that cuts this off, sent meanwhile: the parts were all
                    // pronounced and handed over before it was read (performance review
                    // 2026-10-23, T12).
                    if i > 0 && interruptions.load(Ordering::SeqCst) != generation {
                        tracing::debug!(part = i, "long speech cut off between its parts");
                        break;
                    }
                    let spoken = okur_core::pronounce::spoken_in(
                        part,
                        tts.punctuation,
                        tts.text,
                        &tts.dictionary,
                    );
                    logged(
                        &mut tts.failed_in_a_row,
                        tts.engine
                            .speak_pitched(&spoken, pitch, interrupt && i == 0),
                        "speak_pitched",
                    );
                }
            }
            Request::Symbols(text, interrupt) => {
                let spoken =
                    okur_core::pronounce::spoken_symbols_in(&text, tts.text, &tts.dictionary);
                logged(
                    &mut tts.failed_in_a_row,
                    tts.engine.speak_pitched(&spoken, pitch, interrupt),
                    "speak_pitched",
                );
            }
            Request::Character(text, interrupt) => {
                logged(
                    &mut tts.failed_in_a_row,
                    tts.engine.speak_pitched(
                        &okur_core::pronounce::character(&text),
                        raised(&text),
                        interrupt,
                    ),
                    "speak_pitched",
                );
            }
            Request::Echo(text) => {
                logged(
                    &mut tts.failed_in_a_row,
                    tts.engine.speak_pitched(
                        &okur_core::pronounce::character(&text),
                        raised(&text),
                        true,
                    ),
                    "speak_pitched",
                );
            }
            Request::Cursor(context) => {
                tts.cursor = context;
            }
            Request::Phonetic(text, interrupt) => {
                logged(
                    &mut tts.failed_in_a_row,
                    tts.engine.speak_pitched(
                        &okur_core::pronounce::phonetic(&text),
                        raised(&text),
                        interrupt,
                    ),
                    "speak_pitched",
                );
            }
            Request::Spelled(text, interrupt) => {
                let parts = okur_core::pronounce::spelled_parts(&text, indicate_caps);
                for (i, (part, raise)) in parts.into_iter().enumerate() {
                    // A stop sent meanwhile ends the spelling between characters, as a long
                    // speech's parts: a large selection spelled was one call per character
                    // before a stop was read (performance review 2026-11-02, speech finding
                    // 10).
                    if i > 0 && interruptions.load(Ordering::SeqCst) != generation {
                        tracing::debug!(part = i, "spelling cut off");
                        break;
                    }
                    let first = interrupt && i == 0;
                    logged(
                        &mut tts.failed_in_a_row,
                        tts.engine.speak_pitched(
                            &part,
                            pitch.saturating_add(raise).clamp(-10, 10),
                            first,
                        ),
                        "speak_pitched",
                    );
                }
            }
            Request::Stop => {
                // Stopping a synthesizer is not evidence that it can speak.
                if let Err(error) = tts.engine.stop() {
                    if tts.portable_strict {
                        tracing::error!("original portable speech stop failed");
                        return false;
                    }
                    logged(&mut tts.failed_in_a_row, Err(error), "stop");
                }
            }
            Request::VerifyDrain(reply) => {
                // Queue emptiness or a failed is_speaking query is not a
                // native completion receipt. Never restart to obtain one.
                let done = tts.portable_strict
                    && tts.preview.is_none()
                    && tts.engine.worker_healthy()
                    && tts.engine.wait_until_done(750).is_ok()
                    && tts.engine.worker_healthy()
                    && !tts.engine.is_speaking();
                let _ = reply.send(done);
                if !done {
                    return false;
                }
            }
            Request::Dictionary(entries) => tts.dictionary = entries,
            Request::Configure(voice) => {
                let kind = tts.kind;
                tts.configure(&voice);
                // Another synthesizer has other voices.
                // Enumerated before the list is locked: the engine reads the list as dialogs
                // open (performance review 2026-10-25, finding 15).
                if tts.kind != kind {
                    let voices = SpeechOutput::voices(&*tts);
                    if let Ok(mut known) = worker_voices.lock() {
                        *known = voices;
                    }
                }
            }
        }
        if tts.portable_profile_failed {
            return false;
        }
        if tts.failed_in_a_row >= super::RESTART_AFTER {
            if !tts.restart() {
                return false;
            }
            let voices = SpeechOutput::voices(&*tts);
            if let Ok(mut known) = worker_voices.lock() {
                *known = voices;
            }
        } else if speaks && tts.failed_in_a_row == 0 && tts.engine.recovery_confirmed() {
            tts.recovery_attempts = 0;
        }
        if tts.kind != okur_core::settings::Synthesizer::NoSpeech
            && tts.engine_name() == "No Speech"
        {
            return false;
        }
    }
    true
}

/// Logs a synthesizer call that failed, the first time and then every hundredth, and counts it
/// in `in_a_row` (a call that worked starts the count again): each was dropped unseen, so a
/// synthesizer that died left nothing in the log and was never started anew (performance
/// review 2026-10-25, finding 13).
fn logged(in_a_row: &mut u32, result: Result<(), crate::TtsError>, call: &'static str) {
    static FAILURES: AtomicU64 = AtomicU64::new(0);
    match result {
        Ok(()) => *in_a_row = 0,
        Err(error) => {
            *in_a_row = in_a_row.saturating_add(1);
            let failures = FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
            if failures % 100 == 1 {
                tracing::warn!(call, failures, %error, "synthesizer call failed");
            }
        }
    }
}

/// Hands `mark` to the engine's side.
fn report(to: &Mutex<Option<MarkReport>>, mark: u64) {
    tracing::debug!(mark, "Say All part started");
    if let Ok(report) = to.lock() {
        if let Some(report) = report.as_ref() {
            report(mark);
        }
    }
}

impl SpeechThread {
    fn send(&self, request: Request) {
        if self.unspoken && request.speaks() {
            return;
        }
        let request = match self.key_label.lock() {
            Ok(mut hold) => hold.pass(request, std::time::Instant::now()),
            Err(_) => request,
        };
        if request.interrupts() {
            self.interruptions.fetch_add(1, Ordering::SeqCst);
        }
        if !self.is_healthy() {
            return;
        }
        self.pending.fetch_add(1, Ordering::SeqCst);
        if let Err(error) = self.requests.try_send(request) {
            self.pending.fetch_sub(1, Ordering::SeqCst);
            // A stuck synthesizer must not block the hook or accumulate speech.
            // Do not report silent success or discard control/configuration requests.
            self.interruptions.fetch_add(1, Ordering::SeqCst);
            if self.healthy.swap(false, Ordering::AcqRel) {
                tracing::error!(
                    full = matches!(error, std::sync::mpsc::TrySendError::Full(_)),
                    "speech queue unavailable; reader must release keyboard"
                );
            }
        } else {
            tracing::trace!(
                pending = self.pending.load(Ordering::Relaxed),
                "speech queue"
            );
        }
    }

    fn record(&mut self, kind: SpeechLogKind, text: &str, interrupt: bool) {
        if kind == SpeechLogKind::Speak && !text.trim().is_empty() {
            if self.recent.len() == HISTORY {
                self.recent.pop_front();
            }
            let mut kept = HISTORY_ENTRY.min(text.len());
            while !text.is_char_boundary(kept) {
                kept -= 1;
            }
            self.recent
                .push_back(text.get(..kept).unwrap_or_default().to_owned());
        }
        if let Some(log) = self.log.as_mut() {
            log.record(kind, text, interrupt);
        }
    }
}

impl SpeechOutput for SpeechThread {
    /// Typing echo: kept out of the speech log, as JAWS keeps it out of its history; a capital
    /// at a raised pitch [obs, 406/s13].
    fn speak_echo(&mut self, text: &str) {
        self.send(Request::Echo(text.to_owned()));
    }

    fn speak_key_label(&mut self, text: &str) {
        self.send(Request::Echo(text.to_owned()));
        if let Ok(mut hold) = self.key_label.lock() {
            hold.label(std::time::Instant::now());
        }
    }

    fn set_cursor_voice(&mut self, context: okur_core::settings::VoiceContext) {
        self.send(Request::Cursor(context));
    }

    /// A tutor message ending the utterance is said in the Tutor and Message voice, after the
    /// rest in the cursor's; the speech log keeps the utterance whole.
    fn speak(&mut self, text: &str, interrupt: bool) {
        self.record(SpeechLogKind::Speak, text, interrupt);
        match okur_core::speech::split_tutor_message(text) {
            Some(("", tutor)) => self.send(Request::Message(tutor.to_owned(), interrupt)),
            Some((said, tutor)) => {
                self.send(Request::Speak(said.to_owned(), interrupt));
                self.send(Request::Message(tutor.to_owned(), false));
            }
            None => self.send(Request::Speak(text.to_owned(), interrupt)),
        }
    }

    fn speak_message(&mut self, text: &str, interrupt: bool) {
        self.record(SpeechLogKind::Speak, text, interrupt);
        self.send(Request::Message(text.to_owned(), interrupt));
    }

    fn speak_marked(&mut self, text: &str, mark: u64, interrupt: bool) {
        self.record(SpeechLogKind::Speak, text, interrupt);
        self.send(Request::Marked(text.to_owned(), mark, interrupt));
    }

    fn reports_marks(&self) -> bool {
        self.report_to.lock().is_ok_and(|to| to.is_some())
    }

    /// Kept in the history and the speech log, not spoken: less speech. What was being spoken
    /// stops as it begins.
    fn set_unspoken(&mut self, unspoken: bool) {
        if unspoken && !self.unspoken {
            self.send(Request::Stop);
        }
        self.unspoken = unspoken;
    }

    fn history(&self) -> Vec<String> {
        self.recent.iter().cloned().collect()
    }

    fn clear_history(&mut self) {
        self.recent.clear();
    }

    fn speak_symbols(&mut self, text: &str, interrupt: bool) {
        self.record(SpeechLogKind::Speak, text, interrupt);
        self.send(Request::Symbols(text.to_owned(), interrupt));
    }

    /// The speech log keeps the character as JAWS's history would; the synthesizer says its
    /// name.
    fn speak_character(&mut self, text: &str, interrupt: bool) {
        self.record(SpeechLogKind::Speak, text, interrupt);
        self.send(Request::Character(text.to_owned(), interrupt));
    }

    /// The speech log keeps the character; the synthesizer says its phonetic word.
    fn speak_phonetic(&mut self, text: &str, interrupt: bool) {
        self.record(SpeechLogKind::Speak, text, interrupt);
        self.send(Request::Phonetic(text.to_owned(), interrupt));
    }

    /// The speech log keeps the spelled characters; the synthesizer says them in parts.
    fn speak_spelled(&mut self, text: &str, interrupt: bool) {
        let spelled = okur_core::pronounce::spelled(text);
        self.record(SpeechLogKind::Speak, &spelled, interrupt);
        self.send(Request::Spelled(text.to_owned(), interrupt));
    }

    /// The speech log keeps the selection as it is; the synthesizer spells it.
    fn speak_spelled_selection(&mut self, text: &str, interrupt: bool) {
        self.record(SpeechLogKind::Speak, text, interrupt);
        self.send(Request::Spelled(text.to_owned(), interrupt));
    }

    fn stop(&mut self) {
        self.record(SpeechLogKind::Stop, "", true);
        self.send(Request::Stop);
    }

    /// Queued speech counts, and so does a synthesizer busy carrying out a request.
    fn is_speaking(&self) -> bool {
        self.is_healthy()
            && (self.pending.load(Ordering::SeqCst) > 0 || self.playing.load(Ordering::Acquire))
    }

    fn voices(&self) -> Vec<String> {
        self.voices
            .lock()
            .map(|known| known.clone())
            .unwrap_or_default()
    }

    fn provider_catalog_enabled(&self) -> bool {
        self.catalog_enabled.load(Ordering::Acquire)
    }

    fn request_voice_catalog(&self, kind: CatalogKind) {
        if !self.provider_catalog_enabled() {
            return;
        }
        if let Ok(mut cache) = self.catalogs.try_lock() {
            if cache.iter().any(|(known, _)| *known == kind) {
                return;
            }
            if self.catalog_requests.try_send(kind).is_ok() {
                cache.push((kind, None));
            }
        }
    }

    fn voice_catalog(&self, kind: CatalogKind) -> Option<Vec<CatalogVoice>> {
        self.catalogs
            .try_lock()
            .ok()?
            .iter()
            .find(|(known, _)| *known == kind)?
            .1
            .clone()
    }

    fn preview_voice(
        &mut self,
        voice: &okur_core::settings::VoiceSettings,
        text: &str,
        _restore: &okur_core::settings::VoiceSettings,
    ) {
        if self.shared_output_compatibility {
            return;
        }
        self.record(SpeechLogKind::Speak, text, true);
        self.send(Request::Preview(Box::new(voice.clone()), text.to_owned()));
    }

    fn configure(&mut self, voice: &okur_core::settings::VoiceSettings) {
        if !self.shared_output_compatibility {
            self.send(Request::Configure(Box::new(voice.clone())));
        }
    }

    fn set_dictionary(&mut self, entries: &[okur_core::dictionary::DictionaryEntry]) {
        self.send(Request::Dictionary(entries.into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use okur_core::settings::Synthesizer;

    #[test]
    fn shared_compatibility_keeps_silent_worker_separate_from_selected_voice(
    ) -> Result<(), okur_core::semantic_contract::ErrorCode> {
        use okur_core::settings::{VoiceContext, VoiceSettings};
        let mut speech = SpeechThread::start_shared_compatibility();
        assert!(speech.is_healthy());
        let voice = VoiceSettings {
            synthesizer: Synthesizer::Sapi5,
            rate: 4,
            volume: 65,
            ..VoiceSettings::default()
        };
        speech.configure(&voice);
        speech.set_cursor_voice(VoiceContext::PcCursor);
        speech.preview_voice(&voice, "synthetic preview", &voice);
        speech.speak("synthetic compatibility text", false);
        speech.stop();
        assert!(speech.idle().wait(Duration::from_secs(2)));
        let manager = speech
            .tts
            .lock()
            .map_err(|_| okur_core::semantic_contract::ErrorCode::Fault)?;
        assert_eq!(manager.kind, Synthesizer::NoSpeech);
        assert_eq!(manager.engine_name(), "No Speech");
        assert!(manager.settings.is_none());
        assert!(manager.preview.is_none());
        assert_eq!(voice.synthesizer, Synthesizer::Sapi5);
        Ok(())
    }

    #[test]
    fn shared_compatibility_does_not_relax_ordinary_provider_failure() {
        use okur_core::settings::VoiceSettings;
        let mut speech = SpeechThread::start(None, TtsManager::silent);
        assert!(speech.is_healthy());
        speech.configure(&VoiceSettings {
            synthesizer: Synthesizer::Sapi5,
            ..VoiceSettings::default()
        });
        assert!(!speech.idle().wait(Duration::from_secs(2)));
        assert!(!speech.is_healthy());
    }

    /// Calls are logged as they are made and carried out on the speech thread, in order.
    #[test]
    fn provider_catalog_is_separate_from_playback() {
        struct CatalogFactory;
        impl crate::SynthesizerFactory for CatalogFactory {
            fn make(&self, _: CatalogKind) -> Result<Box<dyn crate::TtsEngine>, crate::TtsError> {
                Err(crate::TtsError::InitFailed(
                    "playback must not be created by enumeration".into(),
                ))
            }
            fn voice_catalog(&self, kind: CatalogKind) -> Option<Vec<crate::VoiceInfo>> {
                assert_eq!(kind, CatalogKind::Sapi5);
                Some(vec![crate::VoiceInfo {
                    id: "local-id".into(),
                    name: "Natural voice".into(),
                    language: None,
                }])
            }
        }
        let cache: CatalogCache = Arc::new(Mutex::new(vec![(CatalogKind::Sapi5, None)]));
        let (tx, rx) = sync_channel(1);
        assert!(tx.send(CatalogKind::Sapi5).is_ok());
        drop(tx);
        catalog_worker(Arc::new(CatalogFactory), rx, cache.clone());
        let voices = cache
            .lock()
            .ok()
            .and_then(|known| known.first().and_then(|entry| entry.1.clone()));
        assert_eq!(
            voices,
            Some(vec![CatalogVoice {
                id: "local-id".into(),
                name: "Natural voice".into()
            }])
        );
    }

    #[test]
    fn speech_is_logged_at_once_and_carried_out_in_order() {
        let path =
            std::env::temp_dir().join(format!("okur-speech-thread-{}.jsonl", std::process::id()));
        let log = SpeechLog::open(&path);
        assert!(log.is_ok(), "{:?}", log.as_ref().err());
        let manager = TtsManager::new(
            Arc::new(crate::speech::SilentSynthesizers),
            Synthesizer::NoSpeech,
        );
        assert!(manager.is_ok());
        let (Ok(log), Ok(manager)) = (log, manager) else {
            return;
        };
        let mut speech = SpeechThread::start(Some(log), move || manager);
        speech.stop();
        speech.speak("Count Button", true);
        let entries = SpeechLog::read(&path).unwrap_or_default();
        let _ = std::fs::remove_file(&path);
        let said: Vec<(SpeechLogKind, &str)> =
            entries.iter().map(|e| (e.kind, e.text.as_str())).collect();
        assert_eq!(
            said,
            [
                (SpeechLogKind::Stop, ""),
                (SpeechLogKind::Speak, "Count Button")
            ]
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while speech.pending.load(Ordering::SeqCst) > 0 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(speech.pending.load(Ordering::SeqCst), 0);
    }

    /// Of the requests queued together, those a later interruption would cut off at once are
    /// left out; voice changes are kept, in order.
    #[test]
    fn requests_an_interruption_supersedes_are_left_out() {
        let name = |request: Request| match request {
            Request::Speak(text, _) => text,
            Request::Configure(_) => "configure".to_owned(),
            Request::Stop => "stop".to_owned(),
            _ => "other".to_owned(),
        };
        let batch = vec![
            Request::Speak("Line one".into(), true),
            Request::Configure(Box::default()),
            Request::Speak("queued".into(), false),
            Request::Stop,
            Request::Speak("Line two".into(), true),
            Request::Speak("its hint".into(), false),
        ];
        let kept: Vec<String> = Request::superseding(batch).map(name).collect();
        assert_eq!(kept, ["configure", "Line two", "its hint"]);
        let calm = vec![
            Request::Speak("one".into(), false),
            Request::Speak("two".into(), false),
        ];
        let kept: Vec<String> = Request::superseding(calm).map(name).collect();
        assert_eq!(kept, ["one", "two"]);
    }

    /// Long text is given in parts of whole lines that make the text again; short text whole.
    /// A key's name is not cut off by the key's own speech: the first speech that would cut it
    /// within the hold follows it [obs, 1146/s13: "Home", then "I"]; what comes later, another
    /// key's echo or a stop, cuts as before.
    #[test]
    fn speech_after_a_keys_name_follows_it() {
        let interrupts =
            |hold: &mut KeyLabelHold, request: Request, at| hold.pass(request, at).interrupts();
        let start = std::time::Instant::now();
        let mut hold = KeyLabelHold::default();
        hold.label(start);
        let soon = start + Duration::from_millis(50);
        assert!(!interrupts(
            &mut hold,
            Request::Character("I".into(), true),
            soon
        ));
        // Once.
        assert!(interrupts(
            &mut hold,
            Request::Speak("next".into(), true),
            soon
        ));
        hold.label(start);
        let late = start + KEY_LABEL_HOLD + Duration::from_millis(1);
        assert!(interrupts(
            &mut hold,
            Request::Speak("later".into(), true),
            late
        ));
        hold.label(start);
        assert!(interrupts(&mut hold, Request::Echo("a".into()), soon));
        assert!(interrupts(
            &mut hold,
            Request::Speak("after a".into(), true),
            soon
        ));
        hold.label(start);
        assert!(interrupts(&mut hold, Request::Stop, soon));
    }

    #[test]
    fn long_text_is_spoken_in_parts_of_whole_lines() {
        let line = "A line of a page read with Say All, long enough to count.\n";
        let text = line.repeat(200);
        let split: Vec<&str> = parts(&text).collect();
        assert!(split.len() > 1);
        assert_eq!(split.concat(), text);
        assert!(split
            .iter()
            .all(|p| p.ends_with('\n') && p.len() <= PART + line.len()));
        let long_line = "x".repeat(PART * 2);
        let with_long = format!("one\n{long_line}\ntwo");
        let split: Vec<&str> = parts(&with_long).collect();
        assert_eq!(split.concat(), with_long);
        assert_eq!(
            parts("Hello, world.").collect::<Vec<_>>(),
            ["Hello, world."]
        );
    }
}

#[cfg(test)]
mod mark_tests {
    use super::*;
    use crate::{TtsEngine, TtsError, VoiceInfo};
    use okur_core::settings::Synthesizer;
    use std::collections::VecDeque;
    use std::time::Duration;

    /// A synthesizer that starts one queued part each time it is asked how far it got.
    #[derive(Default)]
    struct Following {
        queued: VecDeque<u64>,
    }

    impl TtsEngine for Following {
        fn name(&self) -> &str {
            "following"
        }
        fn speak(&mut self, _text: &str, interrupt: bool) -> Result<(), TtsError> {
            if interrupt {
                self.queued.clear();
            }
            Ok(())
        }
        fn speak_marked(
            &mut self,
            _text: &str,
            mark: u64,
            _pitch: i32,
            interrupt: bool,
        ) -> Result<(), TtsError> {
            if interrupt {
                self.queued.clear();
            }
            self.queued.push_back(mark);
            Ok(())
        }
        fn reached(&mut self) -> Option<u64> {
            self.queued.pop_front()
        }
        fn follows_marks(&self) -> bool {
            true
        }
        fn stop(&mut self) -> Result<(), TtsError> {
            self.queued.clear();
            Ok(())
        }
        fn pause(&mut self) -> Result<(), TtsError> {
            Ok(())
        }
        fn resume(&mut self) -> Result<(), TtsError> {
            Ok(())
        }
        fn set_rate(&mut self, _rate: i32) -> Result<(), TtsError> {
            Ok(())
        }
        fn get_rate(&self) -> i32 {
            0
        }
        fn set_volume(&mut self, _volume: u16) -> Result<(), TtsError> {
            Ok(())
        }
        fn get_volume(&self) -> u16 {
            100
        }
        fn is_speaking(&self) -> bool {
            !self.queued.is_empty()
        }
        fn get_voices(&self) -> Vec<VoiceInfo> {
            Vec::new()
        }
        fn set_voice(&mut self, _voice_id: &str) -> Result<(), TtsError> {
            Ok(())
        }
        fn wait_until_done(&mut self, _timeout_ms: u32) -> Result<(), TtsError> {
            Ok(())
        }
    }

    fn thread(
        engine: Option<Box<dyn TtsEngine>>,
    ) -> Option<(SpeechThread, std::sync::mpsc::Receiver<u64>)> {
        let mut manager = TtsManager::new(
            Arc::new(crate::speech::SilentSynthesizers),
            Synthesizer::NoSpeech,
        )
        .ok()?;
        if let Some(engine) = engine {
            manager.engine = engine;
        }
        let speech = SpeechThread::start(None, move || manager);
        let (tx, rx) = channel();
        speech.report_marks(Box::new(move |mark| {
            let _ = tx.send(mark);
        }));
        Some((speech, rx))
    }

    fn received(rx: &std::sync::mpsc::Receiver<u64>, count: usize) -> Vec<u64> {
        (0..count)
            .map_while(|_| rx.recv_timeout(Duration::from_secs(5)).ok())
            .collect()
    }

    /// A synthesizer that follows its parts gives each mark back as it starts the part.
    #[test]
    fn marks_come_back_as_parts_are_started() {
        let Some((mut speech, rx)) = thread(Some(Box::<Following>::default())) else {
            return;
        };
        assert!(speech.reports_marks());
        speech.speak_marked("Line 1", 7, true);
        speech.speak_marked("Line 2", 8, false);
        speech.speak_marked("Line 3", 9, false);
        assert_eq!(received(&rx, 3), [7, 8, 9]);
    }

    /// Without a synthesizer that follows its parts, a part counts as reached when it is
    /// handed over, so a Say All still reads on.
    #[test]
    fn marks_come_back_at_once_without_progress() {
        let Some((mut speech, rx)) = thread(None) else {
            return;
        };
        speech.speak_marked("Line 1", 1, true);
        speech.speak_marked("Line 2", 2, false);
        assert_eq!(received(&rx, 2), [1, 2]);
    }

    /// No mark comes back before a synthesizer reports progress at all.
    #[test]
    fn marks_are_not_reported_without_a_listener() {
        let Ok(manager) = TtsManager::new(
            Arc::new(crate::speech::SilentSynthesizers),
            Synthesizer::NoSpeech,
        ) else {
            return;
        };
        let speech = SpeechThread::start(None, move || manager);
        assert!(!speech.reports_marks());
    }

    /// A synthesizer that counts the parts handed to it; the first one also sends a stop, as
    /// a key pressed while a long text is handed over does.
    struct StoppedAfterFirst {
        parts: Arc<AtomicUsize>,
        interruptions: Arc<AtomicU64>,
    }

    impl TtsEngine for StoppedAfterFirst {
        fn name(&self) -> &str {
            "stopped after the first part"
        }
        fn speak(&mut self, _text: &str, _interrupt: bool) -> Result<(), TtsError> {
            if self.parts.fetch_add(1, Ordering::SeqCst) == 0 {
                self.interruptions.fetch_add(1, Ordering::SeqCst);
            }
            Ok(())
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
        fn set_rate(&mut self, _rate: i32) -> Result<(), TtsError> {
            Ok(())
        }
        fn get_rate(&self) -> i32 {
            0
        }
        fn set_volume(&mut self, _volume: u16) -> Result<(), TtsError> {
            Ok(())
        }
        fn get_volume(&self) -> u16 {
            100
        }
        fn is_speaking(&self) -> bool {
            false
        }
        fn get_voices(&self) -> Vec<VoiceInfo> {
            Vec::new()
        }
        fn set_voice(&mut self, _voice_id: &str) -> Result<(), TtsError> {
            Ok(())
        }
        fn wait_until_done(&mut self, _timeout_ms: u32) -> Result<(), TtsError> {
            Ok(())
        }
    }

    /// A long text is handed over in parts; a stop sent while it is handed over cuts it off
    /// at the next part (performance review 2026-10-23, T12). Without one, every part goes.
    #[test]
    fn a_stop_cuts_a_long_text_off_between_its_parts() {
        let long = "A line of a long clipboard.\n".repeat(1000);
        assert!(parts(&long).count() > 3);
        for stopped in [true, false] {
            let parts_spoken = Arc::new(AtomicUsize::new(0));
            let interruptions = Arc::new(AtomicU64::new(0));
            let Ok(mut manager) = TtsManager::new(
                Arc::new(crate::speech::SilentSynthesizers),
                Synthesizer::NoSpeech,
            ) else {
                return;
            };
            manager.engine = Box::new(StoppedAfterFirst {
                parts: Arc::clone(&parts_spoken),
                // Not stopped: the synthesizer's stop goes to a counter nobody reads.
                interruptions: if stopped {
                    Arc::clone(&interruptions)
                } else {
                    Arc::new(AtomicU64::new(0))
                },
            });
            let tts = Mutex::new(manager);
            carry_out(
                vec![Request::Speak(long.clone(), true)],
                &interruptions,
                &tts,
                &Mutex::new(Vec::new()),
                &Mutex::new(None),
                &mut false,
            );
            let spoken = parts_spoken.load(Ordering::SeqCst);
            if stopped {
                assert_eq!(spoken, 1);
            } else {
                assert_eq!(spoken, parts(&long).count());
            }
        }
    }

    /// The Speech History keeps at most [`HISTORY_ENTRY`] bytes of an utterance, cut at a
    /// character.
    #[test]
    fn the_history_keeps_a_long_utterance_cut() {
        let Some((mut speech, _rx)) = thread(None) else {
            return;
        };
        let long = "ü".repeat(HISTORY_ENTRY);
        speech.speak(&long, true);
        let kept = speech.recent.back().map(String::len).unwrap_or_default();
        assert!(kept <= HISTORY_ENTRY && kept + 2 > HISTORY_ENTRY, "{kept}");
        assert!(speech
            .recent
            .back()
            .is_some_and(|t| t.chars().all(|c| c == 'ü')));
    }
}

#[cfg(test)]
mod panic_tests {
    use super::*;
    use crate::{TtsEngine, TtsError, VoiceInfo};
    use okur_core::settings::Synthesizer;
    use std::time::{Duration, Instant};

    /// A synthesizer whose speaking fails with a panic, as a bug in its work would.
    struct Panicking;

    impl TtsEngine for Panicking {
        fn name(&self) -> &str {
            "panicking"
        }
        fn speak(&mut self, _text: &str, _interrupt: bool) -> Result<(), TtsError> {
            std::panic::resume_unwind(Box::new("a bug in the synthesizer's work"))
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
        fn set_rate(&mut self, _rate: i32) -> Result<(), TtsError> {
            Ok(())
        }
        fn get_rate(&self) -> i32 {
            0
        }
        fn set_volume(&mut self, _volume: u16) -> Result<(), TtsError> {
            Ok(())
        }
        fn get_volume(&self) -> u16 {
            100
        }
        fn is_speaking(&self) -> bool {
            false
        }
        fn get_voices(&self) -> Vec<VoiceInfo> {
            Vec::new()
        }
        fn set_voice(&mut self, _voice_id: &str) -> Result<(), TtsError> {
            Ok(())
        }
        fn wait_until_done(&mut self, _timeout_ms: u32) -> Result<(), TtsError> {
            Ok(())
        }
    }

    /// A synthesizer that fails every call.
    struct Failing;

    impl TtsEngine for Failing {
        fn name(&self) -> &str {
            "failing"
        }
        fn speak(&mut self, _text: &str, _interrupt: bool) -> Result<(), TtsError> {
            Err(TtsError::SynthesisFailed("gone".into()))
        }
        fn stop(&mut self) -> Result<(), TtsError> {
            Err(TtsError::SynthesisFailed("gone".into()))
        }
        fn pause(&mut self) -> Result<(), TtsError> {
            Ok(())
        }
        fn resume(&mut self) -> Result<(), TtsError> {
            Ok(())
        }
        fn set_rate(&mut self, _rate: i32) -> Result<(), TtsError> {
            Ok(())
        }
        fn get_rate(&self) -> i32 {
            0
        }
        fn set_volume(&mut self, _volume: u16) -> Result<(), TtsError> {
            Ok(())
        }
        fn get_volume(&self) -> u16 {
            100
        }
        fn is_speaking(&self) -> bool {
            false
        }
        fn get_voices(&self) -> Vec<VoiceInfo> {
            Vec::new()
        }
        fn set_voice(&mut self, _voice_id: &str) -> Result<(), TtsError> {
            Ok(())
        }
        fn wait_until_done(&mut self, _timeout_ms: u32) -> Result<(), TtsError> {
            Ok(())
        }
    }

    /// A synthesizer whose calls keep failing is started anew after five in a row; one that
    /// works again starts the count over (performance review 2026-10-25, finding 13).
    #[test]
    fn a_synthesizer_failing_in_a_row_is_started_anew() {
        let Ok(mut manager) = TtsManager::new(
            Arc::new(crate::speech::SilentSynthesizers),
            Synthesizer::NoSpeech,
        ) else {
            return;
        };
        manager.engine = Box::new(Failing);
        let tts = Mutex::new(manager);
        let (voices, report) = (Mutex::new(Vec::new()), Mutex::new(None));
        let speak = |n: usize| -> Vec<Request> {
            (0..n)
                .map(|_| Request::Symbols("hello".into(), false))
                .collect()
        };
        let mut following = false;
        let interruptions = AtomicU64::new(0);
        carry_out(
            speak(4),
            &interruptions,
            &tts,
            &voices,
            &report,
            &mut following,
        );
        assert!(tts
            .lock()
            .is_ok_and(|t| t.engine.name() == "failing" && t.failed_in_a_row == 4));
        carry_out(
            speak(1),
            &interruptions,
            &tts,
            &voices,
            &report,
            &mut following,
        );
        assert!(tts
            .lock()
            .is_ok_and(|t| t.engine.name() != "failing" && t.failed_in_a_row == 0));
    }

    #[test]
    fn portable_context_profile_failure_blocks_speech_and_legacy_provider_change(
    ) -> Result<(), String> {
        use okur_core::settings::{VoiceContext, VoiceSettings};
        let mut manager = TtsManager::with_engine(
            Arc::new(Unavailable),
            Box::new(Panicking),
            Synthesizer::Sapi5,
        );
        manager.portable_strict = true;
        let voice = VoiceSettings {
            synthesizer: Synthesizer::Sapi5,
            voice: Some("synthetic-voice".into()),
            ..Default::default()
        };
        manager.applied = Some(voice.clone());
        manager.settings = Some(voice.clone());
        // Text-only changes must not invoke the compatibility driver's
        // deliberately unsupported native reconfiguration method.
        let mut text = voice.clone();
        text.indicate_caps = !voice.indicate_caps;
        manager.configure(&text);
        assert!(!manager.portable_profile_failed);
        assert_eq!(manager.applied.as_ref(), Some(&text));

        let mut changed = text.clone();
        changed.contexts.get_mut(VoiceContext::Keyboard).rate = Some(2);
        manager.configure(&changed);
        assert!(!manager.portable_profile_failed);
        let tts = Mutex::new(manager);
        // Panicking::speak would panic if an unverified context could
        // dispatch speech. No compatibility driver may be selected.
        assert!(!carry_out(
            vec![Request::Echo("a".into())],
            &AtomicU64::new(0),
            &tts,
            &Mutex::new(Vec::new()),
            &Mutex::new(None),
            &mut false,
        ));
        let mut manager = tts.into_inner().map_err(|_| "fixture manager mutex")?;
        assert!(manager.portable_profile_failed);
        assert_eq!(
            manager.applied.as_ref(),
            Some(&changed.in_context(VoiceContext::PcCursor))
        );
        assert_eq!(manager.engine_name(), "panicking");

        // A separate healthy admitted manager refuses a different provider
        // before using any legacy factory or changing the applied profile.
        manager.portable_profile_failed = false;
        manager.context = VoiceContext::PcCursor;
        let different = VoiceSettings {
            synthesizer: Synthesizer::OneCore,
            ..voice.clone()
        };
        manager.configure(&different);
        assert!(manager.portable_profile_failed);
        assert_eq!(manager.kind, Synthesizer::Sapi5);
        assert_eq!(
            manager.applied.as_ref(),
            Some(&changed.in_context(VoiceContext::PcCursor))
        );
        Ok(())
    }

    #[test]
    fn portable_final_completion_uses_original_worker_and_refuses_failed_stop() {
        let mut manager = TtsManager::with_engine(
            Arc::new(Unavailable),
            Box::new(Panicking),
            Synthesizer::Sapi5,
        );
        manager.portable_strict = true;
        let mut speech = SpeechThread::start(None, move || manager);
        speech.stop();
        let idle = speech.idle();
        assert!(idle.wait(Duration::from_secs(2)));
        assert!(idle.verify_native_drain(Duration::from_secs(2)));

        let mut manager =
            TtsManager::with_engine(Arc::new(Unavailable), Box::new(Failing), Synthesizer::Sapi5);
        manager.portable_strict = true;
        let mut speech = SpeechThread::start(None, move || manager);
        speech.stop();
        let idle = speech.idle();
        assert!(!idle.wait(Duration::from_secs(2)));
        assert!(!idle.verify_native_drain(Duration::from_secs(2)));
    }

    struct Unavailable;
    impl crate::SynthesizerFactory for Unavailable {
        fn make(&self, _: Synthesizer) -> Result<Box<dyn TtsEngine>, TtsError> {
            Err(TtsError::InitFailed("fixture unavailable".into()))
        }
    }

    #[test]
    fn unrecoverable_provider_faults_instead_of_becoming_silently_healthy() {
        let tts = Mutex::new(TtsManager::with_engine(
            Arc::new(Unavailable),
            Box::new(Failing),
            Synthesizer::Auto,
        ));
        let requests = (0..5)
            .map(|_| Request::Symbols("fixture".into(), false))
            .collect();
        assert!(!carry_out(
            requests,
            &AtomicU64::new(0),
            &tts,
            &Mutex::new(Vec::new()),
            &Mutex::new(None),
            &mut false
        ));
    }

    struct DeadWorker;

    impl TtsEngine for DeadWorker {
        fn name(&self) -> &str {
            "dead worker"
        }
        fn speak(&mut self, _: &str, _: bool) -> Result<(), TtsError> {
            Ok(())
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
            Vec::new()
        }
        fn set_voice(&mut self, _: &str) -> Result<(), TtsError> {
            Ok(())
        }
        fn wait_until_done(&mut self, _: u32) -> Result<(), TtsError> {
            Ok(())
        }
        fn worker_healthy(&self) -> bool {
            false
        }
        fn recovery_confirmed(&self) -> bool {
            false
        }
    }

    #[test]
    fn dead_nested_provider_is_detected_without_another_key() {
        let speech = SpeechThread::start(None, || {
            TtsManager::with_engine(
                Arc::new(Unavailable),
                Box::new(DeadWorker),
                Synthesizer::Auto,
            )
        });
        let until = Instant::now() + Duration::from_secs(3);
        while speech.is_healthy() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!speech.is_healthy());
    }

    struct Alternative;
    impl crate::SynthesizerFactory for Alternative {
        fn make(&self, _: Synthesizer) -> Result<Box<dyn TtsEngine>, TtsError> {
            Err(TtsError::InitFailed("primary unavailable".into()))
        }
        fn recover(&self, _: &str) -> Result<Box<dyn TtsEngine>, TtsError> {
            Ok(Box::new(Panicking))
        }
    }

    #[test]
    fn failed_restart_tries_an_alternate_provider() {
        let mut tts =
            TtsManager::with_engine(Arc::new(Alternative), Box::new(Failing), Synthesizer::Auto);
        assert!(tts.restart());
        assert_eq!(tts.engine_name(), "panicking");
        assert_eq!(tts.recovery_attempts, 2);
        assert!(!tts.restart());
    }

    /// Speech whose work panicked is counted out: Okur is not left speaking forever, its
    /// live regions and its exit waiting on it (performance review 2026-10-25, finding 5).
    #[test]
    fn speech_that_panicked_is_not_speaking() {
        let Ok(mut manager) = TtsManager::new(
            Arc::new(crate::speech::SilentSynthesizers),
            Synthesizer::NoSpeech,
        ) else {
            return;
        };
        manager.engine = Box::new(Panicking);
        let mut speech = SpeechThread::start(None, move || manager);
        speech.speak("Hello", true);
        let until = Instant::now() + Duration::from_secs(5);
        while speech.is_speaking() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!speech.is_speaking());
        assert!(!speech.is_healthy());
    }

    /// The synthesizer is made on the speech thread, which calls it, and is speaking once the
    /// thread has started.
    #[test]
    fn the_synthesizer_is_made_on_the_speech_thread() {
        let made_on = Arc::new(Mutex::new(None));
        let on = Arc::clone(&made_on);
        let speech = SpeechThread::start(None, move || {
            if let Ok(mut on) = on.lock() {
                *on = std::thread::current().name().map(str::to_owned);
            }
            let mut manager = TtsManager::silent();
            manager.engine = Box::new(Panicking);
            manager
        });
        let made_on = made_on.lock().ok().and_then(|on| on.clone());
        assert_eq!(made_on.as_deref(), Some("okur-speech"));
        assert_eq!(speech.engine_name(), "panicking");
    }

    #[test]
    fn a_stalled_speech_operation_is_detected_without_the_provider_lock() {
        let speech = SpeechThread::start(None, TtsManager::silent);
        // Inject an expired work timestamp while the provider mutex is held.
        // No native function can be called by the health or idle check.
        let Ok(_provider) = speech.tts.lock() else {
            return;
        };
        if let Ok(mut since) = speech.busy_since.lock() {
            *since = Instant::now().checked_sub(SPEECH_WORK_DEADLINE + Duration::from_secs(1));
        }
        assert!(!speech.idle().is_healthy());
        assert!(!speech.is_healthy());
        assert!(!speech.idle().wait(Duration::from_secs(1)));
    }

    #[test]
    fn slow_speech_initialization_is_bounded_and_unhealthy() {
        let (release, blocked) = channel::<()>();
        let speech = SpeechThread::start_with_timeout(
            None,
            move || {
                let _ = blocked.recv();
                TtsManager::silent()
            },
            Duration::from_millis(20),
        );
        assert!(!speech.is_healthy());
        assert!(!speech.idle().wait(Duration::from_secs(1)));
        let _ = release.send(());
    }

    /// A synthesizer whose start panics leaves speech silent, its thread still taking
    /// requests, and Okur running.
    #[test]
    fn a_synthesizer_whose_start_panicked_leaves_speech_silent() {
        let mut speech = SpeechThread::start(None, || {
            std::panic::resume_unwind(Box::new("a bug in the synthesizer's start"))
        });
        assert_eq!(speech.engine_name(), "No Speech");
        assert!(!speech.is_healthy());
        speech.speak("Hello", true);
        let until = Instant::now() + Duration::from_secs(5);
        while speech.is_speaking() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!speech.is_speaking());
    }
}

#[cfg(test)]
mod context_tests {
    use super::*;
    use crate::{TtsEngine, TtsError, VoiceInfo};
    use okur_core::settings::{Synthesizer, VoiceContext, VoiceSettings};

    /// A synthesizer that keeps the rates it was set to.
    struct Rates(std::sync::Arc<Mutex<Vec<i32>>>);

    impl TtsEngine for Rates {
        fn name(&self) -> &str {
            "rates"
        }
        fn speak(&mut self, _text: &str, _interrupt: bool) -> Result<(), TtsError> {
            Ok(())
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
        fn set_rate(&mut self, rate: i32) -> Result<(), TtsError> {
            if let Ok(mut rates) = self.0.lock() {
                rates.push(rate);
            }
            Ok(())
        }
        fn get_rate(&self) -> i32 {
            0
        }
        fn set_volume(&mut self, _volume: u16) -> Result<(), TtsError> {
            Ok(())
        }
        fn get_volume(&self) -> u16 {
            100
        }
        fn is_speaking(&self) -> bool {
            false
        }
        fn get_voices(&self) -> Vec<VoiceInfo> {
            Vec::new()
        }
        fn set_voice(&mut self, _voice_id: &str) -> Result<(), TtsError> {
            Ok(())
        }
        fn wait_until_done(&mut self, _timeout_ms: u32) -> Result<(), TtsError> {
            Ok(())
        }
    }

    /// What a synthesizer was asked: its voices listed, and the voices set.
    #[derive(Default)]
    struct Asked {
        listed: usize,
        set: Vec<String>,
    }

    /// A synthesizer with two voices that tells the one it started with.
    struct Voices(std::sync::Arc<Mutex<Asked>>);

    impl TtsEngine for Voices {
        fn name(&self) -> &str {
            "voices"
        }
        fn default_voice(&self) -> Option<String> {
            Some("zira-id".into())
        }
        fn speak(&mut self, _text: &str, _interrupt: bool) -> Result<(), TtsError> {
            Ok(())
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
        fn set_rate(&mut self, _rate: i32) -> Result<(), TtsError> {
            Ok(())
        }
        fn get_rate(&self) -> i32 {
            0
        }
        fn set_volume(&mut self, _volume: u16) -> Result<(), TtsError> {
            Ok(())
        }
        fn get_volume(&self) -> u16 {
            100
        }
        fn is_speaking(&self) -> bool {
            false
        }
        fn get_voices(&self) -> Vec<VoiceInfo> {
            if let Ok(mut asked) = self.0.lock() {
                asked.listed += 1;
            }
            ["zira", "david"]
                .iter()
                .map(|name| VoiceInfo {
                    id: format!("{name}-id"),
                    name: (*name).into(),
                    language: None,
                })
                .collect()
        }
        fn set_voice(&mut self, voice_id: &str) -> Result<(), TtsError> {
            if let Ok(mut asked) = self.0.lock() {
                asked.set.push(voice_id.into());
            }
            Ok(())
        }
        fn wait_until_done(&mut self, _timeout_ms: u32) -> Result<(), TtsError> {
            Ok(())
        }
    }

    struct PreviewFactory(std::sync::Arc<Mutex<Asked>>);
    impl crate::SynthesizerFactory for PreviewFactory {
        fn make(&self, _: Synthesizer) -> Result<Box<dyn TtsEngine>, TtsError> {
            Ok(Box::new(Voices(self.0.clone())))
        }
    }

    #[test]
    fn preview_selects_separate_engine_and_keeps_saved_provider() {
        let asked = Arc::new(Mutex::new(Asked::default()));
        let original = Arc::new(Mutex::new(Asked::default()));
        let mut manager = TtsManager::with_engine(
            Arc::new(PreviewFactory(asked.clone())),
            Box::new(Voices(original.clone())),
            Synthesizer::OneCore,
        );
        let saved = VoiceSettings {
            synthesizer: Synthesizer::OneCore,
            ..Default::default()
        };
        SpeechOutput::configure(&mut manager, &saved);
        let draft = VoiceSettings {
            synthesizer: Synthesizer::Sapi5,
            voice: Some("david-id".into()),
            ..Default::default()
        };
        assert!(manager.start_preview(&draft, "A synthetic sample").is_ok());
        assert!(manager.preview.is_some());
        assert_eq!(manager.kind, Synthesizer::OneCore);
        assert_eq!(manager.settings.as_ref(), Some(&saved));
        assert_eq!(
            asked.lock().ok().map(|a| a.set.clone()),
            Some(vec!["david-id".into()])
        );
        assert!(original.lock().is_ok_and(|a| a.set.is_empty()));
        assert!(manager.cancel_preview().is_ok());
        assert!(manager.preview.is_none());
        let missing = VoiceSettings {
            voice: Some("missing".into()),
            ..draft
        };
        assert!(manager
            .start_preview(&missing, "Not the wrong voice")
            .is_err());
        assert!(manager.preview.is_none());
        assert_eq!(manager.settings.as_ref(), Some(&saved));
    }

    /// A voice of the keyboard's own, the cursor's the synthesizer's default: each switch sets
    /// the voice again, the synthesizer kept and its voices listed once. It started anew at
    /// each switch back to the default (performance review 2026-10-25, finding 3).
    #[test]
    fn a_context_back_to_the_default_voice_keeps_the_synthesizer() {
        let asked = std::sync::Arc::new(Mutex::new(Asked::default()));
        let Ok(mut manager) = TtsManager::new(
            Arc::new(crate::speech::SilentSynthesizers),
            Synthesizer::NoSpeech,
        ) else {
            return;
        };
        manager.engine = Box::new(Voices(asked.clone()));
        let mut voice = VoiceSettings {
            synthesizer: Synthesizer::NoSpeech,
            ..VoiceSettings::default()
        };
        voice.contexts.keyboard.voice = Some("david".into());
        SpeechOutput::configure(&mut manager, &voice);
        for _ in 0..2 {
            manager.use_context(VoiceContext::Keyboard);
            manager.use_context(VoiceContext::PcCursor);
        }
        assert_eq!(manager.engine.name(), "voices");
        let asked = asked.lock().map(|a| (a.listed, a.set.clone()));
        assert_eq!(
            asked.ok(),
            Some((
                1,
                vec![
                    "david-id".to_owned(),
                    "zira-id".to_owned(),
                    "david-id".to_owned(),
                    "zira-id".to_owned()
                ]
            ))
        );
    }

    /// Each voice context speaks with its own voice, set as it starts speaking and only then:
    /// the keyboard's rate for typing echo, the cursor's after it, the Okur cursor's once it
    /// reads.
    #[test]
    fn a_voice_context_speaks_with_its_own_rate() {
        let rates = std::sync::Arc::new(Mutex::new(Vec::new()));
        let Ok(mut manager) = TtsManager::new(
            Arc::new(crate::speech::SilentSynthesizers),
            Synthesizer::NoSpeech,
        ) else {
            return;
        };
        manager.engine = Box::new(Rates(rates.clone()));
        let mut voice = VoiceSettings {
            synthesizer: Synthesizer::NoSpeech,
            rate: 2,
            ..VoiceSettings::default()
        };
        voice.contexts.keyboard.rate = Some(7);
        voice.contexts.okur_cursor.rate = Some(-4);
        SpeechOutput::configure(&mut manager, &voice);
        manager.use_context(VoiceContext::Keyboard);
        manager.use_context(VoiceContext::Keyboard);
        manager.use_context(VoiceContext::PcCursor);
        SpeechOutput::set_cursor_voice(&mut manager, VoiceContext::OkurCursor);
        // The message voice has no rate of its own: All Contexts'.
        manager.use_context(VoiceContext::Message);
        let rates = rates.lock().map(|r| r.clone()).unwrap_or_default();
        assert_eq!(rates, [2, 7, 2, -4, 2]);
    }
}

#[cfg(test)]
mod say_all_caps_tests {
    use super::*;
    use crate::{TtsEngine, TtsError, VoiceInfo};
    use okur_core::settings::Synthesizer;

    /// What a synthesizer was handed: each part, its pitch, and whether it carried a mark.
    type Handed = Arc<Mutex<Vec<(String, i32, bool)>>>;

    struct Recorded(Handed);

    impl Recorded {
        fn hand(&self, text: &str, pitch: i32, marked: bool) {
            if let Ok(mut handed) = self.0.lock() {
                handed.push((text.to_owned(), pitch, marked));
            }
        }
    }

    impl TtsEngine for Recorded {
        fn name(&self) -> &str {
            "recorded"
        }
        fn speak(&mut self, text: &str, _interrupt: bool) -> Result<(), TtsError> {
            self.hand(text, 0, false);
            Ok(())
        }
        fn speak_pitched(
            &mut self,
            text: &str,
            pitch: i32,
            _interrupt: bool,
        ) -> Result<(), TtsError> {
            self.hand(text, pitch, false);
            Ok(())
        }
        fn speak_marked(
            &mut self,
            text: &str,
            _mark: u64,
            pitch: i32,
            _interrupt: bool,
        ) -> Result<(), TtsError> {
            self.hand(text, pitch, true);
            Ok(())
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
        fn set_rate(&mut self, _rate: i32) -> Result<(), TtsError> {
            Ok(())
        }
        fn get_rate(&self) -> i32 {
            0
        }
        fn set_volume(&mut self, _volume: u16) -> Result<(), TtsError> {
            Ok(())
        }
        fn get_volume(&self) -> u16 {
            100
        }
        fn is_speaking(&self) -> bool {
            false
        }
        fn get_voices(&self) -> Vec<VoiceInfo> {
            Vec::new()
        }
        fn set_voice(&mut self, _voice_id: &str) -> Result<(), TtsError> {
            Ok(())
        }
        fn wait_until_done(&mut self, _timeout_ms: u32) -> Result<(), TtsError> {
            Ok(())
        }
    }

    /// With Indicate Caps During Say All, a Say All part goes to the synthesizer as runs, each
    /// capitalized word raised alone, the part's mark on its first run [obs, 718/s10]; without
    /// it, whole.
    #[test]
    fn a_say_all_part_raises_its_capitalized_words() {
        for caps in [true, false] {
            let handed: Handed = Arc::default();
            let Ok(mut manager) = TtsManager::new(
                Arc::new(crate::speech::SilentSynthesizers),
                Synthesizer::NoSpeech,
            ) else {
                return;
            };
            manager.engine = Box::new(Recorded(Arc::clone(&handed)));
            manager.say_all_caps = caps;
            carry_out(
                vec![Request::Marked("Ada READ me".to_owned(), 1, true)],
                &AtomicU64::new(0),
                &Mutex::new(manager),
                &Mutex::new(Vec::new()),
                &Mutex::new(None),
                &mut false,
            );
            let handed = handed.lock().map(|h| h.clone()).unwrap_or_default();
            let part = |text: &str, pitch, marked| (text.to_owned(), pitch, marked);
            if caps {
                assert_eq!(
                    handed,
                    [
                        part("Ada", 4, true),
                        part("READ", 4, false),
                        part("me", 0, false)
                    ]
                );
            } else {
                assert_eq!(handed, [part("Ada READ me", 0, true)]);
            }
        }
    }
}
