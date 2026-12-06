//! Isolated lab binary. The common runtime remains platform-neutral.
#[cfg(target_os = "macos")]
#[path = "../doc_p01_macos_fixture_adapter.rs"]
mod macos_fixture_adapter;
#[cfg(target_os = "macos")]
#[path = "../doc_p01_macos_native_fixture.rs"]
mod macos_native_fixture;

#[cfg(target_os = "macos")]
#[tokio::main]
async fn main() -> std::process::ExitCode {
    use okur_core::settings::{Settings, Synthesizer};
    use okur_core::settings_layers::SettingsLayers;
    use okur_core::{AomNode, Role, VirtualBuffer};
    use okur_runtime::host::{Config, ExitReason, Exits, Platform};
    use okur_runtime::ui_host::{UiProcess, UiSpawner};
    use std::sync::{
        atomic::{AtomicBool, AtomicU8, Ordering},
        Arc,
    };
    use std::time::Duration;

    struct NoUi;
    impl UiSpawner for NoUi {
        fn spawn(&self, _: &std::path::Path) -> Option<UiProcess> {
            None
        }
    }

    let status = Arc::new(AtomicU8::new(0));
    let joined = Arc::new(AtomicBool::new(false));
    let exits = Exits::new();
    let source =
        macos_native_fixture::FixtureSource::new(exits.sender(), status.clone(), joined.clone());
    let platform = Platform {
        // No OS event hook and no input injection. The actual host creates
        // and owns its normal bounded ingress and document ledger.
        keyboard_hook: Box::new(okur_runtime::MockKeyboardHook::new()),
        event_source: Box::new(source),
        synthesizers: Arc::new(okur_runtime::SilentSynthesizers),
        ui_spawner: Box::new(NoUi),
        actions: None,
        clock: None,
        sounds: None,
        start_options: None,
    };
    let mut settings = Settings::default();
    settings.voice.synthesizer = Synthesizer::NoSpeech;
    let config = Config {
        layers: SettingsLayers::with_global(&settings),
        settings,
        settings_folder: None,
        first_start: false,
        speech_log: None,
        buffer: VirtualBuffer::from_aom(&AomNode::new(0, Role::Document)),
        is_fixture: false,
        console: false,
    };
    let outcome = tokio::time::timeout(
        Duration::from_secs(25),
        okur_runtime::host::run(platform, config, exits),
    )
    .await;
    let completion = status.load(Ordering::Acquire);
    if joined.load(Ordering::Acquire)
        && ((matches!(outcome, Ok(Ok(ExitReason::Interrupted))) && completion == 1)
            || (matches!(outcome, Ok(Ok(ExitReason::RuntimeFault))) && completion == 3))
    {
        std::process::ExitCode::SUCCESS
    } else {
        eprintln!(
            "DOC-P01 isolated host did not complete normally: {outcome:?}; joined={}",
            joined.load(Ordering::Acquire)
        );
        std::process::ExitCode::FAILURE
    }
}

#[cfg(not(target_os = "macos"))]
fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(77)
}
