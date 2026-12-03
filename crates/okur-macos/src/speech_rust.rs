//! Opt-in AVFAudio pilot. Native objects never leave the process main thread.
//! Delegate callbacks may arrive on other threads; only scalar state is shared.
use crate::speech_queue::Utterance;
use dispatch2::DispatchQueue;
use objc2::{
    define_class, exception, msg_send,
    rc::{autoreleasepool, Retained},
    runtime::ProtocolObject,
    AnyThread, DefinedClass, MainThreadMarker,
};
use objc2_avf_audio::{
    AVSpeechBoundary, AVSpeechSynthesisVoice, AVSpeechSynthesizer, AVSpeechSynthesizerDelegate,
    AVSpeechUtterance, AVSpeechUtteranceDefaultSpeechRate, AVSpeechUtteranceMaximumSpeechRate,
    AVSpeechUtteranceMinimumSpeechRate,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString};
use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    time::Duration,
};

#[derive(Default)]
struct MarkState {
    current: Option<(usize, Option<u64>)>,
    reached: Option<u64>,
}
impl MarkState {
    fn started(&mut self, id: usize) {
        if let Some((current, mark)) = self.current.as_mut() {
            if *current == id {
                if let Some(mark) = mark.take() {
                    self.reached = Some(mark);
                }
            }
        }
    }
    fn finished(&mut self, id: usize) {
        if self.current.is_some_and(|(current, _)| current == id) {
            self.current = None;
        }
    }
}
define_class!(
    // NSObject has no subclass requirements; ivars contain only synchronized scalars.
    #[unsafe(super = NSObject)]
    #[thread_kind = AnyThread]
    #[name = "AllAloudRustSpeechDelegate"]
    #[ivars = Mutex<MarkState>]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}
    unsafe impl AVSpeechSynthesizerDelegate for Delegate {
        #[unsafe(method(speechSynthesizer:didStartSpeechUtterance:))]
        fn started(&self, _synth: &AVSpeechSynthesizer, utterance: &AVSpeechUtterance) {
            if let Ok(mut state) = self.ivars().lock() { state.started(identity(utterance)); }
        }
        #[unsafe(method(speechSynthesizer:didFinishSpeechUtterance:))]
        fn finished(&self, _synth: &AVSpeechSynthesizer, utterance: &AVSpeechUtterance) {
            if let Ok(mut state) = self.ivars().lock() { state.finished(identity(utterance)); }
        }
        #[unsafe(method(speechSynthesizer:didCancelSpeechUtterance:))]
        fn cancelled(&self, _synth: &AVSpeechSynthesizer, utterance: &AVSpeechUtterance) {
            if let Ok(mut state) = self.ivars().lock() { state.finished(identity(utterance)); }
        }
    }
);
fn identity(utterance: &AVSpeechUtterance) -> usize {
    std::ptr::from_ref(utterance) as usize
}

struct Session {
    synth: Retained<AVSpeechSynthesizer>,
    delegate: Retained<Delegate>,
    // Keep identity live until native completion or explicit cancellation.
    current: Option<Retained<AVSpeechUtterance>>,
    owner: Arc<AtomicBool>,
}
thread_local! {
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
}
impl Session {
    fn new(owner: Arc<AtomicBool>) -> Self {
        // SAFETY: called on the native main thread, new/init signatures match Apple APIs.
        let delegate: Retained<Delegate> = unsafe {
            msg_send![
                super(Delegate::alloc().set_ivars(Mutex::new(MarkState::default()))),
                init
            ]
        };
        let synth = unsafe { AVSpeechSynthesizer::new() };
        unsafe {
            synth.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        }
        Self {
            synth,
            delegate,
            current: None,
            owner,
        }
    }
    fn clear(&mut self) -> Option<()> {
        *self.delegate.ivars().lock().ok()? = MarkState::default();
        // No lock held during native calls, which may synchronously call the delegate.
        unsafe {
            self.synth
                .stopSpeakingAtBoundary(AVSpeechBoundary::Immediate);
        }
        self.current = None;
        Some(())
    }
    fn say(&mut self, u: Utterance) -> Option<()> {
        if u.interrupt {
            self.clear()?;
        }
        if u.text.is_empty() {
            if let Some(mark) = u.mark {
                self.delegate.ivars().lock().ok()?.reached = Some(mark);
            }
            return Some(());
        }
        let text = NSString::from_str(&u.text);
        // SAFETY: all AVFAudio calls are on main; rates, volume and pitch are clamped.
        let utterance = unsafe {
            let utterance = AVSpeechUtterance::initWithString(AVSpeechUtterance::alloc(), &text);
            if let Some(id) = u.voice.as_deref() {
                let voice = AVSpeechSynthesisVoice::voiceWithIdentifier(&NSString::from_str(id))?;
                utterance.setVoice(Some(&voice));
            }
            let base = AVSpeechUtteranceDefaultSpeechRate;
            let rate = u.rate.clamp(-10, 10) as f32;
            utterance.setRate(if rate < 0.0 {
                base + (base - AVSpeechUtteranceMinimumSpeechRate) * rate / 10.0
            } else {
                base + (AVSpeechUtteranceMaximumSpeechRate - base) * rate / 10.0
            });
            utterance.setVolume(f32::from(u.volume.min(100)) / 100.0);
            let pitch = u.pitch.clamp(-10, 10) as f32;
            utterance.setPitchMultiplier(if pitch < 0.0 {
                1.0 + pitch * 0.05
            } else {
                1.0 + pitch * 0.1
            });
            utterance
        };
        self.delegate.ivars().lock().ok()?.current = Some((identity(&utterance), u.mark));
        self.current = Some(utterance.clone());
        unsafe {
            self.synth.speakUtterance(&utterance);
        }
        Some(())
    }
    fn status(&mut self) -> Option<i32> {
        if unsafe { self.synth.isPaused() } {
            return Some(3);
        }
        if unsafe { self.synth.isSpeaking() } {
            return Some(1);
        }
        if self.delegate.ivars().lock().ok()?.current.is_some() {
            return Some(2);
        }
        self.current = None;
        Some(0)
    }
    fn control(&mut self, action: i32) -> Option<()> {
        match action {
            0 => self.clear(),
            1 => {
                unsafe {
                    self.synth
                        .pauseSpeakingAtBoundary(AVSpeechBoundary::Immediate);
                }
                Some(())
            }
            2 => {
                unsafe {
                    self.synth.continueSpeaking();
                }
                Some(())
            }
            _ => None,
        }
    }
}

// Main dispatch transports only Rust data/results; no retained native object
// is Send-cast. Contain exceptions and Rust panics before returning to GCD.
// GCD dispatch with a bounded response wait. Queued operations can be
// cancelled before they start; an already executing Apple call cannot.
fn protected<T>(f: impl FnOnce() -> Option<T>) -> Option<T> {
    MainThreadMarker::new()?;
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        autoreleasepool(|_| {
            exception::catch(std::panic::AssertUnwindSafe(f))
                .ok()
                .flatten()
        })
    }))
    .ok()
    .flatten()
}
fn main_call<T: Send + 'static>(f: impl FnOnce() -> Option<T> + Send + 'static) -> Option<T> {
    if MainThreadMarker::new().is_some() {
        return protected(f);
    }
    let (tx, rx) = mpsc::sync_channel(1);
    let pending = Arc::new(AtomicBool::new(true));
    let task = Arc::clone(&pending);
    DispatchQueue::main().exec_async(move || {
        if task.swap(false, Ordering::AcqRel) {
            let _ = tx.send(protected(f));
        }
    });
    let result = rx.recv_timeout(Duration::from_secs(2)).ok().flatten();
    pending.store(false, Ordering::Release);
    result
}
fn cleanup(owner: &Arc<AtomicBool>) -> Option<()> {
    SESSION.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        if !slot.as_ref().is_some_and(|s| Arc::ptr_eq(&s.owner, owner)) {
            return Some(());
        }
        let mut session = slot.take()?;
        unsafe {
            session.synth.setDelegate(None);
        }
        session.clear()
    })
}

pub(crate) struct RustSpeech {
    owner: Arc<AtomicBool>,
}
impl RustSpeech {
    pub fn new() -> Option<Self> {
        let backend = Self {
            owner: Arc::new(AtomicBool::new(true)),
        };
        let owner = Arc::clone(&backend.owner);
        main_call(move || {
            SESSION.with(|slot| {
                let mut slot = slot.try_borrow_mut().ok()?;
                if slot.is_some() || !owner.load(Ordering::Acquire) {
                    return None;
                }
                *slot = Some(Session::new(owner));
                Some(())
            })
        })?;
        Some(backend)
    }
    fn with_session<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Session) -> Option<T> + Send + 'static,
    ) -> Option<T> {
        let owner = Arc::clone(&self.owner);
        main_call(move || {
            SESSION.with(|slot| {
                let mut slot = slot.try_borrow_mut().ok()?;
                let session = slot.as_mut()?;
                if !owner.load(Ordering::Acquire) || !Arc::ptr_eq(&owner, &session.owner) {
                    return None;
                }
                f(session)
            })
        })
    }
    pub fn say(&self, utterance: Utterance) -> bool {
        self.with_session(move |s| s.say(utterance)).is_some()
    }
    pub fn control(&self, action: i32) -> bool {
        self.with_session(move |s| s.control(action)).is_some()
    }
    pub fn status(&self) -> i32 {
        self.with_session(Session::status).unwrap_or(-1)
    }
    pub fn take_mark(&self) -> Option<u64> {
        self.with_session(|s| Some(s.delegate.ivars().lock().ok()?.reached.take()))
            .flatten()
    }
}
impl Drop for RustSpeech {
    fn drop(&mut self) {
        self.owner.store(false, Ordering::Release);
        let owner = Arc::clone(&self.owner);
        // Cleanup must not be cancelled when a caller stops waiting. It is
        // ordered after pending GCD operations and cannot touch a new owner.
        if MainThreadMarker::new().is_some() {
            let _ = protected(|| cleanup(&owner));
        } else {
            DispatchQueue::main().exec_async(move || {
                let _ = protected(|| cleanup(&owner));
            });
        }
    }
}

/// Main-loop exit guard: close any remaining pilot session before process exit.
pub(crate) fn shutdown_on_main() {
    let _ = protected(|| {
        SESSION.with(|slot| {
            let mut session = slot.try_borrow_mut().ok()?.take()?;
            session.owner.store(false, Ordering::Release);
            unsafe {
                session.synth.setDelegate(None);
            }
            session.clear()
        })
    });
}

#[cfg(test)]
mod tests {
    use super::MarkState;
    #[test]
    fn stale_callbacks_do_not_advance_or_finish_new_utterance() {
        let mut state = MarkState {
            current: Some((2, Some(9))),
            reached: None,
        };
        state.started(1);
        state.finished(1);
        assert_eq!(state.current, Some((2, Some(9))));
        assert_eq!(state.reached, None);
        state.started(2);
        assert_eq!(state.reached.take(), Some(9));
        state.started(2);
        assert_eq!(state.reached, None);
        state.finished(2);
        assert_eq!(state.current, None);
        assert_eq!(state.reached, None);
    }
}
