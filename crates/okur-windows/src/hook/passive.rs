//! Passive Windows migration boundary. All native input is forwarded to the
//! next hook unchanged. No keyboard text is derived or persisted, and no
//! legacy callback or accessibility provider is invoked from this path.

use super::{translate_vk_code, HookSlot, EMERGENCY_REQUESTED, LLKHF_EXTENDED, LLKHF_INJECTED};
use okur_core::input::{KeyEvent, Modifiers};
use okur_runtime::command_admission::{
    Composition, InputDecision, InputOrigin, InputOwner, KeySide, NativeAuthority, NativeInput,
    PhysicalKey, SystemGesture,
};
use okur_runtime::RuntimeError;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LPARAM, LRESULT, WAIT_FAILED, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, MsgWaitForMultipleObjects, PeekMessageW, SetWindowsHookExW,
    TranslateMessage, UnhookWindowsHookEx, KBDLLHOOKSTRUCT, MSG, PM_NOREMOVE, PM_REMOVE,
    QS_ALLINPUT, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

thread_local! {
    // WH_KEYBOARD_LL calls back on the installing thread. The exclusive
    // shared owner is moved into this slot, never cloned or shared.
    static OWNER: RefCell<Option<PassiveOwner>> = const { RefCell::new(None) };
    static FAULTED: Cell<bool> = const { Cell::new(false) };
}

struct PassiveOwner {
    input: Box<InputOwner>,
    running: Arc<AtomicBool>,
}

#[derive(Default)]
pub(super) struct PassiveHook {
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<(), RuntimeError>>>,
    claim: Option<Arc<HookSlot>>,
}

impl PassiveHook {
    pub(super) fn start(&mut self, owner: InputOwner) -> Result<(), RuntimeError> {
        if self.thread.is_some() || self.claim.is_some() {
            return Err(RuntimeError::Hook(
                "Passive keyboard owner already started".into(),
            ));
        }
        if EMERGENCY_REQUESTED.load(Ordering::Acquire) {
            return Err(RuntimeError::Hook(
                "Windows keyboard emergency stop latched".into(),
            ));
        }
        let claim = HookSlot::claim()?;
        let native_claim = claim.clone();
        let running = Arc::new(AtomicBool::new(true));
        let native_running = running.clone();
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let owner = Box::new(owner);
        let handle = thread::Builder::new()
            .name("okur-keyboard-passive".into())
            .spawn(move || {
                let _claim = native_claim;
                let result = run(owner, &native_running, ready_tx);
                native_running.store(false, Ordering::Release);
                result
            })
            .map_err(|error| RuntimeError::Hook(error.to_string()))?;
        self.running = running;
        self.claim = Some(claim);
        self.thread = Some(handle);
        if ready_rx.recv_timeout(Duration::from_secs(5)).is_ok() && self.is_active() {
            return Ok(());
        }
        self.stop()?;
        Err(RuntimeError::Hook(
            "Passive keyboard owner failed to become ready".into(),
        ))
    }

    pub(super) fn stop(&mut self) -> Result<(), RuntimeError> {
        self.running.store(false, Ordering::Release);
        let deadline = Instant::now() + Duration::from_secs(2);
        while self
            .thread
            .as_ref()
            .is_some_and(|thread| !thread.is_finished())
        {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(RuntimeError::Hook(
                    "Passive keyboard owner teardown incomplete".into(),
                ));
            }
            thread::sleep(remaining.min(Duration::from_millis(10)));
        }
        let result = self.thread.take().map_or(Ok(()), |thread| {
            thread
                .join()
                .map_err(|_| RuntimeError::Hook("Passive keyboard owner panicked".into()))?
        });
        self.claim.take();
        result
    }

    pub(super) fn is_active(&self) -> bool {
        self.running.load(Ordering::Acquire)
            && !EMERGENCY_REQUESTED.load(Ordering::Acquire)
            && self
                .thread
                .as_ref()
                .is_some_and(|thread| !thread.is_finished())
    }
}

fn running_now(running: &AtomicBool) -> bool {
    running.load(Ordering::Acquire)
        && !EMERGENCY_REQUESTED.load(Ordering::Acquire)
        && !FAULTED.with(Cell::get)
}

fn run(
    owner: Box<InputOwner>,
    running: &Arc<AtomicBool>,
    ready: mpsc::SyncSender<()>,
) -> Result<(), RuntimeError> {
    if !running_now(running) {
        return Err(RuntimeError::Hook(
            "Passive keyboard startup cancelled".into(),
        ));
    }
    // Create the owner thread's message queue before installing the hook.
    let mut msg = MSG::default();
    // SAFETY: Win32 provides the thread's own message queue.
    unsafe {
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
    }
    OWNER.with(|slot| {
        *slot.borrow_mut() = Some(PassiveOwner {
            input: owner,
            running: running.clone(),
        })
    });
    // SAFETY: callback state belongs to this same native thread, and the
    // callback always forwards the original event.
    let hook = match unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(callback), None, 0) } {
        Ok(hook) => hook,
        Err(error) => {
            OWNER.with(|slot| {
                let _ = slot.borrow_mut().take();
            });
            return Err(RuntimeError::Hook(error.to_string()));
        }
    };
    let result = if running_now(running) && ready.send(()).is_ok() {
        pump(running)
    } else {
        Err(RuntimeError::Hook(
            "Passive keyboard startup cancelled".into(),
        ))
    };
    // SAFETY: this is the handle installed by this owner, never a new owner.
    let removed = unsafe { UnhookWindowsHookEx(hook) };
    OWNER.with(|slot| {
        if let Some(owner) = slot.borrow_mut().take() {
            if removed.is_err() || result.is_err() || FAULTED.with(Cell::get) {
                owner.input.mark_suppression_lost();
            } else if EMERGENCY_REQUESTED.load(Ordering::Acquire) {
                owner.input.emergency_stop();
            }
        }
    });
    if let Err(error) = removed {
        // Do not claim OS hook removal from thread exit alone.
        EMERGENCY_REQUESTED.store(true, Ordering::Release);
        return Err(RuntimeError::Hook(format!(
            "Passive keyboard unhook failed: {error}"
        )));
    }
    if FAULTED.with(Cell::get) {
        return Err(RuntimeError::Hook(
            "Passive keyboard observation faulted".into(),
        ));
    }
    result
}

fn pump(running: &AtomicBool) -> Result<(), RuntimeError> {
    let mut msg = MSG::default();
    while running_now(running) {
        // The independent stop flag is checked even when the message queue
        // is empty or busy. No engine, provider, or command-lane wait.
        // SAFETY: message pumping on the hook owner thread.
        unsafe {
            if MsgWaitForMultipleObjects(None, false, 50, QS_ALLINPUT) == WAIT_FAILED {
                return Err(RuntimeError::Hook(
                    "Passive keyboard message wait failed".into(),
                ));
            }
            for _ in 0..64 {
                if !running_now(running) || !PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool()
                {
                    break;
                }
                if msg.message == WM_QUIT {
                    return if running_now(running) {
                        Err(RuntimeError::Hook(
                            "Passive keyboard message pump quit".into(),
                        ))
                    } else {
                        Ok(())
                    };
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    Ok(())
}

unsafe extern "system" fn callback(ncode: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if ncode >= 0
        && lparam.0 != 0
        && !EMERGENCY_REQUESTED.load(Ordering::Acquire)
        && !FAULTED.with(Cell::get)
    {
        // No Rust unwind crosses the Win32 callback boundary.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let message = wparam.0 as u32;
            let down = matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN);
            if !down && !matches!(message, WM_KEYUP | WM_SYSKEYUP) {
                return;
            }
            // SAFETY: Windows supplies the event only for the callback duration.
            let native = *(lparam.0 as *const KBDLLHOOKSTRUCT);
            OWNER.with(|slot| {
                let Ok(mut slot) = slot.try_borrow_mut() else {
                    FAULTED.with(|fault| fault.set(true));
                    return;
                };
                let Some(owner) = slot.as_mut() else { return };
                if !owner.running.load(Ordering::Acquire) {
                    return;
                }
                let event = classify(
                    &native,
                    down,
                    observed_modifiers(),
                    down && prior_down(native.vkCode),
                );
                let decision = owner.input.offer(&event);
                let _ = owner.input.take_modifier_release();
                // Passive admission never authorizes suppression. Unexpected
                // commitments are reported as lost, never silently swallowed.
                if !matches!(decision, InputDecision::Pass(_)) {
                    owner.input.suppression_failed(decision);
                    FAULTED.with(|fault| fault.set(true));
                }
            });
        }));
        if result.is_err() {
            FAULTED.with(|fault| fault.set(true));
        }
    }
    // SAFETY: forward the original, unmodified event and its disposition.
    CallNextHookEx(None, ncode, wparam, lparam)
}

/// Previous asynchronous state is only an observation/hint: the event has
/// not necessarily updated it, other readers may consume keys, and Windows
/// provides no device identity here. None of this establishes authority.
fn prior_down(vk: u32) -> bool {
    (1..=254).contains(&vk) && unsafe { GetAsyncKeyState(vk as i32) } < 0
}

fn observed_modifiers() -> Modifiers {
    Modifiers {
        ctrl: prior_down(0x11),
        alt: prior_down(0x12),
        shift: prior_down(0x10),
        win: prior_down(0x5B) || prior_down(0x5C),
        insert: prior_down(0x2D),
        caps_lock: prior_down(0x14),
        scroll_lock: prior_down(0x91),
    }
}

fn classify(
    native: &KBDLLHOOKSTRUCT,
    down: bool,
    modifiers: Modifiers,
    repeat: bool,
) -> NativeInput {
    let vk = native.vkCode;
    let extended = native.flags.0 & LLKHF_EXTENDED != 0;
    // A lower-integrity injection is also injected, even if flags are inconsistent.
    let origin = if native.flags.0 & (LLKHF_INJECTED | 0x02) != 0 {
        InputOrigin::Injected
    } else if native.scanCode == 0 || native.scanCode > 0xFFFF || !(1..=254).contains(&vk) {
        InputOrigin::Unknown
    } else {
        InputOrigin::Physical
    };
    let side = match vk {
        0xA0 | 0xA2 | 0xA4 | 0x5B => KeySide::Left,
        0xA1 | 0xA3 | 0xA5 | 0x5C => KeySide::Right,
        _ => KeySide::Unspecified,
    };
    let mut logical = KeyEvent::new(
        translate_vk_code(vk, native.scanCode, extended),
        modifiers,
        down,
    );
    logical.is_repeat = down && repeat;
    logical.native = (vk & 0xFF) | ((native.scanCode & 0xFFFF) << 8) | (u32::from(extended) << 31);
    // No typed character, keyboard text, or diagnostic key history is retained.
    NativeInput {
        physical: PhysicalKey {
            device: None,
            code: (native.scanCode & 0xFFFF) | (u32::from(extended) << 31),
            side,
        },
        logical,
        authority: NativeAuthority::Uncertain,
        origin,
        system: SystemGesture::Unknown,
        composition: Composition::Unknown,
        context_transition: false,
        modifier_local: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use okur_core::input::Key;
    use okur_core::settings::KeyboardSettings;
    use okur_runtime::command_admission::CommandAdmission;
    use okur_runtime::command_profile::CommandProfile;
    use okur_runtime::EventSink;
    use windows::Win32::UI::WindowsAndMessaging::KBDLLHOOKSTRUCT_FLAGS;

    fn native(vk: u32, scan: u32, flags: u32) -> KBDLLHOOKSTRUCT {
        KBDLLHOOKSTRUCT {
            vkCode: vk,
            scanCode: scan,
            flags: KBDLLHOOKSTRUCT_FLAGS(flags),
            ..Default::default()
        }
    }

    #[test]
    fn passive_translation_preserves_side_and_extended_identity_without_text() {
        let left = classify(&native(0xA2, 0x1D, 0), true, Modifiers::none(), false);
        let right = classify(&native(0xA3, 0x1D, 1), true, Modifiers::none(), true);
        assert_eq!(left.physical.side, KeySide::Left);
        assert_eq!(right.physical.side, KeySide::Right);
        assert_ne!(left.physical, right.physical);
        assert_eq!(left.logical.key, Key::Control);
        assert!(right.logical.is_repeat);
        assert_eq!(right.physical.device, None);
        assert_eq!(right.logical.text, None);
        assert_eq!(right.authority, NativeAuthority::Uncertain);
        assert_eq!(right.composition, Composition::Unknown);
        let injected = classify(&native(0x41, 0x1E, 0x10), true, Modifiers::none(), false);
        assert_eq!(injected.origin, InputOrigin::Injected);
        let missing = classify(&native(0x41, 0, 0), true, Modifiers::none(), false);
        assert_eq!(missing.origin, InputOrigin::Unknown);
    }

    #[test]
    fn passive_owner_passes_down_repeat_up_and_injected_events() {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let profile = CommandProfile::inherited(1, KeyboardSettings::default());
        assert!(profile.is_ok());
        let Ok(profile) = profile else { return };
        let admission = CommandAdmission::new(EventSink::new(tx), profile);
        assert!(admission.is_ok());
        let Ok(admission) = admission else { return };
        let owner = admission.claim_input_owner();
        assert!(owner.is_ok());
        let Ok(mut owner) = owner else { return };
        for (down, repeat, flags) in [
            (true, false, 0),
            (true, true, 0),
            (false, false, 0),
            (true, false, LLKHF_INJECTED),
            (false, false, LLKHF_INJECTED),
        ] {
            let event = classify(&native(0x41, 0x1E, flags), down, Modifiers::none(), repeat);
            assert!(matches!(owner.offer(&event), InputDecision::Pass(_)));
        }
        assert_eq!(owner.held_owned(), 0);
    }
}
