//! AllAloud's start on Windows, around the neutral run ([`crate::run`]), as
//! `docs/references/startup-and-secure-screens-proposal.md`, §5.6 has it: one copy per desktop
//! (an automatic start steps aside for a copy already running, a manual start replaces it), a
//! control pipe through which it is asked to quit, the system's screen-reader flag raised while
//! it runs, last in Windows' shutdown order, and a hidden window that hears the session end.
//! The platform is Windows' driver, allaloud-windows.

use std::sync::Mutex;

use allaloud_runtime::host::{ExitReason, ExitSender, Exits, Platform};

use crate::startup::{self, StartFacts, StartKind};

/// The crates whose logs are the screen reader's, besides the runtime's and the engine's.
pub const LOG_TARGETS: &[&str] = &["allaloud_windows", "allaloud"];

/// What the process sets once, before anything else: DPI awareness.
pub fn init() {
    allaloud_windows::init();
}

/// The synthesizer an option names (auto, onecore, sapi5, no-speech).
pub fn synthesizer_named(name: &str) -> Result<allaloud_core::settings::Synthesizer, String> {
    allaloud_windows::synthesizer_named(name)
}

/// Windows' synthesizers, for `allaloud voices`.
pub fn synthesizers() -> std::sync::Arc<dyn allaloud_runtime::SynthesizerFactory> {
    std::sync::Arc::new(allaloud_windows::WindowsSynthesizers)
}

/// What AllAloud holds on Windows while it runs, let go as it stops.
pub struct System {
    /// Settings Center's start options, handed to the platform.
    start_options: Option<allaloud_windows::start_options::RegistryStartOptions>,
    instance_lock: Option<allaloud_windows::instance::InstanceLock>,
    control: Option<allaloud_windows::instance::ControlServer>,
    emergency: Option<allaloud_windows::instance::EmergencyStop>,
    session_end: Option<allaloud_windows::process::EndSessionWatcher>,
    /// Told when the exit path is over, for the session's end to let Windows go on.
    ended: Option<std::sync::mpsc::Sender<()>>,
    screen_reader_flag: Option<allaloud_windows::process::ScreenReaderFlag>,
}

impl System {
    /// Whether this start goes on: the sign-in start only as the user, or the machine, chose;
    /// this desktop taken for the screen reader. None says why it ends, without a sound.
    pub fn start(start: StartKind, console: bool) -> Option<Self> {
        let start_options = allaloud_windows::start_options::RegistryStartOptions::system();
        if start == StartKind::SignIn && !start_options.starts_after_sign_in() {
            let why = startup::SilentExit::NotAfterSignIn;
            tracing::info!(reason = why.describe(), "not started");
            if console {
                eprintln!("AllAloud does not start: {}.", why.describe());
            }
            return None;
        }
        let instance_lock = match take_desktop(start) {
            Ok(lock) => lock,
            Err(why) => {
                if console {
                    eprintln!("AllAloud does not start: {}.", why.describe());
                }
                return None;
            }
        };
        allaloud_windows::process::shut_down_last();
        Some(Self {
            start_options: Some(start_options),
            instance_lock: Some(instance_lock),
            control: None,
            emergency: None,
            session_end: None,
            ended: None,
            screen_reader_flag: None,
        })
    }

    /// The control pipe, the session's end, the elevation note and the screen-reader flag,
    /// for the run whose exits are `exits`.
    pub fn serve(&mut self, exits: &Exits, console: bool) {
        // The control pipe: `quit` from the installer, `allaloud quit`, or a copy taking over.
        let Some(session) = allaloud_windows::desktop::session_id() else {
            crate::run::fail(console, "Cannot identify the current Windows session.");
        };
        let Some(desktop) =
            allaloud_windows::desktop::thread_desktop().filter(|name| !name.is_empty())
        else {
            crate::run::fail(console, "Cannot identify the current Windows desktop.");
        };
        // An independent stop endpoint must exist before installing any reader hooks.
        // If creation fails, do not raise the screen-reader flag or start the runtime.
        self.emergency = Some(
            serve_emergency(&desktop, &exits.sender()).unwrap_or_else(|error| {
                crate::run::fail(
                    console,
                    &format!("Cannot establish emergency stop: {error}"),
                )
            }),
        );
        let status = crate::control::Status::of_this_process(session, &desktop);
        self.control = serve_control(session, &desktop, &status, &exits.sender());
        // Windows ending the session: the window's thread waits, briefly, for the exit path,
        // since Windows may end the process once it returns.
        let (ended_tx, ended_rx) = std::sync::mpsc::channel::<()>();
        let ended_rx = Mutex::new(ended_rx);
        let session_exit = exits.sender();
        self.session_end =
            allaloud_windows::process::EndSessionWatcher::start(Box::new(move || {
                session_exit.send(ExitReason::EndSession);
                if let Ok(ended) = ended_rx.lock() {
                    let _ = ended.recv_timeout(std::time::Duration::from_secs(3));
                }
            }));
        self.ended = Some(ended_tx);
        if self.session_end.is_none() {
            tracing::warn!("no window hears the session end");
        }
        // An application running as administrator shows nothing to an AllAloud below High
        // integrity (Windows Settings' Rename dialog); JAWS runs elevated, the installed AllAloud
        // with UI Access.
        if !allaloud_windows::elevation::reads_elevated_windows() {
            let note = "AllAloud is not running as administrator: windows of applications \
                        that are (Settings' \"Rename this PC\", an elevated terminal) cannot \
                        be read. Start AllAloud from an administrator terminal to read them.";
            if console {
                println!("[AllAloud] {note}");
            }
            tracing::warn!("{note}");
        }
        // Applications that adapt to a screen reader know one runs.
        self.screen_reader_flag = Some(allaloud_windows::process::ScreenReaderFlag::raise());
    }

    /// Windows' own: the low-level keyboard hook, WinEvents and UI Automation, OneCore's and
    /// SAPI 5's voices, allaloud-ui below UI Access when AllAloud has it, the application actions, Say
    /// System Time (Insert+F12) in the user's locale formats and a notification rule's sound.
    /// Windows' driver keeps no event trace of its own (`allaloud-lab trace` records one).
    pub fn platform(&mut self, _event_trace: Option<String>) -> Platform {
        Platform {
            keyboard_hook: Box::new(allaloud_windows::hook::windows::WindowsKeyboardHook::new()),
            event_source: Box::new(
                allaloud_windows::events::windows::WindowsAccessibilityEventListener::new(),
            ),
            synthesizers: synthesizers(),
            ui_spawner: Box::new(
                allaloud_windows::ui_spawner::WindowsUiSpawner::for_this_process(),
            ),
            actions: Some(Box::new(|events| {
                Box::new(allaloud_windows::actions::WindowsActions::start(Some(
                    events,
                )))
            })),
            clock: Some(Box::new(allaloud_windows::clock::WindowsClock)),
            sounds: Some(Box::new(allaloud_windows::sound::WindowsSounds)),
            start_options: self
                .start_options
                .take()
                .map(|options| Box::new(options) as Box<dyn allaloud_core::settings::StartOptions>),
        }
    }

    /// The flag lowered, the desktop let go, the session's end told the exit is over. The
    /// control pipe and the session's window stay until the process exits, which comes next.
    pub fn stop(&mut self) {
        drop(self.screen_reader_flag.take());
        drop(self.emergency.take());
        if let Some(lock) = self.instance_lock.take() {
            lock.release();
        }
        if let Some(ended) = self.ended.take() {
            let _ = ended.send(());
        }
    }
}

/// The former process may still be retiring. The independent endpoint is
/// required before allowing live activation. Only this process can be killed
/// by the watchdog; no pipe response or external process identity is used.
fn serve_emergency(
    desktop: &str,
    exit: &ExitSender,
) -> Result<allaloud_windows::instance::EmergencyStop, String> {
    let name = allaloud_windows::instance::stop_event_name(desktop);
    let mut last_error = String::new();
    for _ in 0..10 {
        let exit = exit.clone();
        match allaloud_windows::instance::EmergencyStop::start(
            &name,
            std::time::Duration::from_secs(12),
            move || {
                allaloud_windows::hook::windows::emergency_disable_interception();
                exit.send(ExitReason::ControlPipe);
            },
            allaloud_windows::process::emergency_terminate_self,
        ) {
            Ok(stop) => return Ok(stop),
            Err(error) => last_error = error,
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err(last_error)
}

/// Serves this desktop's control pipe. A copy this one replaced lets the desktop's lock go
/// moments before its process, and its pipe, are gone: the pipe is tried again for a second.
fn serve_control(
    session: u32,
    desktop: &str,
    status: &crate::control::Status,
    exit: &ExitSender,
) -> Option<allaloud_windows::instance::ControlServer> {
    let name = allaloud_windows::instance::pipe_name(session, desktop);
    let mut last_error = String::new();
    for _ in 0..10 {
        let (status, exit) = (status.clone(), exit.clone());
        match allaloud_windows::instance::ControlServer::start(
            &name,
            Box::new(move |line| {
                crate::control::answer(line, &status, &|| exit.send(ExitReason::ControlPipe))
            }),
        ) {
            Ok(server) => return Some(server),
            Err(e) => last_error = e,
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    tracing::warn!("no control pipe: {last_error}");
    None
}

/// Takes this desktop for the screen reader, or says why it ends without a sound.
fn take_desktop(
    start: StartKind,
) -> Result<allaloud_windows::instance::InstanceLock, startup::SilentExit> {
    let desktop = allaloud_windows::desktop::thread_desktop()
        .filter(|name| !name.is_empty())
        .ok_or(startup::SilentExit::SecureDesktop)?;
    let facts = StartFacts {
        kind: start,
        both_shifts_held: allaloud_windows::process::both_shifts_held(
            &allaloud_windows::process::SystemKeyState,
        ),
        secure_desktop: allaloud_windows::desktop::is_secure_desktop(&desktop),
        system_account: allaloud_windows::elevation::current()
            .sid
            .is_some_and(|sid| sid == "S-1-5-18"),
    };
    let taken = startup::preflight(&facts).and_then(|()| {
        startup::take_desktop(
            start,
            &mut crate::control::SystemInstances::for_this_desktop(),
        )
    });
    if let Err(why) = &taken {
        tracing::info!(?start, %desktop, "AllAloud does not start: {}", why.describe());
    }
    taken
}
