//! A bounded command dispatcher. Native edit observation is opt-in, never consumed.
use crate::commands::{passive_edit, Command};
use okur_core::input::KeyEvent;
use okur_runtime::host::{ExitReason, ExitSender};
use okur_runtime::{HookCallback, KeyboardHook, RuntimeError};
use std::ffi::c_void;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc, Arc,
};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

extern "C" {
    fn aa_input_permission() -> bool;
    fn aa_run_tap(
        context: *mut c_void,
        key: extern "C" fn(*mut c_void, u16, u64) -> bool,
        running: extern "C" fn(*mut c_void) -> bool,
        ready: extern "C" fn(*mut c_void, bool),
    );
}
pub fn input_permission() -> bool {
    unsafe { aa_input_permission() }
}

enum Dispatch {
    Explicit(Command, u64),
    Passive(KeyEvent, u64),
}
struct Context {
    active: Arc<AtomicBool>,
    fresh: Arc<AtomicBool>,
    epoch: Arc<AtomicU64>,
    commands: mpsc::SyncSender<Dispatch>,
    ready: mpsc::SyncSender<bool>,
    exit: ExitSender,
}
extern "C" fn running(context: *mut c_void) -> bool {
    unsafe { &*context.cast::<Context>() }
        .active
        .load(Ordering::Acquire)
}
extern "C" fn ready(context: *mut c_void, ok: bool) {
    let ctx = unsafe { &*context.cast::<Context>() };
    let _ = ctx.ready.try_send(ok);
}
extern "C" fn key(context: *mut c_void, code: u16, flags: u64) -> bool {
    let ctx = unsafe { &*context.cast::<Context>() };
    if !ctx.active.load(Ordering::Acquire) {
        return false;
    }
    let epoch = ctx.epoch.load(Ordering::Acquire);
    match Command::from_native(code, flags) {
        Some(Command::Exit) => {
            ctx.active.store(false, Ordering::Release);
            ctx.exit.send(ExitReason::Interrupted);
            true
        }
        Some(command)
            if command == Command::Silence
                || (ctx.fresh.load(Ordering::Acquire) && (!command.needs_text() || epoch != 0)) =>
        {
            ctx.commands
                .try_send(Dispatch::Explicit(command, epoch))
                .is_ok()
        }
        None if epoch != 0 => {
            if let Some(event) = passive_edit(code, flags) {
                let _ = ctx.commands.try_send(Dispatch::Passive(event, epoch));
            }
            false
        }
        _ => false,
    }
}

pub struct MacKeyboard {
    active: Arc<AtomicBool>,
    fresh: Arc<AtomicBool>,
    epoch: Arc<AtomicU64>,
    tap: Option<JoinHandle<()>>,
    dispatch: Option<JoinHandle<()>>,
    exit: ExitSender,
}
impl MacKeyboard {
    pub fn new(exit: ExitSender, fresh: Arc<AtomicBool>, epoch: Arc<AtomicU64>) -> Self {
        Self {
            active: Arc::new(AtomicBool::new(false)),
            fresh,
            epoch,
            tap: None,
            dispatch: None,
            exit,
        }
    }
}
impl KeyboardHook for MacKeyboard {
    fn start(&mut self, mut callback: HookCallback) -> Result<(), RuntimeError> {
        self.stop()?;
        self.active = Arc::new(AtomicBool::new(true));
        let (commands, received) = mpsc::sync_channel(8);
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let active = Arc::clone(&self.active);
        let exit = self.exit.clone();
        let epoch = Arc::clone(&self.epoch);
        let fresh = Arc::clone(&self.fresh);
        self.dispatch = Some(std::thread::spawn(move || {
            let clock = Instant::now();
            while active.load(Ordering::Acquire) {
                let Ok(command) = received.recv_timeout(Duration::from_millis(50)) else {
                    continue;
                };
                if !active.load(Ordering::Acquire) {
                    break;
                }
                let mut event = match command {
                    Dispatch::Explicit(command, captured) => {
                        if command.needs_text()
                            && (captured == 0 || epoch.load(Ordering::Acquire) != captured)
                        {
                            continue;
                        }
                        if command != Command::Silence && !fresh.load(Ordering::Acquire) {
                            continue;
                        }
                        let Some(event) = command.engine_key() else {
                            continue;
                        };
                        event
                    }
                    Dispatch::Passive(event, captured) => {
                        if captured == 0 || epoch.load(Ordering::Acquire) != captured {
                            continue;
                        }
                        event
                    }
                };
                event.time_ms = u64::try_from(clock.elapsed().as_millis()).unwrap_or(u64::MAX);
                let _ = callback(event.clone());
                event.is_down = false;
                let _ = callback(event);
            }
        }));
        let active = Arc::clone(&self.active);
        let fresh = Arc::clone(&self.fresh);
        let epoch = Arc::clone(&self.epoch);
        self.tap = Some(std::thread::spawn(move || {
            let mut context = Context {
                active: Arc::clone(&active),
                fresh,
                epoch,
                commands,
                ready: ready_tx,
                exit,
            };
            unsafe { aa_run_tap((&mut context as *mut Context).cast(), key, running, ready) };
            if active.swap(false, Ordering::AcqRel) {
                context.exit.send(ExitReason::Interrupted);
            }
        }));
        if ready_rx.recv_timeout(Duration::from_secs(2)) != Ok(true) {
            self.stop()?;
            return Err(RuntimeError::Hook(
                "Cannot create macOS session event tap; check Input Monitoring and Accessibility"
                    .into(),
            ));
        }
        Ok(())
    }
    fn stop(&mut self) -> Result<(), RuntimeError> {
        self.active.store(false, Ordering::Release);
        for worker in [self.tap.take(), self.dispatch.take()]
            .into_iter()
            .flatten()
        {
            let deadline = Instant::now() + Duration::from_millis(300);
            while !worker.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            if worker.is_finished() {
                let _ = worker.join();
            }
        }
        Ok(())
    }
    fn is_active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
}
impl Drop for MacKeyboard {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
