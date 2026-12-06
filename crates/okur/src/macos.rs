//! macOS startup, permissions and lifecycle around the shared Rust host.
use crate::startup::StartKind;
use okur_runtime::host::{ExitReason, ExitSender, Exits, Platform};
use std::sync::Arc;

pub const LOG_TARGETS: &[&str] = &["okur_macos", "okur"];
pub fn init() {}

pub fn synthesizer_named(name: &str) -> Result<okur_core::settings::Synthesizer, String> {
    use okur_core::settings::Synthesizer;
    match name.to_ascii_lowercase().as_str() {
        "auto" | "avspeech" => Ok(Synthesizer::Auto),
        "no-speech" | "none" => Ok(Synthesizer::NoSpeech),
        _ => Err(format!(
            "Unknown macOS speech engine {name:?}; use auto or no-speech"
        )),
    }
}
pub fn synthesizers() -> Arc<dyn okur_runtime::SynthesizerFactory> {
    Arc::new(okur_macos::speech::MacSynthesizers::default())
}

pub fn doctor() -> bool {
    let ax = okur_macos::reader_accessibility_trusted();
    let keyboard = okur_macos::keyboard::input_permission();
    println!(
        "Accessibility: {}",
        if ax { "granted" } else { "not granted" }
    );
    println!(
        "Input Monitoring: {}",
        if keyboard { "granted" } else { "not granted" }
    );
    if !ax {
        println!("Use System Settings > Privacy & Security > Accessibility. Grant access to the launching terminal or AllAloud as macOS requests, then restart it.");
    }
    if !keyboard {
        println!("Input Monitoring preflight is negative. If the event tap cannot start, review Input Monitoring in Privacy & Security. Do not grant additional access unnecessarily.");
    }
    if !(ax && keyboard) {
        println!("Keep VoiceOver or your regular reader available. No settings are changed automatically.");
    }
    ax
}

pub struct System {
    exit: Option<ExitSender>,
}
impl System {
    pub fn start(_kind: StartKind, console: bool) -> Option<Self> {
        if !doctor() {
            crate::run::fail(
                console,
                "AllAloud needs Accessibility permission; no hook was installed.",
            );
        }
        println!("Experimental AllAloud for macOS: passive keyboard mode, no intercepted commands. Keep VoiceOver available. Terminal Ctrl+C is an independent stop.");
        Some(Self { exit: None })
    }
    pub fn serve(&mut self, exits: &Exits, _console: bool) -> Result<(), String> {
        use tokio::signal::unix::{signal, SignalKind};
        // Register both independent stop signals synchronously before the
        // host starts acquisition or the keyboard tap. Do not report success
        // when a required signal listener could not be installed.
        let mut terminate = signal(SignalKind::terminate()).map_err(|e| e.to_string())?;
        let mut hangup = signal(SignalKind::hangup()).map_err(|e| e.to_string())?;
        let exit = exits.sender();
        tokio::spawn(async move {
            tokio::select! {
                _ = terminate.recv() => exit.send(ExitReason::Interrupted),
                _ = hangup.recv() => exit.send(ExitReason::Interrupted),
            }
        });
        self.exit = Some(exits.sender());
        Ok(())
    }
    pub fn platform(&mut self, _event_trace: Option<String>) -> Platform {
        let Some(exit) = self.exit.take() else {
            crate::run::fail(true, "Mac lifecycle not initialized");
        };
        // Explicit native synthetic qualification only. Never fall back to
        // compatibility acquisition or output when this selector is present.
        if let Some(value) = std::env::var_os("ALLALOUD_MAC_TYPED_FIXTURE_PID") {
            let Some(pid) = value
                .to_str()
                .and_then(|value| value.parse::<i32>().ok())
                .filter(|pid| okur_macos::lab_fixture_allowed(*pid))
            else {
                crate::run::fail(true, "Invalid typed AX fixture target");
            };
            return Platform {
                keyboard_hook: Box::new(okur_macos::keyboard::MacKeyboard::new(
                    exit.clone(),
                    Arc::new(std::sync::atomic::AtomicBool::new(false)),
                    Arc::new(std::sync::atomic::AtomicU64::new(0)),
                )),
                event_source: Box::new(okur_macos::typed_focus::TypedFixtureEvents::new(pid, exit)),
                synthesizers: Arc::new(FixtureSilence),
                ui_spawner: Box::new(NoUi),
                actions: None,
                clock: None,
                sounds: None,
                start_options: None,
            };
        }
        let fresh = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let epoch = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let window = Arc::new(okur_macos::window::WindowRequests::default());
        let (requests, receiver) = std::sync::mpsc::sync_channel(8);
        let text_pilot = std::env::var("ALLALOUD_MAC_TEXT_PILOT").as_deref() == Ok("1");
        Platform {
            keyboard_hook: Box::new(okur_macos::keyboard::MacKeyboard::new(
                exit.clone(),
                Arc::clone(&fresh),
                Arc::clone(&epoch),
            )),
            event_source: Box::new(okur_macos::events::MacEvents::new(
                exit.clone(),
                fresh,
                Arc::clone(&epoch),
                receiver,
                text_pilot,
                Arc::clone(&window),
            )),
            synthesizers: Arc::new(okur_macos::speech::MacSynthesizers { exit: Some(exit) }),
            ui_spawner: Box::new(NoUi),
            actions: Some(Box::new(move |_sink| {
                Box::new(okur_macos::actions::MacActions {
                    requests,
                    epoch,
                    window,
                }) as Box<dyn okur_core::actions::ApplicationActions>
            })),
            clock: None,
            sounds: None,
            start_options: None,
        }
    }
    pub fn stop(&mut self) {}
}

// No settings wizard or platform-specific dialogs until a native UI is validated.
struct NoUi;
impl okur_runtime::ui_host::UiSpawner for NoUi {
    fn spawn(&self, _program: &std::path::Path) -> Option<okur_runtime::ui_host::UiProcess> {
        None
    }
}

// A fixture cannot accidentally select an audible legacy modality.
struct FixtureSilence;
impl okur_runtime::SynthesizerFactory for FixtureSilence {
    fn make(
        &self,
        kind: okur_core::settings::Synthesizer,
    ) -> Result<Box<dyn okur_runtime::TtsEngine>, okur_runtime::TtsError> {
        if kind == okur_core::settings::Synthesizer::NoSpeech {
            Ok(Box::new(okur_runtime::NoSpeechEngine::new()))
        } else {
            Err(okur_runtime::TtsError::Unsupported(
                "Typed fixture requires no-speech".into(),
            ))
        }
    }
}
