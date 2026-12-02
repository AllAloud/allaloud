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
        println!("Experimental AllAloud for macOS. Control+Command+Shift+Tab reads focus; T reads title; Space stops speech; Escape stops AllAloud. Terminal Ctrl+C is an independent stop.");
        Some(Self { exit: None })
    }
    pub fn serve(&mut self, exits: &Exits, _console: bool) {
        self.exit = Some(exits.sender());
        use tokio::signal::unix::SignalKind;
        for kind in [SignalKind::terminate(), SignalKind::hangup()] {
            let exit = exits.sender();
            tokio::spawn(async move {
                if let Ok(mut signal) = tokio::signal::unix::signal(kind) {
                    if signal.recv().await.is_some() {
                        exit.send(ExitReason::Interrupted);
                    }
                }
            });
        }
    }
    pub fn platform(&mut self, _event_trace: Option<String>) -> Platform {
        let Some(exit) = self.exit.take() else {
            crate::run::fail(true, "Mac lifecycle not initialized");
        };
        let fresh = Arc::new(std::sync::atomic::AtomicBool::new(false));
        Platform {
            keyboard_hook: Box::new(okur_macos::keyboard::MacKeyboard::new(
                exit.clone(),
                Arc::clone(&fresh),
            )),
            event_source: Box::new(okur_macos::events::MacEvents::new(exit.clone(), fresh)),
            synthesizers: Arc::new(okur_macos::speech::MacSynthesizers { exit: Some(exit) }),
            ui_spawner: Box::new(NoUi),
            actions: None,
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
