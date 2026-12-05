//! Passive shared input ownership and separately selectable historical rollback.
//! The migrated path never dispatches a legacy callback or suppresses input.
use crate::commands::{passive_edit, Command};
use okur_core::input::KeyEvent;
use okur_runtime::command_admission::InputOwner;
use okur_runtime::hook::SharedHookMode;
use okur_runtime::host::{ExitReason, ExitSender};
use okur_runtime::{HookCallback, KeyboardHook, RuntimeError};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc, Arc,
};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub fn input_permission() -> bool {
    objc2_core_graphics::CGPreflightListenEventAccess()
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
fn key(ctx: &Context, code: u16, flags: u64) -> bool {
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

/// Historical pilot path. Never selected as a fallback by the shared adapter.
/// Physical interception remains unqualified; use the separately reviewed
/// pilot revision for rollback rather than enabling it in the migrated host.
pub struct LegacyMacKeyboard {
    active: Arc<AtomicBool>,
    fresh: Arc<AtomicBool>,
    epoch: Arc<AtomicU64>,
    tap: Option<JoinHandle<()>>,
    dispatch: Option<JoinHandle<()>>,
    exit: ExitSender,
}
impl LegacyMacKeyboard {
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
impl KeyboardHook for LegacyMacKeyboard {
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
            let context = Context {
                active: Arc::clone(&active),
                fresh,
                epoch,
                commands,
                ready: ready_tx,
                exit,
            };
            let _ = crate::tap::run(
                &active,
                &|code, flags| key(&context, code, flags),
                |ok| {
                    let _ = context.ready.try_send(ok);
                },
                false,
            );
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
        let mut clean = true;
        for slot in [&mut self.tap, &mut self.dispatch] {
            let Some(worker) = slot.take() else {
                continue;
            };
            let deadline = Instant::now() + Duration::from_millis(300);
            while !worker.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            if worker.is_finished() {
                clean &= worker.join().is_ok();
            } else {
                // Keep ownership and refuse a subsequent start until the old
                // worker has stopped. Do not silently report successful teardown.
                *slot = Some(worker);
                clean = false;
            }
        }
        if clean {
            Ok(())
        } else {
            Err(RuntimeError::Hook(
                "macOS keyboard worker did not shut down cleanly".into(),
            ))
        }
    }
    fn is_active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
}
impl Drop for LegacyMacKeyboard {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

/// The default macOS hook starts in the shared Passive mode. The owner
/// is transferred to the native tap thread, but no key fields are read
/// or offered until native provenance and witness preparation are qualified.
pub struct MacKeyboard {
    active: Arc<AtomicBool>,
    tap: Option<JoinHandle<()>>,
    exit: ExitSender,
}

impl MacKeyboard {
    // Preserve the pilot constructor signature pending D0's shared host
    // reconciliation. Legacy freshness and epoch are not input authority.
    pub fn new(exit: ExitSender, _fresh: Arc<AtomicBool>, _epoch: Arc<AtomicU64>) -> Self {
        Self {
            active: Arc::new(AtomicBool::new(false)),
            tap: None,
            exit,
        }
    }
}

impl KeyboardHook for MacKeyboard {
    fn start(&mut self, _callback: HookCallback) -> Result<(), RuntimeError> {
        Err(RuntimeError::Hook(
            "macOS migrated hook requires shared passive input ownership".into(),
        ))
    }

    fn supports_shared_admission(&self) -> bool {
        true
    }

    fn shared_hook_mode(&self) -> SharedHookMode {
        SharedHookMode::Passive
    }

    fn start_shared(&mut self, owner: InputOwner) -> Result<(), RuntimeError> {
        self.stop()?;
        self.active = Arc::new(AtomicBool::new(true));
        let active = Arc::clone(&self.active);
        let exit = self.exit.clone();
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        self.tap = Some(std::thread::spawn(move || {
            // The exclusive shared owner lives on the actual tap thread.
            // Listen-only returns the original event before reading any fields.
            // No semantic callback, local command queue or owned pairing.
            let clean = crate::tap::run_passive(&active, |ok| {
                let _ = ready_tx.try_send(ok);
            });
            let unexpected = active.swap(false, Ordering::AcqRel);
            if !clean || unexpected {
                owner.emergency_stop();
                exit.send(ExitReason::RuntimeFault);
            }
            drop(owner);
        }));
        if ready_rx.recv_timeout(Duration::from_secs(2)) != Ok(true) {
            self.stop()?;
            return Err(RuntimeError::Hook(
                "Cannot create passive macOS event tap; check native permissions".into(),
            ));
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<(), RuntimeError> {
        self.active.store(false, Ordering::Release);
        if let Some(worker) = self.tap.take() {
            let deadline = Instant::now() + Duration::from_millis(300);
            while !worker.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            if !worker.is_finished() {
                self.tap = Some(worker);
                return Err(RuntimeError::Hook(
                    "Passive macOS event tap removal not confirmed".into(),
                ));
            }
            if worker.join().is_err() {
                return Err(RuntimeError::Hook(
                    "Passive macOS event tap worker failed".into(),
                ));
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

#[cfg(test)]
mod shared_tests {
    use super::*;
    use okur_runtime::host::Exits;

    #[test]
    fn default_hook_is_passive_and_rejects_legacy_dispatch() {
        let mut hook = MacKeyboard::new(
            Exits::new().sender(),
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicU64::new(0)),
        );
        assert!(hook.supports_shared_admission());
        assert_eq!(hook.shared_hook_mode(), SharedHookMode::Passive);
        assert!(hook
            .start(Box::new(|_| okur_core::input::KeyAction::PassThrough))
            .is_err());
        assert!(!hook.is_active());
        assert!(hook.stop().is_ok());
    }
}
