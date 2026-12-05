//! Native AVSpeechSynthesizer: bounded Rust worker, native main-run-loop ownership.
use crate::speech_queue::{Message, Queue, Utterance};
use okur_core::settings::Synthesizer;
use okur_runtime::host::{ExitReason, ExitSender};
use okur_runtime::{NoSpeechEngine, SynthesizerFactory, TtsEngine, TtsError, VoiceInfo};
use std::ffi::{c_char, c_void, CStr};
use std::sync::{
    atomic::{AtomicBool, AtomicI32, Ordering},
    mpsc, Arc, Mutex,
};
use std::time::{Duration, Instant};

extern "C" {
    fn aa_speech_new() -> *mut c_void;
    fn aa_speech_say(
        handle: *mut c_void,
        bytes: *const u8,
        len: usize,
        voice: *const u8,
        voice_len: usize,
        rate: i32,
        volume: u16,
        pitch: i32,
        interrupt: bool,
        has_mark: bool,
        mark: u64,
    ) -> bool;
    fn aa_speech_control(handle: *mut c_void, action: i32) -> bool;
    fn aa_speech_status(handle: *mut c_void) -> i32;
    fn aa_speech_take_mark(handle: *mut c_void, out: *mut u64) -> bool;
    fn aa_speech_free(handle: *mut c_void);
    fn aa_speech_voices(
        context: *mut c_void,
        callback: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, *const c_char),
    ) -> bool;
}

enum Backend {
    Bridge(*mut c_void),
    Rust(crate::speech_rust::RustSpeech),
}
impl Backend {
    fn new(rust: bool) -> Option<Self> {
        if rust {
            return crate::speech_rust::RustSpeech::new().map(Self::Rust);
        }
        let handle = unsafe { aa_speech_new() };
        (!handle.is_null()).then_some(Self::Bridge(handle))
    }
    fn say(&self, utterance: Utterance) -> bool {
        match self {
            Self::Rust(s) => s.say(utterance),
            Self::Bridge(handle) => unsafe {
                aa_speech_say(
                    *handle,
                    utterance.text.as_ptr(),
                    utterance.text.len(),
                    utterance.voice.as_deref().unwrap_or_default().as_ptr(),
                    utterance.voice.as_deref().unwrap_or_default().len(),
                    utterance.rate,
                    utterance.volume,
                    utterance.pitch,
                    utterance.interrupt,
                    utterance.mark.is_some(),
                    utterance.mark.unwrap_or_default(),
                )
            },
        }
    }
    fn control(&self, action: i32) -> bool {
        match self {
            Self::Rust(s) => s.control(action),
            Self::Bridge(handle) => unsafe { aa_speech_control(*handle, action) },
        }
    }
    fn status(&self) -> i32 {
        match self {
            Self::Rust(s) => s.status(),
            Self::Bridge(handle) => unsafe { aa_speech_status(*handle) },
        }
    }
    fn take_mark(&self) -> Option<u64> {
        match self {
            Self::Rust(s) => s.take_mark(),
            Self::Bridge(handle) => {
                let mut mark = 0;
                unsafe { aa_speech_take_mark(*handle, &mut mark) }.then_some(mark)
            }
        }
    }
}
impl Drop for Backend {
    fn drop(&mut self) {
        if let Self::Bridge(handle) = self {
            unsafe {
                aa_speech_free(*handle);
            }
        }
    }
}

// The existing exception-contained Objective-C bridge enumerates the public
// AVSpeech voice catalog for both backends. The synchronous callback copies
// metadata only; no Objective-C object or borrowed string escapes the call.
fn installed_voices() -> Vec<VoiceInfo> {
    unsafe extern "C" fn append(
        context: *mut c_void,
        id: *const c_char,
        name: *const c_char,
        language: *const c_char,
    ) {
        if context.is_null() || id.is_null() || name.is_null() || language.is_null() {
            return;
        }
        // SAFETY: aa_speech_voices invokes synchronously with live UTF-8 strings
        // and the exclusive Vec pointer supplied by this function.
        let voices = unsafe { &mut *context.cast::<Vec<VoiceInfo>>() };
        let (Ok(id), Ok(name), Ok(language)) = (
            unsafe { CStr::from_ptr(id) }.to_str(),
            unsafe { CStr::from_ptr(name) }.to_str(),
            unsafe { CStr::from_ptr(language) }.to_str(),
        ) else {
            return;
        };
        if !id.is_empty() && !voices.iter().any(|v| v.id == id) {
            voices.push(VoiceInfo {
                id: id.into(),
                name: name.into(),
                language: Some(language.into()),
            });
        }
    }
    let mut voices: Vec<VoiceInfo> = Vec::new();
    if !unsafe { aa_speech_voices((&mut voices as *mut Vec<VoiceInfo>).cast(), append) } {
        voices.clear();
    }
    voices.sort_by(|a, b| a.id.cmp(&b.id));
    voices.insert(
        0,
        VoiceInfo {
            id: "system-default".into(),
            name: "System default".into(),
            language: None,
        },
    );
    voices
}

struct NativeSpeech {
    queue: Arc<Mutex<Queue>>,
    busy: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    native_state: Arc<AtomicI32>,
    rate: i32,
    volume: u16,
    voice: Option<String>,
}

impl NativeSpeech {
    fn new(exit: Option<ExitSender>) -> Result<Self, TtsError> {
        let queue = Arc::new(Mutex::new(Queue::default()));
        let worker_queue = Arc::clone(&queue);
        let (ready, result) = mpsc::sync_channel(1);
        let busy = Arc::new(AtomicBool::new(false));
        let alive = Arc::new(AtomicBool::new(true));
        let worker_busy = Arc::clone(&busy);
        let worker_alive = Arc::clone(&alive);
        let native_state = Arc::new(AtomicI32::new(0));
        let worker_state = Arc::clone(&native_state);
        std::thread::spawn(move || {
            let rust = std::env::var("ALLALOUD_MAC_RUST_SPEECH").as_deref() == Ok("1");
            let Some(backend) = Backend::new(rust) else {
                worker_alive.store(false, Ordering::Release);
                let _ = ready.send(false);
                if let Some(exit) = exit {
                    exit.send(ExitReason::Interrupted);
                }
                return;
            };
            let _ = ready.send(true);
            let mut failed = false;
            let mut paused = false;
            let mut native_busy = false;
            let mut idle_pending_since: Option<Instant> = None;
            let mut active_generation = 0;
            while worker_alive.load(Ordering::Acquire) {
                let (message, generation) = match worker_queue.lock() {
                    Ok(mut queue) => {
                        let message = queue.pop_ready(native_busy || paused);
                        worker_busy.store(
                            native_busy || paused || message.is_some(),
                            Ordering::Release,
                        );
                        (message, queue.generation())
                    }
                    Err(_) => {
                        failed = true;
                        break;
                    }
                };
                match message {
                    Some(Message::Speak(utterance)) => {
                        idle_pending_since = None;
                        active_generation = generation;
                        if utterance.interrupt {
                            paused = false;
                        }
                        if !backend.say(utterance) {
                            failed = true;
                            break;
                        }
                    }
                    Some(Message::Control(action)) => {
                        idle_pending_since = None;
                        if !backend.control(action) {
                            failed = true;
                            break;
                        }
                        paused = action == 1;
                        if action == 0 {
                            active_generation = generation;
                        }
                    }
                    None => std::thread::sleep(Duration::from_millis(5)),
                }
                std::thread::sleep(Duration::from_millis(5));
                let status = backend.status();
                worker_state.store(status, Ordering::Release);
                if status < 0 {
                    eprintln!("AllAloud: native speech status query failed.");
                    failed = true;
                    break;
                }
                // Read marks after status: an idle result must not let the next
                // utterance overwrite a just-delivered native start mark.
                if let Some(mark) = backend.take_mark() {
                    if !worker_queue
                        .lock()
                        .is_ok_and(|mut queue| queue.report_mark(active_generation, mark))
                    {
                        eprintln!("AllAloud: native speech mark delivery fault.");
                        failed = true;
                        break;
                    }
                }
                // A lost start/finish callback must not leave the reader silently wedged.
                if matches!(status, 2 | 3) && !paused {
                    if idle_pending_since
                        .get_or_insert_with(Instant::now)
                        .elapsed()
                        >= Duration::from_secs(5)
                    {
                        eprintln!("AllAloud: native speech start/finish callback timed out.");
                        failed = true;
                        break;
                    }
                } else {
                    idle_pending_since = None;
                }
                native_busy = status > 0;
                worker_busy.store(native_busy, Ordering::Release);
            }
            worker_state.store(-1, Ordering::Release);
            drop(backend);
            worker_busy.store(false, Ordering::Release);
            worker_alive.store(false, Ordering::Release);
            if failed {
                eprintln!(
                    "AllAloud: macOS speech adapter failed; stopping the experimental reader."
                );
                if let Some(exit) = exit {
                    exit.send(ExitReason::Interrupted);
                }
            }
        });
        if result.recv_timeout(Duration::from_secs(2)) != Ok(true) {
            alive.store(false, Ordering::Release);
            return Err(TtsError::InitFailed(
                "AVSpeechSynthesizer unavailable".into(),
            ));
        }
        Ok(Self {
            queue,
            busy,
            alive,
            native_state,
            rate: 0,
            volume: 100,
            voice: None,
        })
    }
    fn utterance(
        &self,
        text: &str,
        pitch: i32,
        interrupt: bool,
        mark: Option<u64>,
    ) -> Result<(), TtsError> {
        self.send(Message::Speak(Utterance {
            text: text.replace(['\u{001d}', '\u{001e}'], ""),
            voice: self.voice.clone(),
            rate: self.rate,
            volume: self.volume,
            pitch: pitch.clamp(-10, 10),
            interrupt,
            mark,
        }))
    }
    fn send(&self, message: Message) -> Result<(), TtsError> {
        if !self.alive.load(Ordering::Acquire) {
            return Err(TtsError::SynthesisFailed(
                "Speech worker not running".into(),
            ));
        }
        let mut queue = self
            .queue
            .lock()
            .map_err(|_| TtsError::SynthesisFailed("Speech queue poisoned".into()))?;
        if queue.push(message) {
            Ok(())
        } else {
            Err(TtsError::SynthesisFailed("Speech queue full".into()))
        }
    }
}

impl Drop for NativeSpeech {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Release);
    }
}

impl TtsEngine for NativeSpeech {
    fn name(&self) -> &str {
        "macOS AVSpeechSynthesizer"
    }
    fn speak(&mut self, text: &str, interrupt: bool) -> Result<(), TtsError> {
        self.utterance(text, 0, interrupt, None)
    }
    fn speak_pitched(&mut self, text: &str, pitch: i32, interrupt: bool) -> Result<(), TtsError> {
        self.utterance(text, pitch, interrupt, None)
    }
    fn speak_marked(
        &mut self,
        text: &str,
        mark: u64,
        pitch: i32,
        interrupt: bool,
    ) -> Result<(), TtsError> {
        self.utterance(text, pitch, interrupt, Some(mark))
    }
    fn follows_marks(&self) -> bool {
        true
    }
    fn reached(&mut self) -> Option<u64> {
        if !self.alive.load(Ordering::Acquire) {
            return None;
        }
        self.queue.lock().ok()?.take_mark()
    }
    fn stop(&mut self) -> Result<(), TtsError> {
        self.send(Message::Control(0))
    }
    fn pause(&mut self) -> Result<(), TtsError> {
        self.send(Message::Control(1))
    }
    fn resume(&mut self) -> Result<(), TtsError> {
        self.send(Message::Control(2))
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
        self.alive.load(Ordering::Acquire)
            && self
                .queue
                .lock()
                .is_ok_and(|queue| !queue.is_empty() || self.busy.load(Ordering::Acquire))
    }
    fn get_voices(&self) -> Vec<VoiceInfo> {
        installed_voices()
    }
    fn set_voice(&mut self, voice: &str) -> Result<(), TtsError> {
        if voice == "system-default" {
            self.voice = None;
        } else if self.voice.as_deref() == Some(voice)
            || installed_voices().iter().any(|v| v.id == voice)
        {
            self.voice = Some(voice.into());
        } else {
            return Err(TtsError::VoiceNotFound(voice.into()));
        }
        Ok(())
    }
    fn default_voice(&self) -> Option<String> {
        Some("system-default".into())
    }
    fn wait_until_done(&mut self, timeout_ms: u32) -> Result<(), TtsError> {
        let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms));
        while self.is_speaking() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        if !self.alive.load(Ordering::Acquire) {
            return Err(TtsError::SynthesisFailed(
                "macOS speech worker stopped".into(),
            ));
        }
        if self.is_speaking() {
            return Err(TtsError::SynthesisFailed("Speech wait timed out".into()));
        }
        Ok(())
    }
}

/// Synthetic lab only: verify actual native pause state, ordered start
/// marks, resume and cancellation. Native state is not acoustic evidence.
pub fn lab_speech_controls() -> i32 {
    fn wait_mark(engine: &mut NativeSpeech, expected: u64) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if let Some(mark) = engine.reached() {
                return mark == expected;
            }
            if !engine.alive.load(Ordering::Acquire) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }
    fn wait_state(engine: &NativeSpeech, matches: impl Fn(i32) -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) {
            if matches(engine.native_state.load(Ordering::Acquire)) {
                return true;
            }
            if !engine.alive.load(Ordering::Acquire) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }
    let Ok(mut engine) = NativeSpeech::new(None) else {
        return 1;
    };
    let result = (|| -> Result<bool, TtsError> {
        let long = "This is synthetic speech for checking native pause and resume. ".repeat(8);
        engine.speak_marked(&long, 10, 0, true)?;
        if !wait_mark(&mut engine, 10) {
            return Ok(false);
        }
        let pause_at = Instant::now();
        engine.pause()?;
        let paused = wait_state(&engine, |state| state == 3);
        println!(
            "{{\"event\":\"native_pause\",\"passed\":{paused},\"elapsed_ms\":{}}}",
            pause_at.elapsed().as_millis()
        );
        if !paused {
            return Ok(false);
        }
        engine.speak_marked(
            "This queued line must not start during pause.",
            11,
            0,
            false,
        )?;
        let hold = Instant::now();
        while hold.elapsed() < Duration::from_millis(300) {
            if engine.reached().is_some() || engine.native_state.load(Ordering::Acquire) != 3 {
                return Ok(false);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let resume_at = Instant::now();
        engine.resume()?;
        let resumed = wait_state(&engine, |state| state == 1);
        println!(
            "{{\"event\":\"native_resume\",\"passed\":{resumed},\"elapsed_ms\":{}}}",
            resume_at.elapsed().as_millis()
        );
        if !resumed {
            return Ok(false);
        }
        engine.stop()?;
        engine.wait_until_done(2000)?;
        if engine.reached().is_some() || !wait_state(&engine, |state| state == 0) {
            return Ok(false);
        }
        // Replace an utterance immediately, before its start mark is observed.
        engine.speak_marked(&long, 12, 0, true)?;
        engine.speak_marked("Recovery sample.", 13, 0, true)?;
        if !wait_mark(&mut engine, 13) {
            return Ok(false);
        }
        engine.wait_until_done(5000)?;
        let clean = engine.reached().is_none();
        println!("{{\"event\":\"native_mark_recovery\",\"passed\":{clean}}}");
        Ok(clean)
    })();
    let _ = engine.stop();
    let passed = matches!(result, Ok(true));
    println!("{{\"event\":\"native_controls_acceptance\",\"passed\":{passed},\"audible_verified\":false}}");
    if passed {
        0
    } else {
        1
    }
}

#[derive(Default)]
pub struct MacSynthesizers {
    pub exit: Option<ExitSender>,
}
impl SynthesizerFactory for MacSynthesizers {
    fn make(&self, kind: Synthesizer) -> Result<Box<dyn TtsEngine>, TtsError> {
        match kind {
            Synthesizer::Auto => match NativeSpeech::new(self.exit.clone()) {
                Ok(engine) => Ok(Box::new(engine)),
                Err(error) => {
                    if let Some(exit) = &self.exit {
                        exit.send(ExitReason::Interrupted);
                    }
                    Err(error)
                }
            },
            Synthesizer::NoSpeech => Ok(Box::new(NoSpeechEngine::new())),
            _ => Err(TtsError::Unsupported(
                "Windows synthesizers are unavailable on macOS".into(),
            )),
        }
    }
}
