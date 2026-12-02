//! Native AVSpeechSynthesizer, kept on a single worker with its own run loop.
use crate::speech_queue::{Message, Queue};
use okur_core::settings::Synthesizer;
use okur_runtime::host::{ExitReason, ExitSender};
use okur_runtime::{NoSpeechEngine, SynthesizerFactory, TtsEngine, TtsError, VoiceInfo};
use std::ffi::c_void;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Mutex,
};
use std::time::{Duration, Instant};

extern "C" {
    fn aa_speech_new() -> *mut c_void;
    fn aa_speech_say(
        handle: *mut c_void,
        bytes: *const u8,
        len: usize,
        rate: i32,
        volume: u16,
        interrupt: bool,
    ) -> bool;
    fn aa_speech_control(handle: *mut c_void, action: i32) -> bool;
    fn aa_speech_pump();
    fn aa_speech_free(handle: *mut c_void);
}

struct NativeSpeech {
    queue: Arc<Mutex<Queue>>,
    busy: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    rate: i32,
    volume: u16,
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
        std::thread::spawn(move || {
            let handle = unsafe { aa_speech_new() };
            if handle.is_null() {
                worker_alive.store(false, Ordering::Release);
                let _ = ready.send(false);
                if let Some(exit) = exit {
                    exit.send(ExitReason::Interrupted);
                }
                return;
            }
            let _ = ready.send(true);
            let mut failed = false;
            while worker_alive.load(Ordering::Acquire) {
                let message = match worker_queue.lock() {
                    Ok(mut queue) => {
                        if !queue.is_empty() {
                            worker_busy.store(true, Ordering::Release);
                        }
                        queue.pop()
                    }
                    Err(_) => {
                        failed = true;
                        break;
                    }
                };
                match message {
                    Some(Message::Speak(text, rate, volume, interrupt)) => {
                        if !unsafe {
                            aa_speech_say(
                                handle,
                                text.as_ptr(),
                                text.len(),
                                rate,
                                volume,
                                interrupt,
                            )
                        } {
                            failed = true;
                            break;
                        }
                    }
                    Some(Message::Control(action)) => {
                        unsafe { aa_speech_control(handle, action) };
                    }
                    None => std::thread::sleep(Duration::from_millis(5)),
                }
                unsafe { aa_speech_pump() };
                worker_busy.store(unsafe { aa_speech_control(handle, 3) }, Ordering::Release);
            }
            unsafe { aa_speech_free(handle) };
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
            rate: 0,
            volume: 100,
        })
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
        self.send(Message::Speak(
            text.replace(['\u{001d}', '\u{001e}'], ""),
            self.rate,
            self.volume,
            interrupt,
        ))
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
            && (self.busy.load(Ordering::Acquire)
                || self.queue.lock().is_ok_and(|queue| !queue.is_empty()))
    }
    fn get_voices(&self) -> Vec<VoiceInfo> {
        vec![VoiceInfo {
            id: "system-default".into(),
            name: "System default".into(),
            language: None,
        }]
    }
    fn set_voice(&mut self, voice: &str) -> Result<(), TtsError> {
        if voice == "system-default" {
            Ok(())
        } else {
            Err(TtsError::VoiceNotFound(voice.into()))
        }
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
