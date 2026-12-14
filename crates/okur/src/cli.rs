//! The console program `okur`: `okur run` starts Okur; `okur voices` lists the synthesizers'
//! voices; on Windows `okur quit` asks the Okur on this desktop to quit and `okur doctor` says
//! what Windows grants it. The verification harness is `okur-lab` (crates/okur-lab).

use clap::{Parser, Subcommand};
use okur_runtime::TtsManager;

#[derive(Parser, Debug)]
#[command(
    name = "okur",
    about = "Okur: an open screen reader that keeps your JAWS muscle memory"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

// Run carries every option of a run and Quit none; the enum is parsed once, as the program
// starts.
#[allow(clippy::large_enum_variant)]
#[derive(Subcommand, Debug)]
enum Commands {
    /// Run Okur, the live screen reader. Its settings are the ones its settings dialog
    /// (Insert+6 or Insert+V) saved; the options below change them for this run only.
    Run {
        /// TTS synthesizer engine: auto (on Windows OneCore, else SAPI 5, else none; on Linux
        /// speech-dispatcher), no-speech, and on Windows onecore or sapi5
        #[arg(short, long)]
        engine: Option<String>,

        /// Synthesizer voice, by name
        #[arg(long)]
        voice: Option<String>,

        /// Speech rate (-10 to 10)
        #[arg(short, long)]
        rate: Option<i32>,

        /// Volume (0 to 100)
        #[arg(long)]
        volume: Option<u16>,

        /// UIA snapshot to load instead of the active application (okur snapshot output)
        #[arg(short, long)]
        fixture: Option<String>,

        /// Record every utterance as JSON Lines to this file (off by default)
        #[arg(long)]
        speech_log: Option<String>,

        /// Write a debug log of keys, engine decisions, OS events, caret reads and speech
        /// to this file, for diagnosing live sessions (off by default)
        #[arg(long)]
        debug_log: Option<String>,

        /// Keyboard layout, as JAWS's: desktop (Insert is the Okur key) or laptop (CapsLock is
        /// the Okur key, and Insert works as well)
        #[arg(long)]
        keyboard_layout: Option<String>,

        /// The Okur key for the layout: insert, capslock or scrolllock (default: the layout's
        /// own)
        #[arg(long)]
        okur_key: Option<String>,

        /// Read a growing live region's whole text again on every change, as JAWS does
        /// (default: only what was appended, so a streamed chat reply is read once)
        #[arg(long)]
        live_region_whole_text: bool,

        /// Typing echo: characters (as JAWS's default), words, both or none
        #[arg(long)]
        typing_echo: Option<String>,

        /// Any setting, by its name in the settings file: --set typing_echo=words, --set
        /// voice.punctuation=all (repeatable)
        #[arg(long = "set", value_name = "ID=VALUE")]
        set: Vec<String>,

        /// The settings folder to read and save instead of the user's own, so that a test run
        /// never changes the user's settings
        #[arg(long)]
        settings: Option<String>,

        /// Write what the driver read for each accessibility event to this file, a JSON line
        /// each, for `okur-lab live-replay linux` (off by default)
        #[cfg(target_os = "linux")]
        #[arg(long)]
        trace: Option<String>,
    },
    /// List available voices from the synthesizer
    Voices {
        /// TTS synthesizer engine: auto (the default: on Windows OneCore, else SAPI 5, else none;
        /// on Linux speech-dispatcher), no-speech, and on Windows onecore or sapi5
        #[arg(short, long, default_value = "auto")]
        engine: String,
    },
    #[cfg(all(windows, feature = "native-preview-qualification"))]
    /// Qualify explicit native reading of a private synthetic document.
    QualifyNativeReading {
        /// Explicit actual render endpoint. No file or silent fallback.
        #[arg(long)]
        render_endpoint: bool,
        /// Request cooperative host interruption only after genuine native START.
        #[arg(long, requires = "render_endpoint")]
        interrupt_after_start: bool,
        /// Explicit installed native Edge private fixture. Default remains Chrome.
        #[arg(long)]
        edge: bool,
        /// Explicit private selected-profile experiment (requires actual endpoint).
        #[arg(long, requires = "render_endpoint")]
        selected_profile: bool,
        /// Exact installed SAPI token ID; omitted means actual SAPI default.
        #[arg(long, requires = "selected_profile")]
        profile_voice: Option<String>,
        #[arg(long, requires = "selected_profile", allow_hyphen_values = true)]
        profile_rate: Option<i32>,
        #[arg(long, requires = "selected_profile")]
        profile_volume: Option<u16>,
        /// Sealed synthetic runner: wait on the inherited private stdin
        /// until its independent live process observer is ready.
        #[arg(long, requires = "render_endpoint")]
        await_supervisor: bool,
        /// Explicit marked private settings folder for a one-way document
        /// to Settings Center qualification, never ordinary activation.
        #[arg(long, requires_all = ["selected_profile", "await_supervisor", "edge"], conflicts_with = "interrupt_after_start")]
        private_preview_settings: Option<std::path::PathBuf>,
    },
    #[cfg(all(windows, feature = "native-preview-qualification"))]
    /// Qualify private native selected settings, with no reader input hook.
    QualifyNativeSettings {
        /// Explicit real endpoint; no file or silent fallback.
        #[arg(long)]
        render_endpoint: bool,
        /// Existing marked absolute private settings fixture, never default settings.
        #[arg(long)]
        private_settings: std::path::PathBuf,
        /// Exact sealed profile, independently fixed before launch.
        #[arg(long)]
        profile_voice: String,
        #[arg(long, allow_hyphen_values = true)]
        profile_rate: i32,
        #[arg(long)]
        profile_volume: u16,
        /// Mandatory original independent supervisor readiness.
        #[arg(long)]
        await_supervisor: bool,
    },
    #[cfg(windows)]
    /// Portable beta: restore saved preferences, prefer local natural speech on first use.
    BetaStart {
        #[arg(long)]
        settings: String,
        /// Skip external natural voice discovery and use OneCore first.
        #[arg(long)]
        safe: bool,
        /// Explicit isolated founder test. Requires the reviewed external supervisor.
        #[arg(long, conflicts_with_all = ["safe", "debug_log", "speech_log"])]
        supervised_test: bool,
        /// Write diagnostic events to a file, not the live console.
        #[arg(long)]
        debug_log: Option<String>,
        /// Write speech to a diagnostic file (may include private content).
        #[arg(long)]
        speech_log: Option<String>,
    },
    #[cfg(windows)]
    /// Probe an installed local Narrator SAPI voice with synthetic PCM.
    /// Run in a separate process with an external deadline before keyboard capture.
    NaturalVoice,
    #[cfg(windows)]
    /// Retry automatic local natural voice setup without starting the reader.
    SetupNaturalVoices {
        /// Validate adapter provisioning without acquiring a Microsoft voice model.
        #[arg(long)]
        adapter_only: bool,
    },
    #[cfg(windows)]
    /// Print what Windows grants this process, or another: session, desktop, account,
    /// integrity, UI Access, elevation, the executable's signature and manifest, and Okur's
    /// Ease of Access registration (read only)
    Doctor {
        /// Report on this process instead (its desktop is not shown)
        #[arg(long)]
        pid: Option<u32>,
    },
    #[cfg(windows)]
    /// Ask the Okur running on this desktop to quit, without its question
    Quit,
    #[cfg(windows)]
    /// Stop only the portable alpha on this desktop (never the installed reader).
    QuitPortable,
}

fn init_logging(cli: &Cli) {
    let debug_log = match &cli.command {
        Some(Commands::Run { debug_log, .. }) => debug_log.as_deref(),
        #[cfg(windows)]
        Some(Commands::BetaStart { debug_log, .. }) => debug_log.as_deref(),
        _ => None,
    };
    crate::run::init_logging(debug_log, false);
}

/// Runs the console program's command; the exit code.
pub async fn main() -> i32 {
    let cli = Cli::parse();
    #[cfg(windows)]
    if let Some(Commands::BetaStart {
        supervised_test: true,
        settings,
        ..
    }) = &cli.command
    {
        // A framing barrier, not authorization or proof of containment.
        // The external supervisor must already own this child before release.
        if !supervised_portable_ready()
            || !crate::run::supervised_profile_directory(std::path::Path::new(settings))
        {
            eprintln!("Supervised portable readiness or isolated profile refused");
            return 1;
        }
    }
    #[cfg(all(windows, feature = "native-preview-qualification"))]
    if matches!(
        &cli.command,
        Some(Commands::QualifyNativeReading {
            await_supervisor: true,
            ..
        })
    ) && !reading_supervisor_ready()
    {
        eprintln!("Private reading supervisor readiness refused");
        return 1;
    }
    #[cfg(all(windows, feature = "native-preview-qualification"))]
    if let Some(Commands::QualifyNativeSettings {
        await_supervisor, ..
    }) = &cli.command
    {
        if !await_supervisor || !reading_supervisor_ready() {
            eprintln!("Private settings supervisor readiness refused");
            return 1;
        }
    }
    init_logging(&cli);
    crate::system::init();

    match cli.command {
        #[cfg(all(windows, feature = "native-preview-qualification"))]
        Some(Commands::QualifyNativeSettings {
            render_endpoint,
            private_settings,
            profile_voice,
            profile_rate,
            profile_volume,
            await_supervisor: _,
        }) => {
            if !render_endpoint {
                eprintln!("Native settings qualification requires explicit render endpoint");
                return 1;
            }
            let requested = okur_core::settings::selected_profile::SelectedProfile {
                voice_id: Some(profile_voice),
                rate: profile_rate,
                volume: profile_volume,
            };
            return match okur_windows::qualify_native_settings(private_settings, requested).await {
                Ok(()) => 0,
                Err(error) => {
                    eprintln!("Native settings qualification: {error}");
                    1
                }
            };
        }
        #[cfg(all(windows, feature = "native-preview-qualification"))]
        Some(Commands::QualifyNativeReading {
            render_endpoint,
            interrupt_after_start,
            edge,
            selected_profile,
            profile_voice,
            profile_rate,
            profile_volume,
            await_supervisor: _,
            private_preview_settings,
        }) => {
            let profile = selected_profile.then(|| okur_windows::NativeReadingProfile {
                voice_id: profile_voice,
                rate: profile_rate.unwrap_or(0),
                volume: profile_volume.unwrap_or(100),
            });
            return match okur_windows::qualify_native_reading(
                render_endpoint,
                interrupt_after_start,
                edge,
                profile,
                private_preview_settings,
            )
            .await
            {
                Ok(()) => 0,
                Err(error) => {
                    eprintln!("Native reading qualification: {error}");
                    1
                }
            };
        }
        Some(Commands::Run {
            engine,
            voice,
            rate,
            volume,
            fixture,
            speech_log,
            debug_log: _,
            keyboard_layout,
            okur_key,
            live_region_whole_text,
            typing_echo,
            set,
            settings: settings_folder,
            #[cfg(target_os = "linux")]
            trace,
        }) => {
            #[cfg(target_os = "linux")]
            let event_trace = trace;
            #[cfg(not(target_os = "linux"))]
            let event_trace = None;
            // The live screen reader, as `okur-sr.exe` runs it, with this console.
            crate::run::run(crate::run::RunConfig {
                options: crate::run::RunOptions {
                    engine,
                    voice,
                    reset_voice_identity: false,
                    rate,
                    volume,
                    keyboard_layout,
                    okur_key,
                    live_region_whole_text,
                    typing_echo,
                    set,
                },
                portable_startup: None,
                fixture,
                speech_log,
                settings: settings_folder,
                start: crate::startup::StartKind::Manual,
                console: true,
                event_trace,
            })
            .await;
        }
        #[cfg(windows)]
        Some(Commands::BetaStart {
            settings,
            safe,
            supervised_test,
            debug_log: _,
            speech_log,
        }) => {
            use crate::run::{portable_profile_is_new, PortableStartup};
            let policy = if supervised_test {
                PortableStartup::SupervisedSaved
            } else if safe {
                println!("Safe start: standard Windows speech for this session.");
                PortableStartup::Safe
            } else if portable_profile_is_new(std::path::Path::new(&settings)) {
                // Actual discovery occurs after desktop instance admission.
                // External voice setup remains an explicit separate command.
                PortableStartup::Fresh { voice: None }
            } else {
                println!("Restoring saved AllAloud preferences.");
                PortableStartup::Saved
            };
            crate::run::run(crate::run::RunConfig {
                options: crate::run::RunOptions::default(),
                portable_startup: Some(policy),
                fixture: None,
                speech_log,
                settings: Some(settings),
                start: crate::startup::StartKind::Portable,
                console: false,
                event_trace: None,
            })
            .await;
        }
        #[cfg(windows)]
        Some(Commands::SetupNaturalVoices { adapter_only }) => {
            if adapter_only {
                return if auto_setup_natural(true, true) { 0 } else { 1 };
            }
            if bounded_natural_probe().is_none() {
                let _ = auto_setup_natural(true, false);
            }
            if let Some((_, name)) = bounded_natural_probe() {
                println!("Natural voice ready: {name}");
            } else {
                eprintln!("No qualified local voice. Windows speech remains available.");
                return 1;
            }
        }
        #[cfg(windows)]
        Some(Commands::NaturalVoice) => match probe_natural_voice() {
            Ok(Some(voice)) => println!(
                "{}",
                serde_json::json!({"id":voice.id,"name":voice.name,"rendered":true})
            ),
            Ok(None) => println!("{}", serde_json::json!({"rendered":false})),
            Err(error) => {
                eprintln!("Natural voice probe: {error}");
                return 1;
            }
        },
        #[cfg(windows)]
        Some(Commands::Doctor { pid }) => {
            print!("{}", crate::doctor::render(&crate::doctor::gather(pid)));
        }
        #[cfg(windows)]
        Some(Commands::Quit) => match crate::control::quit_this_desktop() {
            Ok(said) => println!("{said}"),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        },
        #[cfg(windows)]
        Some(Commands::QuitPortable) => match crate::control::quit_portable_this_desktop() {
            Ok(message) => println!("{message}"),
            Err(error) => {
                eprintln!("{error}");
                return 1;
            }
        },
        Some(Commands::Voices { engine }) => {
            let engine_type = crate::system::synthesizer_named(&engine).unwrap_or_else(|e| {
                eprintln!("Error: {}", e);
                std::process::exit(1);
            });

            let tts =
                TtsManager::new(crate::system::synthesizers(), engine_type).unwrap_or_else(|e| {
                    eprintln!("Failed to initialize TTS engine: {}", e);
                    std::process::exit(1);
                });

            println!("Available Voices for [{}] synthesizer:", tts.engine_name());
            for (idx, voice) in tts.get_voices().iter().enumerate() {
                println!(
                    "  {}. ID: '{}', Name: '{}', Lang: {:?}",
                    idx + 1,
                    voice.id,
                    voice.name,
                    voice.language
                );
            }
        }
        None => {
            println!("No command specified. Use `okur --help` for available options.");
        }
    }
    0
}

/// Explicit natural-voice setup. The ordinary portable alpha launcher
/// does not invoke provisioning; safe startup and smoke tests skip it.
#[cfg(windows)]
fn auto_setup_natural(retry: bool, adapter_only: bool) -> bool {
    use std::io::ErrorKind;
    if std::env::var_os("ALLALOUD_SKIP_VOICE_SETUP").is_some() {
        return false;
    }
    let Some(local) = std::env::var_os("LOCALAPPDATA") else {
        return false;
    };
    let folder = std::path::PathBuf::from(local).join("AllAloud");
    if std::fs::create_dir_all(&folder).is_err() {
        return false;
    }
    let marker = folder.join("natural-setup-v0.2.11-attempted");
    if !retry {
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&marker)
        {
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::AlreadyExists => return false,
            Err(error) => {
                eprintln!("Natural setup marker: {error}");
                return false;
            }
        }
    }
    let architecture = if cfg!(target_arch = "aarch64") {
        "ARM64"
    } else {
        "x64"
    };
    let adapter = format!(
        "$architecture = '{architecture}'\n{}",
        include_str!("windows_setup/adapter.ps1")
    );
    if !setup_command(&adapter, 210) {
        return false;
    }
    if adapter_only || bounded_natural_probe().is_some() {
        return true;
    }
    if !setup_command(include_str!("windows_setup/model.ps1"), 135) {
        eprintln!("Microsoft Store could not install Jenny automatically. Windows speech remains available.");
    }
    true
}

/// Fixed in-tree commands; no execution-policy override. Timeout terminates
/// only the launched process, not other readers or Store services.
#[cfg(windows)]
fn setup_command(script: &str, seconds: u64) -> bool {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    let Some(root) = std::env::var_os("SystemRoot") else {
        return false;
    };
    let shell =
        std::path::PathBuf::from(root).join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let Ok(mut child) = Command::new(shell)
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdin(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// Run the native probe outside the live reader before any keyboard hook
/// exists. A hung or crashed adapter cannot prevent ordinary startup here.
#[cfg(windows)]
pub(crate) fn bounded_natural_probe() -> Option<(String, String)> {
    bounded_natural_probe_until(|| false)
}

#[cfg(windows)]
pub(crate) fn bounded_natural_probe_until(
    mut cancelled: impl FnMut() -> bool,
) -> Option<(String, String)> {
    if cancelled() {
        return None;
    }
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    let folder =
        std::env::temp_dir().join(format!("allaloud-probe-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&folder).ok()?;
    let result = (|| {
        let path = folder.join("result.txt");
        let output = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
            .ok()?;
        let mut child = Command::new(std::env::current_exe().ok()?)
            .arg("natural-voice")
            .stdin(Stdio::null())
            .stdout(Stdio::from(output))
            .spawn()
            .ok()?;
        let deadline = Instant::now() + Duration::from_secs(35);
        loop {
            if cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            match child.try_wait() {
                Ok(Some(status)) if status.success() => break,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(50))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        }
        if std::fs::metadata(&path).ok()?.len() > 16_384 {
            return None;
        }
        let output = std::fs::read_to_string(&path).ok()?;
        let value: serde_json::Value = serde_json::from_str(output.lines().last()?).ok()?;
        if value.get("rendered")?.as_bool() != Some(true) {
            return None;
        }
        let id = value.get("id")?.as_str()?;
        let name = value.get("name")?.as_str()?;
        if id.is_empty() || id.len() > 2048 || id.chars().any(|c| c.is_control() || c == '"') {
            return None;
        }
        Some((id.to_owned(), name.to_owned()))
    })();
    let _ = std::fs::remove_dir_all(&folder);
    result
}

/// A disposable subprocess renders only synthetic text, before the reader
/// owns a hook. It does not install models or contact a cloud endpoint.
#[cfg(windows)]
fn probe_natural_voice() -> Result<Option<okur_runtime::VoiceInfo>, String> {
    use okur_windows::tts::{sapi5, Sapi5Engine};
    let Some(voice) = sapi5::preferred_natural_voice() else {
        return Ok(None);
    };
    // Refuse identities that cannot be passed safely by the portable launcher.
    if voice.id.len() > 2048 || voice.id.chars().any(|c| c.is_control() || c == '"') {
        return Err("invalid installed voice identity".into());
    }
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let folder =
        std::env::temp_dir().join(format!("allaloud-natural-{}-{unique}", std::process::id()));
    std::fs::create_dir(&folder).map_err(|e| e.to_string())?;
    let wav = folder.join("sample.wav");
    let result = (|| {
        Sapi5Engine::render_sample(&voice.id, "AllAloud natural speech test.", &wav)
            .map_err(|e| e.to_string())?;
        if std::fs::metadata(&wav).map_err(|e| e.to_string())?.len() > 32 * 1024 * 1024 {
            return Err("sample exceeds limit".into());
        }
        let bytes = std::fs::read(&wav).map_err(|e| e.to_string())?;
        let (format, pcm) =
            okur_windows::tts::onecore::parse_wav(&bytes).ok_or("invalid sample WAV")?;
        if format.bits_per_sample != 16
            || !pcm
                .as_chunks::<2>()
                .0
                .iter()
                .any(|p| i16::from_le_bytes(*p).unsigned_abs() > 64)
        {
            return Err("sample contains no non-silent PCM".into());
        }
        Ok(Some(voice))
    })();
    let _ = std::fs::remove_dir_all(&folder);
    result
}

// This is a fixture orchestration barrier, not a new authorization for
// native acquisition or input. The sealed parent and independent observer
// enforce the external process deadline. No browser, speech or system
// initialization occurs while the original private stdin is closed or held.
#[cfg(all(windows, feature = "native-preview-qualification"))]
fn reading_supervisor_ready() -> bool {
    use std::io::IsTerminal;
    let stdin = std::io::stdin();
    !stdin.is_terminal() && verify_reading_supervisor(stdin.lock())
}

#[cfg(windows)]
fn supervised_portable_ready() -> bool {
    use std::io::IsTerminal;
    let stdin = std::io::stdin();
    !stdin.is_terminal() && verify_supervisor_frame(stdin.lock(), PORTABLE_READY)
}

#[cfg(any(test, windows))]
const PORTABLE_READY: &[u8] = b"AllAloud-portable-supervised-v1\n";

#[cfg(any(test, all(windows, feature = "native-preview-qualification")))]
fn verify_reading_supervisor(input: impl std::io::Read) -> bool {
    verify_supervisor_frame(input, b"AllAloud-native-reading-supervised-v1\n")
}

#[cfg(any(test, windows))]
fn verify_supervisor_frame(input: impl std::io::Read, ready: &[u8]) -> bool {
    use std::io::Read;
    // .NET Framework's redirected StreamWriter can emit its UTF-8
    // preamble at construction. Accept only that one known framing
    // variant, then the exact marker and EOF. No locale decoding.
    const BOM: &[u8] = b"\xef\xbb\xbf";
    let mut observed = Vec::with_capacity(BOM.len() + ready.len() + 1);
    input
        .take((BOM.len() + ready.len() + 1) as u64)
        .read_to_end(&mut observed)
        .is_ok()
        && (observed == ready || observed.strip_prefix(BOM) == Some(ready))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn supervised_portable_frame_is_distinct_and_complete() {
        assert!(verify_supervisor_frame(PORTABLE_READY, PORTABLE_READY));
        assert!(!verify_reading_supervisor(PORTABLE_READY));
        for invalid in [
            b"".as_slice(),
            b"AllAloud-native-reading-supervised-v1\n".as_slice(),
            b"AllAloud-portable-supervised-v1".as_slice(),
            b"AllAloud-portable-supervised-v1\nextra".as_slice(),
        ] {
            assert!(!verify_supervisor_frame(invalid, PORTABLE_READY));
        }
    }

    #[test]
    fn native_reading_supervisor_requires_complete_exact_closed_pipe() {
        assert!(verify_reading_supervisor(
            b"AllAloud-native-reading-supervised-v1\n".as_slice()
        ));
        assert!(verify_reading_supervisor(
            b"\xef\xbb\xbfAllAloud-native-reading-supervised-v1\n".as_slice()
        ));
        for invalid in [
            b"".as_slice(),
            b"\xef\xbb\xbf".as_slice(),
            b"\xef\xbb\xbf\xef\xbb\xbfAllAloud-native-reading-supervised-v1\n".as_slice(),
            b"AllAloud-native-reading-supervised-v1\r\n".as_slice(),
            b"\xef\xbb\xbfAllAloud-native-reading-supervised-v1\nextra".as_slice(),
            b"AllAloud-native-reading-supervised-v1".as_slice(),
            b"AllAloud-native-reading-supervised-v0\n".as_slice(),
            b"AllAloud-native-reading-supervised-v1\nextra".as_slice(),
        ] {
            assert!(!verify_reading_supervisor(invalid));
        }
    }

    /// `okur run` names Okur's modifier in Okur's name (AGENTS.md §1.5): `--okur-key`, the
    /// "Okur key" in its help, never "JAWS key".
    #[test]
    fn run_names_the_okur_key() {
        let parsed = Cli::try_parse_from(["okur", "run", "--okur-key", "scrolllock"]);
        assert!(matches!(
            parsed,
            Ok(Cli {
                command: Some(Commands::Run {
                    okur_key: Some(key),
                    ..
                })
            }) if key == "scrolllock"
        ));
        assert!(Cli::try_parse_from(["okur", "run", "--jaws-key", "scrolllock"]).is_err());
        let mut cli = Cli::command();
        let help = cli
            .find_subcommand_mut("run")
            .map(|run| run.render_long_help().to_string())
            .unwrap_or_default();
        assert!(help.contains("--okur-key"), "{help}");
        assert!(help.contains("Okur key"), "{help}");
        assert!(!help.to_lowercase().contains("jaws key"), "{help}");
    }
}
