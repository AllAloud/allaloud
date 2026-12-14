//! The live screen reader, on every system Okur has a driver for: `okur run` runs it, and on
//! Windows `okur-sr.exe` too. What is the same everywhere is here: the settings folder and its
//! layers with the run's options over them, the speech log, a fixture, and the runtime's
//! `okur_runtime::host::run`, which is the screen reader itself, from its speech to its last
//! words. What a system adds around it is its module's [`System`]: on Windows
//! ([`crate::windows`]) one copy per desktop, the control pipe, the screen-reader flag and the
//! session's end (`docs/references/startup-and-secure-screens-proposal.md`, §5.6); on Linux
//! ([`crate::linux`]) the X11 keyboard, the desktop's AT-SPI events and speech-dispatcher. Every
//! way out goes down one exit path ([`ExitReason`]).

use okur_core::{AomNode, Role, VirtualBuffer};
use okur_runtime::host::{say_to_console, Config, Exits};
use okur_runtime::SpeechLog;
use std::path::Path;

pub use okur_runtime::host::ExitReason;

use crate::startup::StartKind;
use crate::system::{self, System};

/// `okur run`'s options that change a setting for the run.
#[derive(Debug, Clone, Default)]
pub struct RunOptions {
    pub engine: Option<String>,
    pub voice: Option<String>,
    /// Portable beta session override: do not inherit another provider's voice identities.
    pub reset_voice_identity: bool,
    pub rate: Option<i32>,
    pub volume: Option<u16>,
    pub keyboard_layout: Option<String>,
    pub okur_key: Option<String>,
    pub live_region_whole_text: bool,
    pub typing_echo: Option<String>,
    /// Settings by name, "id=value" ("typing_echo=words"), as the settings table names them.
    pub set: Vec<String>,
}

impl RunOptions {
    /// Changes `settings` as the options ask; an error names an option's bad value.
    pub fn apply(self, settings: &mut okur_core::settings::Settings) -> Result<(), String> {
        use okur_core::settings::registry::set_named;
        use okur_core::settings::LiveRegionAppend;
        if self.reset_voice_identity {
            settings.voice.voice = None;
            settings.voice.profile = None;
            for context in okur_core::settings::VoiceContext::ALL {
                settings.voice.contexts.get_mut(context).voice = None;
            }
        }
        if let Some(engine) = self.engine {
            settings.voice.synthesizer = system::synthesizer_named(&engine)?;
        }
        if self.voice.is_some() {
            settings.voice.voice = self.voice;
        }
        if let Some(rate) = self.rate {
            settings.voice.rate = rate.clamp(-10, 10);
        }
        if let Some(volume) = self.volume {
            settings.voice.volume = volume.min(100);
        }
        if self.keyboard_layout.is_some() || self.okur_key.is_some() {
            let layout = match (&self.keyboard_layout, settings.keyboard.layout) {
                (Some(layout), _) => layout.clone(),
                (None, okur_core::settings::KeyboardLayout::Desktop) => "desktop".to_owned(),
                (None, okur_core::settings::KeyboardLayout::Laptop) => "laptop".to_owned(),
            };
            settings.keyboard = keyboard_settings(&layout, self.okur_key.as_deref())?;
        }
        if self.live_region_whole_text {
            settings.live_region_append = LiveRegionAppend::WholeText;
        }
        if let Some(echo) = self.typing_echo {
            set_named(settings, "typing_echo", &echo).map_err(|e| format!("--typing-echo: {e}"))?;
        }
        for named in self.set {
            let (id, value) = named
                .split_once('=')
                .ok_or_else(|| format!("--set takes id=value, not {named:?}"))?;
            set_named(settings, id.trim(), value).map_err(|e| format!("--set: {e}"))?;
        }
        Ok(())
    }
}

fn keyboard_settings(
    layout: &str,
    okur_key: Option<&str>,
) -> Result<okur_core::settings::KeyboardSettings, String> {
    use okur_core::settings::{KeyboardLayout, KeyboardSettings, OkurKey};
    let layout = match layout.to_ascii_lowercase().as_str() {
        "desktop" => KeyboardLayout::Desktop,
        "laptop" => KeyboardLayout::Laptop,
        other => {
            return Err(format!(
                "unknown keyboard layout {other:?} (desktop, laptop)"
            ))
        }
    };
    let mut settings = KeyboardSettings::for_layout(layout);
    if let Some(key) = okur_key {
        settings.okur_key = match key.to_ascii_lowercase().as_str() {
            "insert" => OkurKey::Insert,
            "capslock" => OkurKey::CapsLock,
            "scrolllock" => OkurKey::ScrollLock,
            other => {
                return Err(format!(
                    "unknown Okur key {other:?} (insert, capslock, scrolllock)"
                ))
            }
        };
    }
    Ok(settings)
}

/// Portable launcher policy. Initial defaults belong to the editable
/// global layer, not the higher-priority session layer. Recovery is
/// explicitly temporary; ordinary saved-profile startup adds no overrides.
#[derive(Debug, Clone)]
pub enum PortableStartup {
    Saved,
    SupervisedSaved,
    Fresh { voice: Option<String> },
    Safe,
}

/// Only an absent profile directory is new. Existing empty, unreadable,
/// recovered, or otherwise unusual profiles are never treated as permission
/// to replace user preferences or initiate first-run provisioning.
pub(crate) fn portable_profile_is_new(path: &Path) -> bool {
    matches!(std::fs::symlink_metadata(path), Err(error)
        if error.kind() == std::io::ErrorKind::NotFound)
}

// Exact disposable founder profile, not the ordinary user settings path.
// The supervisor must additionally verify the fresh private directory and
// retain its provenance. This check does not grant launch authority.
#[cfg(any(test, windows))]
const SUPERVISED_PROFILE: &str = include_str!("supervised-portable-profile.toml");

#[cfg(any(test, windows))]
pub(crate) fn supervised_profile_directory(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    let Ok(directory) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if !directory.file_type().is_dir() || !supervised_plain_metadata(&directory) {
        return false;
    }
    let Ok(mut entries) = std::fs::read_dir(path) else {
        return false;
    };
    let Some(Ok(entry)) = entries.next() else {
        return false;
    };
    if entries.next().is_some()
        || entry.file_name() != "settings.toml"
        || !entry.file_type().is_ok_and(|kind| kind.is_file())
    {
        return false;
    }
    let Ok(metadata) = entry.metadata() else {
        return false;
    };
    supervised_plain_metadata(&metadata)
        && metadata.len() == SUPERVISED_PROFILE.len() as u64
        && std::fs::read(entry.path()).is_ok_and(|bytes| bytes == SUPERVISED_PROFILE.as_bytes())
}

#[cfg(any(test, windows))]
fn supervised_plain_metadata(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Includes directory junctions, not just ordinary symbolic links.
        metadata.file_attributes() & 0x400 == 0
    }
    #[cfg(not(windows))]
    {
        !metadata.file_type().is_symlink()
    }
}

fn supervised_profile_matches(layers: &okur_core::settings_layers::SettingsLayers) -> bool {
    use okur_core::settings::{Settings, Synthesizer};
    let mut expected = Settings::default();
    expected.voice.synthesizer = Synthesizer::Sapi5;
    expected.voice.voice = Some(r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Speech\Voices\TokenEnums\NaturalVoiceEnumerator\MicrosoftWindows.Voice.en-US.Aria.2".into());
    expected.voice.rate = 2;
    expected.voice.volume = 100;
    layers.applications.is_empty()
        && layers.sites.is_empty()
        && layers.until_focus_moves.is_empty()
        && layers.session.is_empty()
        && layers.resolve(None, None) == expected
}

impl PortableStartup {
    fn apply(self, layers: &mut okur_core::settings_layers::SettingsLayers, fresh: bool) {
        use okur_core::settings::{KeyboardLayout, KeyboardSettings, Synthesizer};
        use okur_core::settings_layers::Scope;
        use serde_json::{json, Value};
        // Never overlay a loaded profile, even if directory observation
        // raced with a newly created or removed settings file.
        let fresh = fresh && *layers == okur_core::settings_layers::SettingsLayers::default();
        match self {
            Self::Fresh { voice } if fresh => {
                let before = layers.resolve(None, None);
                let mut initial = before.clone();
                initial.voice.synthesizer = if voice.is_some() {
                    Synthesizer::Sapi5
                } else {
                    Synthesizer::OneCore
                };
                initial.voice.voice = voice;
                initial.keyboard = KeyboardSettings::for_layout(KeyboardLayout::Laptop);
                // In-memory first-run defaults only. The normal explicit
                // settings save may persist them; startup does not write.
                layers.change(&Scope::Global, &before, &initial, None);
            }
            Self::Safe => {
                // Force these exact recovery overrides, even when the
                // global value is already identical: a site/application
                // can otherwise reintroduce a different provider or ID.
                layers.set_for_session(&["voice", "synthesizer"], json!("onecore"));
                layers.set_for_session(&["voice", "voice"], Value::Null);
                layers.set_for_session(&["voice", "profile"], Value::Null);
                layers.set_for_session(&["speech_mode"], json!("full"));
                layers.set_for_session(&["voice", "volume"], json!(80));
                layers.set_for_session(&["voice", "rate"], json!(0));
                layers.set_for_session(&["voice", "pitch"], json!(0));
                for context in ["pc_cursor", "okur_cursor", "keyboard", "message"] {
                    for field in ["voice", "rate", "pitch"] {
                        layers.set_for_session(&["voice", "contexts", context, field], Value::Null);
                    }
                }
                if fresh {
                    let before = layers.resolve(None, None);
                    let mut initial = before.clone();
                    initial.keyboard = KeyboardSettings::for_layout(KeyboardLayout::Laptop);
                    layers.change(&Scope::Global, &before, &initial, None);
                }
            }
            Self::Saved | Self::SupervisedSaved | Self::Fresh { .. } => {}
        }
    }
}

/// What the live screen reader runs with.
#[derive(Debug, Clone)]
pub struct RunConfig {
    pub options: RunOptions,
    pub portable_startup: Option<PortableStartup>,
    /// A UIA snapshot to load instead of the active application.
    pub fixture: Option<String>,
    pub speech_log: Option<String>,
    /// The settings folder to read and save instead of the user's own.
    pub settings: Option<String>,
    pub start: StartKind,
    /// Print the banner and what is said (the console program).
    pub console: bool,
    /// Where the system's driver writes what it read for each event, where it keeps such a
    /// record (Linux: `okur-lab live-replay linux` replays it).
    pub event_trace: Option<String>,
}

/// Logs as [`okur_runtime::logging::init_logging`] does, with the system's driver and the
/// programs among the screen reader's crates, and the installed reader's (`kept`) log in
/// [`crate::folders::kept_log`].
pub fn init_logging(debug_log: Option<&str>, kept: bool) {
    let kept = kept.then(crate::folders::kept_log).flatten();
    okur_runtime::logging::init_logging(debug_log, kept, system::LOG_TARGETS);
}

/// Ends the process after an error before the screen reader ran.
pub(crate) fn fail(console: bool, message: &str) -> ! {
    if console {
        eprintln!("{message}");
    }
    tracing::error!("{message}");
    std::process::exit(1)
}

/// Runs the screen reader until it is asked to stop, then exits the process.
pub async fn run(config: RunConfig) {
    let RunConfig {
        options,
        portable_startup,
        fixture,
        speech_log,
        settings: settings_folder,
        start,
        console,
        event_trace,
    } = config;
    okur_runtime::host::log_panics();
    // The system's say on whether this start goes on (on Windows, the sign-in start as the
    // user chose, one copy per desktop).
    let portable = portable_startup.is_some();
    let supervised = matches!(&portable_startup, Some(PortableStartup::SupervisedSaved));
    let Some(mut system) = System::start(start, console) else {
        if portable {
            fail(true, "AllAloud did not start. Stop any existing AllAloud instance first; no running reader was replaced.");
        }
        return;
    };
    #[cfg(windows)]
    if supervised {
        system.leave_screen_reader_flag_untouched();
    }
    let mut exits = Exits::new();
    // Arm the independent stop before potentially slow saved-profile reads
    // or voice discovery, not merely before ordinary input admission.
    if portable {
        if let Err(error) = system.serve(&exits, console) {
            system.stop();
            fail(true, &format!("Could not establish safe shutdown: {error}"));
        }
        let stop = exits.sender();
        tokio::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                stop.send(okur_runtime::host::ExitReason::Interrupted);
            }
        });
    }

    // The first start for this user, before Okur has a settings folder of theirs, opens the
    // Startup Wizard, as JAWS's runs once it is installed; the folder is made then, so the
    // wizard opens once. A folder given with --settings-folder (the lab's runs) never opens it.
    let first_start = settings_folder.is_none()
        && crate::folders::settings().is_some_and(|folder| !folder.exists());
    // The saved settings, then this run's options over them, for this run only.
    let settings_folder = match settings_folder {
        Some(path) => Some(okur_runtime::settings_file::SettingsFolder::at(path)),
        None => crate::folders::settings().map(okur_runtime::settings_file::SettingsFolder::at),
    };
    // Recheck after obtaining the desktop instance, before loading. A
    // profile created since the initial probe must not receive fresh defaults.
    let fresh = portable_startup.is_some()
        && settings_folder
            .as_ref()
            .is_some_and(|folder| portable_profile_is_new(folder.folder()));
    let mut layers = settings_folder
        .as_ref()
        .map(|folder| folder.load())
        .unwrap_or_default();
    if portable && exits.try_reason().is_some() {
        system.stop();
        println!("AllAloud startup cancelled.");
        return;
    }
    if let Some(policy) = portable_startup {
        // Only discover an existing local voice after owning the desktop
        // instance and confirming that no saved configuration was loaded.
        // Provisioning is explicit via SETUP-NATURAL-VOICES, never implicit
        // in a tester's ordinary startup.
        #[cfg(windows)]
        let policy = match policy {
            PortableStartup::Fresh { voice: None }
                if fresh
                    && layers == okur_core::settings_layers::SettingsLayers::default()
                    && settings_folder
                        .as_ref()
                        .is_some_and(|folder| portable_profile_is_new(folder.folder())) =>
            {
                let mut stopped = false;
                let voice = crate::cli::bounded_natural_probe_until(|| {
                    stopped |= exits.try_reason().is_some();
                    stopped
                })
                .map(|(id, name)| {
                    println!("Experimental natural voice: {name}");
                    id
                });
                if stopped {
                    system.stop();
                    println!("AllAloud startup cancelled.");
                    return;
                }
                if voice.is_none() {
                    println!("No qualified local natural voice; using Windows speech. See SETUP-NATURAL-VOICES.cmd.");
                }
                PortableStartup::Fresh { voice }
            }
            other => other,
        };
        let still_fresh = fresh
            && settings_folder
                .as_ref()
                .is_some_and(|folder| portable_profile_is_new(folder.folder()));
        if fresh && !still_fresh {
            // A profile appeared while the optional read-only probe ran.
            // Load the newly present settings rather than using our stale
            // empty snapshot; the fresh policy will not overlay them.
            if let Some(folder) = &settings_folder {
                layers = folder.load();
            }
        }
        policy.apply(&mut layers, still_fresh);
    }
    if portable {
        if exits.try_reason().is_some() {
            system.stop();
            println!("AllAloud startup cancelled.");
            return;
        }
        if let Some(folder) = settings_folder.as_ref() {
            if let Some(report) = folder.startup_load_report() {
                if report.unavailable != 0
                    || report.invalid != 0
                    || (supervised && report.recovered != 0)
                {
                    system.stop();
                    fail(true, "AllAloud settings could not be read safely. Saved files were not replaced. Use START-SAFE.cmd for recovery.");
                }
                if report.recovered != 0 {
                    println!("AllAloud recovered a validated last-good settings layer.");
                }
            }
        }
    }
    let saved = layers.resolve(None, None);
    if supervised && !supervised_profile_matches(&layers) {
        system.stop();
        fail(
            true,
            "Supervised portable startup requires the exact isolated natural profile",
        );
    }
    let mut settings = saved.clone();
    if let Err(e) = options.apply(&mut settings) {
        fail(console, &format!("Error: {e}"));
    }
    layers.change(
        &okur_core::settings_layers::Scope::Session,
        &saved,
        &settings,
        None,
    );
    let log = speech_log.as_ref().map(|path| {
        SpeechLog::open(path)
            .unwrap_or_else(|e| fail(console, &format!("Failed to open speech log {path:?}: {e}")))
    });

    // Determine active buffer
    let (buffer, is_fixture) = if let Some(ref f) = fixture {
        let fixture_path = Path::new(f);
        match okur_windows_model::uia_snapshot::load_aom(fixture_path) {
            Ok(aom) => {
                say_to_console(
                    console,
                    &format!("Loaded document fixture from {fixture_path:?}"),
                );
                (VirtualBuffer::from_aom(&aom), true)
            }
            Err(e) => fail(console, &format!("Failed to load fixture: {e}")),
        }
    } else {
        // Live, the event listener starts with the focus as it is (a page is loaded
        // when that focus is in one), as any later focus change.
        let empty_doc = AomNode::new(0, Role::Document);
        (VirtualBuffer::from_aom(&empty_doc), false)
    };

    // Ordinary starts retain the established startup order. Portable
    // starts have already armed the independent stop above.
    if !portable {
        if let Err(error) = system.serve(&exits, console) {
            system.stop();
            fail(
                console,
                &format!("Could not establish safe shutdown: {error}"),
            );
        }
    }
    let platform = system.platform(event_trace);
    let config = Config {
        settings,
        layers,
        // The first bounded session is navigation only. Keep the supplied
        // isolated profile read-only from the runtime's point of view.
        settings_folder: if supervised { None } else { settings_folder },
        first_start,
        speech_log: log,
        buffer,
        is_fixture,
        console,
    };
    let result = if portable {
        okur_runtime::host::run_portable(platform, config, exits).await
    } else {
        okur_runtime::host::run(platform, config, exits).await
    };
    let reason = match result {
        Ok(reason) => reason,
        Err(e) => {
            tracing::error!(%e, "reader startup failed");
            if portable {
                eprintln!("AllAloud could not verify startup. Keep your usual reader available; try START-SAFE.cmd. Saved preferences were not replaced.");
            }
            system.stop();
            fail(console, &format!("Failed to start screen reader: {e}"));
        }
    };
    tracing::debug!(?reason, "the screen reader stopped");
    system.stop();
    if console {
        println!("Okur stopped.");
    }
    std::process::exit(if reason == okur_runtime::host::ExitReason::RuntimeFault {
        1
    } else {
        0
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supervised_profile_refuses_other_effective_settings_and_layers() {
        use okur_core::settings::{Settings, Synthesizer, VoiceContext};
        use okur_core::settings_layers::SettingsLayers;
        let mut expected = Settings::default();
        expected.voice.synthesizer = Synthesizer::Sapi5;
        expected.voice.voice = Some(r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Speech\Voices\TokenEnums\NaturalVoiceEnumerator\MicrosoftWindows.Voice.en-US.Aria.2".into());
        expected.voice.rate = 2;
        let exact = SettingsLayers::with_global(&expected);
        assert!(supervised_profile_matches(&exact));
        for changed in [
            Settings::default(),
            Settings {
                voice: okur_core::settings::VoiceSettings {
                    rate: 3,
                    ..expected.voice.clone()
                },
                ..expected.clone()
            },
        ] {
            assert!(!supervised_profile_matches(&SettingsLayers::with_global(
                &changed
            )));
        }
        let mut context = expected;
        context.voice.contexts.get_mut(VoiceContext::Keyboard).rate = Some(4);
        assert!(!supervised_profile_matches(&SettingsLayers::with_global(
            &context
        )));
        let mut layered = exact.clone();
        layered
            .applications
            .insert("notepad".into(), Default::default());
        assert!(!supervised_profile_matches(&layered));
        let mut layered = exact;
        layered
            .sites
            .insert("fixture.invalid".into(), Default::default());
        assert!(!supervised_profile_matches(&layered));
    }

    #[test]
    fn supervised_profile_directory_accepts_only_exact_fixture() -> std::io::Result<()> {
        let root = std::env::temp_dir().join(format!(
            "allaloud-supervised-profile-test-{}",
            std::process::id()
        ));
        std::fs::create_dir(&root)?;
        let result = (|| -> std::io::Result<()> {
            assert!(!supervised_profile_directory(&root));
            let file = root.join("settings.toml");
            std::fs::write(&file, SUPERVISED_PROFILE)?;
            assert!(supervised_profile_directory(&root));
            let folder = okur_runtime::settings_file::SettingsFolder::at(&root);
            assert!(supervised_profile_matches(&folder.load()));
            assert!(folder.startup_load_report().is_none());
            std::fs::write(root.join("other.toml"), "")?;
            assert!(!supervised_profile_directory(&root));
            std::fs::remove_file(root.join("other.toml"))?;
            std::fs::write(&file, "speech_mode = \"less\"")?;
            assert!(!supervised_profile_directory(&root));
            Ok(())
        })();
        std::fs::remove_dir_all(&root)?;
        result
    }

    #[test]
    fn portable_startup_saved_and_late_existing_profiles_are_unchanged() {
        use okur_core::settings::{KeyboardLayout, Settings, Synthesizer};
        use okur_core::settings_layers::SettingsLayers;
        let mut saved = Settings::default();
        saved.voice.synthesizer = Synthesizer::Sapi5;
        saved.voice.voice = Some("saved-exact-voice".into());
        saved.voice.rate = 4;
        saved.voice.volume = 73;
        saved.keyboard = okur_core::settings::KeyboardSettings::for_layout(KeyboardLayout::Desktop);
        let original = SettingsLayers::with_global(&saved);
        for (policy, fresh) in [
            (PortableStartup::Saved, false),
            (
                PortableStartup::Fresh {
                    voice: Some("new-voice".into()),
                },
                false,
            ),
            (
                PortableStartup::Fresh {
                    voice: Some("racing-voice".into()),
                },
                true,
            ),
        ] {
            let mut layers = original.clone();
            policy.apply(&mut layers, fresh);
            assert_eq!(layers, original);
            assert_eq!(layers.resolve(None, None), saved);
        }
    }

    #[test]
    fn portable_startup_fresh_defaults_are_editable_not_session_overrides() {
        use okur_core::settings::{KeyboardLayout, Synthesizer};
        use okur_core::settings_layers::{Scope, SettingsLayers};
        let mut layers = SettingsLayers::default();
        PortableStartup::Fresh {
            voice: Some("initial-natural".into()),
        }
        .apply(&mut layers, true);
        let initial = layers.resolve(None, None);
        assert_eq!(initial.voice.synthesizer, Synthesizer::Sapi5);
        assert_eq!(initial.voice.voice.as_deref(), Some("initial-natural"));
        assert_eq!(initial.keyboard.layout, KeyboardLayout::Laptop);
        assert!(layers.session.is_empty());
        let mut changed = initial.clone();
        changed.voice.voice = Some("user-choice".into());
        changed.voice.rate = 2;
        changed.keyboard =
            okur_core::settings::KeyboardSettings::for_layout(KeyboardLayout::Desktop);
        layers.change(&Scope::Global, &initial, &changed, None);
        PortableStartup::Saved.apply(&mut layers, false);
        assert_eq!(layers.resolve(None, None), changed);
        let mut fallback = SettingsLayers::default();
        PortableStartup::Fresh { voice: None }.apply(&mut fallback, true);
        assert_eq!(
            fallback.resolve(None, None).voice.synthesizer,
            Synthesizer::OneCore
        );
        assert!(fallback.session.is_empty());
    }

    #[test]
    fn portable_startup_safe_is_temporary_and_blocks_scoped_voice_identities() {
        use okur_core::settings::{KeyboardLayout, Settings, Synthesizer, VoiceContext};
        use okur_core::settings_layers::{Scope, SettingsLayers};
        let mut saved = Settings::default();
        saved.voice.synthesizer = Synthesizer::OneCore;
        saved.voice.rate = 3;
        saved.voice.volume = 0;
        saved.keyboard = okur_core::settings::KeyboardSettings::for_layout(KeyboardLayout::Desktop);
        let mut layers = SettingsLayers::with_global(&saved);
        let mut scoped = saved.clone();
        scoped.voice.synthesizer = Synthesizer::Sapi5;
        scoped.voice.voice = Some("other-provider".into());
        scoped.voice.profile = Some("other-profile".into());
        scoped.voice.rate = -10;
        scoped.voice.volume = 0;
        scoped.speech_mode = okur_core::settings::SpeechMode::Less;
        for context in VoiceContext::ALL {
            let voice = scoped.voice.contexts.get_mut(context);
            voice.voice = Some("other-context".into());
            voice.rate = Some(-10);
            voice.pitch = Some(10);
        }
        layers.change(
            &Scope::Application("notepad".into()),
            &saved,
            &scoped,
            Some("notepad"),
        );
        let original = layers.clone();
        PortableStartup::Safe.apply(&mut layers, false);
        assert_eq!(layers.global, original.global);
        assert_eq!(layers.applications, original.applications);
        let effective = layers.resolve(Some("notepad"), None);
        assert_eq!(effective.voice.synthesizer, Synthesizer::OneCore);
        assert!(effective.voice.voice.is_none());
        assert!(effective.voice.profile.is_none());
        for context in VoiceContext::ALL {
            let voice = effective.voice.contexts.get(context);
            assert!(voice.voice.is_none() && voice.rate.is_none() && voice.pitch.is_none());
        }
        assert_eq!(effective.voice.rate, 0);
        assert_eq!(effective.voice.volume, 80);
        assert_eq!(effective.voice.pitch, 0);
        assert_eq!(effective.speech_mode, okur_core::settings::SpeechMode::Full);
        assert_eq!(effective.keyboard.layout, KeyboardLayout::Desktop);
        layers.session.clear();
        assert_eq!(layers, original);
    }

    #[test]
    fn portable_startup_real_file_restart_and_safe_mode_preserve_saved_bytes(
    ) -> Result<(), Box<dyn std::error::Error>> {
        use okur_core::settings::{KeyboardLayout, KeyboardSettings, SettingsStore, Synthesizer};
        use okur_core::settings_layers::Scope;
        use okur_runtime::settings_file::SettingsFolder;
        struct Temp(std::path::PathBuf);
        impl Drop for Temp {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "allaloud-startup-test-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir(&root)?;
        let temp = Temp(root);
        let profile = temp.0.join("profile");
        let file = profile.join("settings.toml");
        assert!(portable_profile_is_new(&profile));
        let folder = SettingsFolder::at(&profile);
        let mut layers = folder.load();
        PortableStartup::Fresh {
            voice: Some("initial-natural".into()),
        }
        .apply(&mut layers, true);
        assert!(!profile.exists());
        let before = layers.resolve(None, None);
        let mut chosen = before.clone();
        chosen.voice.synthesizer = Synthesizer::Sapi5;
        chosen.voice.voice = Some("chosen-exact-voice".into());
        chosen.voice.rate = 2;
        chosen.voice.volume = 76;
        chosen.keyboard = KeyboardSettings::for_layout(KeyboardLayout::Desktop);
        layers.change(&Scope::Global, &before, &chosen, None);
        folder.save(&layers);
        let report = folder.take_save_report().ok_or("missing save report")?;
        assert_eq!(report.saved, 1);
        assert_eq!(report.failed, 0);
        assert_eq!(report.recovery_copy_failed, 0);
        assert_eq!(report.original_preservation_failed, 0);
        let bytes = std::fs::read(&file)?;
        assert!(!portable_profile_is_new(&profile));
        let restarted = SettingsFolder::at(&profile);
        let mut reloaded = restarted.load();
        PortableStartup::Saved.apply(&mut reloaded, false);
        assert_eq!(reloaded.resolve(None, None), chosen);
        restarted.save(&reloaded);
        assert_eq!(
            restarted
                .take_save_report()
                .ok_or("missing unchanged-save report")?
                .saved,
            0
        );
        assert_eq!(std::fs::read(&file)?, bytes);
        PortableStartup::Safe.apply(&mut reloaded, false);
        assert_eq!(
            reloaded.resolve(None, None).voice.synthesizer,
            Synthesizer::OneCore
        );
        restarted.save(&reloaded);
        assert_eq!(
            restarted
                .take_save_report()
                .ok_or("missing safe-save report")?
                .saved,
            0
        );
        assert_eq!(std::fs::read(&file)?, bytes);
        assert_eq!(
            SettingsFolder::at(&profile).load().resolve(None, None),
            chosen
        );
        let empty = temp.0.join("existing-empty");
        std::fs::create_dir(&empty)?;
        assert!(!portable_profile_is_new(&empty));
        Ok(())
    }

    #[test]
    fn run_options_change_the_settings_or_name_a_bad_value() {
        let mut settings = okur_core::settings::Settings::default();
        let options = RunOptions {
            rate: Some(40),
            keyboard_layout: Some("laptop".into()),
            ..RunOptions::default()
        };
        assert_eq!(options.apply(&mut settings), Ok(()));
        assert_eq!(settings.voice.rate, 10);
        assert_eq!(
            settings.keyboard.layout,
            okur_core::settings::KeyboardLayout::Laptop
        );
        // Typing echo takes all four of its values, and --set any setting by name.
        let options = RunOptions {
            typing_echo: Some("words".into()),
            set: vec![
                "voice.punctuation=all".into(),
                "say_all_unit = sentence".into(),
            ],
            ..RunOptions::default()
        };
        assert_eq!(options.apply(&mut settings), Ok(()));
        assert_eq!(settings.typing_echo, okur_core::settings::TypingEcho::Words);
        assert_eq!(
            settings.voice.punctuation,
            okur_core::settings::Punctuation::All
        );
        assert_eq!(
            settings.say_all_unit,
            okur_core::settings::SayAllUnit::Sentence
        );
        for bad in [
            RunOptions {
                typing_echo: Some("loud".into()),
                ..RunOptions::default()
            },
            RunOptions {
                set: vec!["typing_echo".into()],
                ..RunOptions::default()
            },
        ] {
            assert!(bad.apply(&mut settings).is_err());
        }
    }
}
