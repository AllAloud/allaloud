//! Rust-owned native event tap. All CF objects and callback data stay on one thread.
use crate::tap_policy::TapPolicy;
use objc2_core_foundation::{
    kCFRunLoopDefaultMode, CFMachPort, CFRetained, CFRunLoop, CFRunLoopRunResult, CFRunLoopSource,
};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventMask, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventTapProxy, CGEventType,
};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};

extern "C" {
    // objc2 0.3.2 marks the callback event NonNull. Disabled notifications
    // must be handled before dereferencing an event, including null events.
    // Use the public C ABI with a nullable pointer for this one entry point.
    fn CGEventTapCreate(
        tap: CGEventTapLocation,
        place: CGEventTapPlacement,
        options: CGEventTapOptions,
        mask: CGEventMask,
        callback: unsafe extern "C" fn(
            CGEventTapProxy,
            CGEventType,
            *mut CGEvent,
            *mut c_void,
        ) -> *mut CGEvent,
        data: *mut c_void,
    ) -> *mut CFMachPort;
}

struct State<'a> {
    active: &'a AtomicBool,
    dispatch: &'a dyn Fn(u16, u64) -> bool,
    listen_only: bool,
    disabled: Cell<bool>,
    policy: RefCell<TapPolicy>,
}

unsafe extern "C" fn callback(
    _proxy: CGEventTapProxy,
    kind: CGEventType,
    event: *mut CGEvent,
    data: *mut c_void,
) -> *mut CGEvent {
    // SAFETY: run() keeps this state alive until the source is removed and
    // Mach port invalidated, and schedules the source only on its owner thread.
    let Some(state) = (unsafe { data.cast::<State<'_>>().as_ref() }) else {
        return event;
    };
    if matches!(
        kind,
        CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput
    ) {
        state.disabled.set(true);
        return event;
    }
    if state.listen_only || state.disabled.get() || !state.active.load(Ordering::Acquire) {
        return event;
    }
    // Never allow Rust unwinding across the C callback. This also handles
    // unexpected dispatch panics by making the tap fail open and stop.
    let decision = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        handle_event(
            state,
            kind,
            unsafe { event.as_ref() },
            crate::secure_input_active(),
        )
    }));
    match decision {
        Ok(true) => std::ptr::null_mut(),
        Ok(false) => event,
        Err(_) => {
            state.disabled.set(true);
            event
        }
    }
}

// The secure check occurs before reading any native event fields.
fn handle_event(
    state: &State<'_>,
    kind: CGEventType,
    event: Option<&CGEvent>,
    secure: bool,
) -> bool {
    let Ok(mut policy) = state.policy.try_borrow_mut() else {
        state.disabled.set(true);
        return false;
    };
    if secure {
        policy.clear();
        return false;
    }
    if !matches!(kind, CGEventType::KeyDown | CGEventType::KeyUp) {
        return false;
    }
    let Some(event) = event else {
        return false;
    };
    let Ok(code) = u16::try_from(CGEvent::integer_value_field(
        Some(event),
        CGEventField::KeyboardEventKeycode,
    )) else {
        return false;
    };
    let down = kind == CGEventType::KeyDown;
    let repeat = down
        && CGEvent::integer_value_field(Some(event), CGEventField::KeyboardEventAutorepeat) != 0;
    policy.handle(code, down, repeat, || {
        (state.dispatch)(code, CGEvent::flags(Some(event)).bits())
    })
}

// Declared after callback state; teardown runs before state goes out of scope.
struct Registration {
    tap: CFRetained<CFMachPort>,
    source: CFRetained<CFRunLoopSource>,
    loop_: CFRetained<CFRunLoop>,
}
impl Drop for Registration {
    fn drop(&mut self) {
        CGEvent::tap_enable(&self.tap, false);
        self.loop_
            .remove_source(Some(&self.source), unsafe { kCFRunLoopDefaultMode });
        self.source.invalidate();
        self.tap.invalidate();
    }
}

/// Returns whether the tap was successfully enabled and ended by explicit
/// shutdown. Disabled or failed taps are never automatically rearmed.
pub(crate) fn run(
    active: &AtomicBool,
    dispatch: &dyn Fn(u16, u64) -> bool,
    ready: impl FnOnce(bool),
    listen_only: bool,
) -> bool {
    let state = State {
        active,
        dispatch,
        listen_only,
        disabled: Cell::new(false),
        policy: RefCell::new(TapPolicy::default()),
    };
    let mask = (1u64 << CGEventType::KeyDown.0) | (1u64 << CGEventType::KeyUp.0);
    let options = if listen_only {
        CGEventTapOptions::ListenOnly
    } else {
        CGEventTapOptions::Default
    };
    // SAFETY: the state address remains stable for the synchronous ownership
    // interval; callback does not retain events or create any new events.
    let raw = unsafe {
        CGEventTapCreate(
            CGEventTapLocation::SessionEventTap,
            CGEventTapPlacement::HeadInsertEventTap,
            options,
            mask,
            callback,
            (&state as *const State<'_>).cast_mut().cast(),
        )
    };
    let Some(raw) = NonNull::new(raw) else {
        ready(false);
        return false;
    };
    // Create rule transfers +1 ownership; no other CF wrapper owns this pointer.
    let tap = unsafe { CFRetained::from_raw(raw) };
    let Some(source) = CFMachPort::new_run_loop_source(None, Some(&tap), 0) else {
        tap.invalidate();
        ready(false);
        return false;
    };
    let Some(loop_) = CFRunLoop::current() else {
        source.invalidate();
        tap.invalidate();
        ready(false);
        return false;
    };
    // SAFETY: Apple's static default run loop mode is process lifetime.
    let mode = unsafe { kCFRunLoopDefaultMode };
    let registration = Registration { tap, source, loop_ };
    registration
        .loop_
        .add_source(Some(&registration.source), mode);
    CGEvent::tap_enable(&registration.tap, true);
    let enabled = CGEvent::tap_is_enabled(&registration.tap);
    ready(enabled);
    let mut finished = enabled;
    let mut permission_checked = std::time::Instant::now();
    let mut input_granted = crate::keyboard::input_permission();
    while active.load(Ordering::Acquire)
        && !state.disabled.get()
        && CGEvent::tap_is_enabled(&registration.tap)
    {
        // Poll secure-input state even when the OS delivers no key events.
        if !listen_only && crate::secure_input_active() {
            state.policy.borrow_mut().clear();
        }
        if permission_checked.elapsed() >= std::time::Duration::from_millis(250) {
            permission_checked = std::time::Instant::now();
            let input_now = crate::keyboard::input_permission();
            if (input_granted && !input_now) || !xa11y_macos::reader_accessibility_trusted() {
                finished = false;
                break;
            }
            input_granted = input_now;
        }
        let result = CFRunLoop::run_in_mode(mode, 0.05, true);
        if matches!(
            result,
            CFRunLoopRunResult::Finished | CFRunLoopRunResult::Stopped
        ) {
            finished = false;
            break;
        }
    }
    drop(registration);
    finished && !state.disabled.get() && !active.load(Ordering::Acquire)
}

/// Passive migration entry point. The callback returns the original event
/// without examining fields. No legacy dispatch can be supplied by a caller.
pub(crate) fn run_passive(active: &AtomicBool, ready: impl FnOnce(bool)) -> bool {
    run(active, &|_, _| false, ready, true)
}

/// Permission-gated lab probe. Listen-only and deliberately ignores all event
/// content; no input injection, suppression, logging or global key capture.
pub(crate) fn lifecycle_smoke() -> bool {
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    let active = Arc::new(AtomicBool::new(true));
    let worker_active = Arc::clone(&active);
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let worker = std::thread::spawn(move || {
        run_passive(&worker_active, |ok| {
            let _ = tx.send(ok);
        })
    });
    let ready = rx.recv_timeout(Duration::from_secs(2)) == Ok(true);
    if ready {
        std::thread::sleep(Duration::from_millis(120));
    }
    active.store(false, Ordering::Release);
    let deadline = Instant::now() + Duration::from_secs(1);
    while !worker.is_finished() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    // Any stuck worker owns its state and is listen-only; the CLI exits
    // with failure rather than hanging or declaring shutdown successful.
    worker.is_finished() && worker.join().is_ok_and(|ended| ready && ended)
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_core_graphics::CGEventFlags;

    #[test]
    fn native_event_fields_and_pairing_without_posting_input() -> Result<(), &'static str> {
        let active = AtomicBool::new(true);
        let calls = Cell::new(0);
        let dispatch = |code, flags| {
            calls.set(calls.get() + 1);
            crate::commands::Command::from_native(code, flags)
                == Some(crate::commands::Command::Focus)
        };
        let state = State {
            active: &active,
            dispatch: &dispatch,
            listen_only: false,
            disabled: Cell::new(false),
            policy: RefCell::new(TapPolicy::default()),
        };
        // Generic CGEventCreate does not promise keyboard-specific fields.
        // Use actual keyboard events, never post them into the desktop.
        let down = CGEvent::new_keyboard_event(None, 48, true).ok_or("synthetic key down")?;
        let up = CGEvent::new_keyboard_event(None, 48, false).ok_or("synthetic key up")?;
        let flags = CGEventFlags::MaskShift | CGEventFlags::MaskControl | CGEventFlags::MaskCommand;
        CGEvent::set_flags(Some(&down), flags);
        CGEvent::set_integer_value_field(Some(&down), CGEventField::KeyboardEventAutorepeat, 0);
        assert_eq!(
            CGEvent::integer_value_field(Some(&down), CGEventField::KeyboardEventKeycode),
            48
        );
        assert_eq!(
            CGEvent::integer_value_field(Some(&up), CGEventField::KeyboardEventKeycode),
            48
        );
        assert_eq!(
            CGEvent::integer_value_field(Some(&down), CGEventField::KeyboardEventAutorepeat),
            0
        );
        assert_eq!(
            crate::commands::Command::from_native(48, CGEvent::flags(Some(&down)).bits()),
            Some(crate::commands::Command::Focus)
        );
        assert!(handle_event(
            &state,
            CGEventType::KeyDown,
            Some(&down),
            false
        ));
        assert!(handle_event(&state, CGEventType::KeyUp, Some(&up), false));
        assert_eq!(calls.get(), 1);
        assert!(handle_event(
            &state,
            CGEventType::KeyDown,
            Some(&down),
            false
        ));
        assert!(!handle_event(
            &state,
            CGEventType::KeyDown,
            Some(&down),
            true
        ));
        assert!(!handle_event(&state, CGEventType::KeyUp, Some(&up), false));
        assert_eq!(calls.get(), 2);
        let ordinary =
            CGEvent::new_keyboard_event(None, 2, true).ok_or("synthetic ordinary key")?;
        assert!(!handle_event(
            &state,
            CGEventType::KeyDown,
            Some(&ordinary),
            false
        ));
        assert_eq!(calls.get(), 2);
        Ok(())
    }

    #[test]
    fn disabled_notification_needs_no_event() {
        let active = AtomicBool::new(true);
        let state = State {
            active: &active,
            dispatch: &|_, _| false,
            listen_only: false,
            disabled: Cell::new(false),
            policy: RefCell::new(TapPolicy::default()),
        };
        let result = unsafe {
            callback(
                std::ptr::null_mut(),
                CGEventType::TapDisabledByTimeout,
                std::ptr::null_mut(),
                (&state as *const State<'_>).cast_mut().cast(),
            )
        };
        assert!(result.is_null());
        assert!(state.disabled.get());
    }
}
