//! Canonical platform-neutral Settings dialog controller and marker-guarded
//! isolated profile persistence shared by native macOS (AppKit) and Windows
//! (Win32 `#32770` / UIA) configuration surfaces.
//!
//! Preserves one canonical `Settings` / `VoiceSettings` / `MultilingualSettings`
//! schema and `SettingsFolder` TOML persistence. Never touches live user
//! profiles or activates any live screen reader.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use allaloud_core::settings::multilingual::{
    Language as ConfigLanguage, LanguageVoices, Mode as ConfigMode, MultilingualSettings, Provider,
    VoiceChoice,
};
use allaloud_core::settings::registry::{self, Kind};
use allaloud_core::settings::{Settings, SettingsStore, VoiceSettings};
use allaloud_core::settings_layers::SettingsLayers;
use allaloud_ui_model::{Control, ControlKind, DialogSpec, FromUi, ToUi, Value};

use crate::l10n::UiLocale;
use crate::lifecycle::{SessionOwnerLease, SessionOwnerRegistry};
use crate::settings_file::SettingsFolder;
use crate::speech::multilingual::{
    resolve_with_safe_fallback, Availability, FallbackAction, OwnedCatalogVoice, VoiceStatus,
};
use crate::SessionGate;

pub const ISOLATED_MARKER: &str = ".allaloud-isolated-preview";
pub const ISOLATED_MARKER_CONTENT: &str = "allaloud-isolated-settings-preview-v1\n";
const ISOLATED_LOCK: &str = ".allaloud-isolated.lock";

const SPEECH_REGISTRY_FIELDS: &[&str] = &[
    "voice.rate",
    "voice.volume",
    "voice.punctuation",
    "voice.indicate_caps",
];
const READING_REGISTRY_FIELDS: &[&str] = &["verbosity.level", "say_all_unit", "voice.say_all_caps"];
const TYPING_REGISTRY_FIELDS: &[&str] = &["typing_echo", "confirm_exit"];

const CTRL_DEFAULT_VOICE: &str = "voice.default_local";
const CTRL_ML_MODE: &str = "voice.multilingual.mode";
const CTRL_ML_DEFAULT_LANG: &str = "voice.multilingual.default_language";
const CTRL_ML_FALLBACK_LANG: &str = "voice.multilingual.fallback_language";
const CTRL_ML_EN_VOICE: &str = "voice.multilingual.en_voice";
const CTRL_ML_EN_RATE: &str = "voice.multilingual.en_rate";
const CTRL_ML_HE_VOICE: &str = "voice.multilingual.he_voice";
const CTRL_ML_HE_RATE: &str = "voice.multilingual.he_rate";
const CTRL_ML_RU_VOICE: &str = "voice.multilingual.ru_voice";
const CTRL_ML_RU_RATE: &str = "voice.multilingual.ru_rate";
const CTRL_ML_AVAILABILITY: &str = "voice.multilingual.availability";
const CTRL_STATUS: &str = "preview.status";
const CTRL_RESET: &str = "reset_defaults";
const CTRL_READINESS_MODE: &str = "readiness.mode";
const CTRL_READINESS_PERMS: &str = "readiness.permissions";
const CTRL_READINESS_RECOVERY: &str = "readiness.recovery";
const CTRL_READINESS_UNSUPPORTED: &str = "readiness.unsupported";
const CTRL_ONBOARDING_GUIDE: &str = "onboarding.guide";
const CTRL_ONBOARDING_REMOVE: &str = "onboarding.uninstall";
const CTRL_ONBOARDING_RECHECK: &str = "runtime.recheck_readiness";
const CTRL_SESSION_TEST_VOICE: &str = "runtime.test_voice";
const CTRL_SESSION_STATE: &str = "runtime.session_state";
const CTRL_SESSION_DURATION: &str = "runtime.session_duration";
const CTRL_SESSION_START: &str = "runtime.start_test_session";
const CTRL_SESSION_STOP: &str = "runtime.stop_session";
const CTRL_SESSION_EMERGENCY: &str = "runtime.emergency_stop";
const CTRL_COMMAND_REFERENCE: &str = "runtime.command_reference";

/// Live state reported by the single opt-in runtime session controller wired
/// into the native macOS AppKit / Windows Win32 Control & Settings UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeSessionControlState {
    /// Default state: opt-in is OFF; permissions verified and ready when user starts.
    Inactive,
    /// Runtime session is initializing native adapters and speech engine.
    Starting { scope: String },
    /// Explicitly activated bounded or continuous opt-in reading session.
    TestSessionActive { duration_secs: u64, scope: String },
    /// Bounded or continuous session retired normally with all subscriptions/leases released.
    StoppedCleanly,
    /// Required OS permission is missing; explains exact permission without auto-starting.
    PermissionBlocked {
        missing_permission: String,
        guidance: String,
    },
    /// Runtime speech/accessibility capability is currently unavailable on this host.
    Unavailable { reason: String },
    /// A runtime error occurred and was contained/recovered without stranding input.
    ErrorRecovery { reason: String, recovered: bool },
    /// Independent emergency stop retired all subscriptions, hooks, and speech.
    EmergencyStopped,
}

impl RuntimeSessionControlState {
    pub fn is_active(&self) -> bool {
        matches!(self, Self::TestSessionActive { .. } | Self::Starting { .. })
    }

    pub fn can_start(&self) -> bool {
        matches!(
            self,
            Self::Inactive
                | Self::StoppedCleanly
                | Self::EmergencyStopped
                | Self::ErrorRecovery {
                    recovered: true,
                    ..
                }
        )
    }

    pub fn summary_text(&self) -> String {
        match self {
            Self::Inactive => {
                "Ready (Off by default — no live reader, audio, or keyboard capture is active)."
                    .into()
            }
            Self::Starting { scope } => format!("Starting AllAloud session ({scope})…"),
            Self::TestSessionActive {
                duration_secs: 0,
                scope,
            } => format!("Active reading session (continuous until Stop; {scope})."),
            Self::TestSessionActive {
                duration_secs,
                scope,
            } => format!("Active bounded reading session ({duration_secs}s limit; {scope})."),
            Self::StoppedCleanly => {
                "Stopped cleanly (0 active subscriptions; owner lease and input released).".into()
            }
            Self::PermissionBlocked {
                missing_permission,
                guidance,
            } => format!("Permission blocked ({missing_permission}): {guidance}"),
            Self::Unavailable { reason } => format!("Unavailable: {reason}"),
            Self::ErrorRecovery { reason, recovered } => {
                if *recovered {
                    format!("Recovered after error ({reason}); input fail-open and ready to retry.")
                } else {
                    format!("Error ({reason}); use Emergency Stop to guarantee recovery.")
                }
            }
            Self::EmergencyStopped => {
                "Emergency stopped (fail-open input restored; all speech and subscriptions retired)."
                    .into()
            }
        }
    }
}

/// Optional control bridge wiring the native Control & Settings UI directly to
/// the ONE runtime owner for explicit opt-in sessions, live settings reload,
/// readiness re-checks, and unconditional emergency stop.
pub trait RuntimeSessionControlPort {
    fn status(&self) -> RuntimeSessionControlState;
    fn start_bounded_test_session(&mut self, duration_secs: u64) -> Result<String, String>;
    fn start_with_settings(
        &mut self,
        duration_secs: Option<u64>,
        _settings: &Settings,
    ) -> Result<String, String> {
        self.start_bounded_test_session(duration_secs.unwrap_or(60))
    }
    fn reload_live_settings(&mut self, _settings: &Settings) -> Result<String, String> {
        Ok("Settings saved; new values apply on next session start.".into())
    }
    fn stop_session(&mut self) -> Result<String, String>;
    fn emergency_stop(&mut self) -> String;
    /// Speak a short, one-shot local voice test utterance using the provided
    /// draft settings without starting a global reading session or hook.
    fn test_voice(&mut self, _settings: &Settings) -> Result<String, String> {
        Err("Voice test is available only in the live AllAloud Control Center.".into())
    }
    fn recheck_readiness(&mut self) -> Option<RuntimeReadinessSummary> {
        None
    }
    /// Whether this controller drives a real native reader runtime (true) vs
    /// a settings-only lease stub (false). Never mislabel preview as live reader.
    fn is_live_reader_runtime(&self) -> bool {
        false
    }
    /// Route a UI event from a floating web tool dialog (`id >= 100`, such as
    /// Elements List or Virtual Find) directly to the live runtime worker.
    fn route_tool_ui_event(&mut self, _event: &FromUi) -> bool {
        false
    }
}

/// Single-owner, opt-in bounded test session controller backed directly by
/// [`SessionOwnerRegistry`] and [`SessionGate`]. Starts strictly `Inactive`
/// (never activates global keyboard hooks, unsolicited audio, or permission
/// prompts unattended).
pub struct SingleOwnerTestSessionControl {
    scope_label: String,
    registry: Arc<SessionOwnerRegistry>,
    lease: Option<SessionOwnerLease>,
    gate: Option<Arc<SessionGate>>,
    state: RuntimeSessionControlState,
    next_session_id: u64,
}

impl SingleOwnerTestSessionControl {
    pub fn new(scope_label: impl Into<String>, registry: Arc<SessionOwnerRegistry>) -> Self {
        Self {
            scope_label: scope_label.into(),
            registry,
            lease: None,
            gate: None,
            state: RuntimeSessionControlState::Inactive,
            next_session_id: 1,
        }
    }

    pub fn registry(&self) -> &Arc<SessionOwnerRegistry> {
        &self.registry
    }
}

impl Drop for SingleOwnerTestSessionControl {
    fn drop(&mut self) {
        if let Some(gate) = self.gate.take() {
            gate.retire();
        }
        self.lease = None;
    }
}

impl RuntimeSessionControlPort for SingleOwnerTestSessionControl {
    fn status(&self) -> RuntimeSessionControlState {
        self.state.clone()
    }

    fn start_bounded_test_session(&mut self, duration_secs: u64) -> Result<String, String> {
        if !(1..=60).contains(&duration_secs) {
            return Err("Refused: bounded test session duration must be 1–60 seconds.".into());
        }
        if self.state.is_active() || self.lease.is_some() {
            return Err("A bounded test session is already active.".into());
        }
        let Ok(lease) = self.registry.try_claim() else {
            return Err(
                "Refused: another runtime owner already holds the single session lease.".into(),
            );
        };
        let sid = self.next_session_id;
        self.next_session_id = self.next_session_id.saturating_add(1).max(1);
        self.gate = Some(SessionGate::new(sid));
        self.lease = Some(lease);
        self.state = RuntimeSessionControlState::TestSessionActive {
            duration_secs,
            scope: self.scope_label.clone(),
        };
        Ok(format!(
            "Started bounded opt-in test session ({duration_secs}s limit; {}; no global hook).",
            self.scope_label
        ))
    }

    fn stop_session(&mut self) -> Result<String, String> {
        if let Some(gate) = self.gate.take() {
            gate.retire();
        }
        self.lease = None;
        self.state = RuntimeSessionControlState::StoppedCleanly;
        Ok("Bounded test session stopped cleanly; owner lease released.".into())
    }

    fn emergency_stop(&mut self) -> String {
        if let Some(gate) = self.gate.take() {
            gate.retire();
        }
        self.lease = None;
        self.state = RuntimeSessionControlState::EmergencyStopped;
        "Emergency stop completed: fail-open input restored and owner lease released.".into()
    }
}

/// Concise, platform-supplied runtime & safety overview shown at the top of the
/// native Control & Settings dialog on macOS (AppKit) and Windows (Win32 `#32770`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeReadinessSummary {
    pub mode_summary: String,
    pub permissions_and_voices: String,
    pub shortcuts_and_recovery: String,
    pub unsupported_notice: String,
}

/// Outcome of inspecting `settings.toml` inside an isolated profile directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileLoadStatus {
    Fresh,
    Loaded,
    CorruptPreserved,
}

/// Portable, marker-guarded isolated settings directory with exclusive
/// single-owner lock protection (`.allaloud-isolated.lock`) and corrupt-file
/// non-clobber guarantees.
pub struct CanonicalIsolatedProfile {
    directory: PathBuf,
    lock_path: PathBuf,
}

fn refused(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg)
}

impl CanonicalIsolatedProfile {
    /// Create a brand-new canonical isolated settings directory and claim
    /// exclusive ownership via `.allaloud-isolated.lock`.
    pub fn create(path: &Path) -> io::Result<Self> {
        if !path.is_absolute() || path.file_name().is_none() {
            return Err(refused("isolated profile requires an absolute path"));
        }
        let parent = path
            .parent()
            .ok_or_else(|| refused("isolated profile requires a parent directory"))?;
        let canonical_parent = parent.canonicalize()?;
        if canonical_parent != parent || !canonical_parent.is_dir() {
            return Err(refused("isolated profile parent must be canonical"));
        }
        match fs::symlink_metadata(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            _ => return Err(refused("isolated profile directory must not already exist")),
        }
        fs::create_dir(path)?;
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() || path.canonicalize()? != path {
            return Err(refused("created isolated profile failed verification"));
        }
        let marker = path.join(ISOLATED_MARKER);
        {
            use std::io::Write;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&marker)?;
            file.write_all(ISOLATED_MARKER_CONTENT.as_bytes())?;
            file.sync_all()?;
        }
        let lock_path = acquire_owner_lock(path)?;
        let profile = Self {
            directory: path.to_path_buf(),
            lock_path,
        };
        profile.verify()?;
        Ok(profile)
    }

    /// Reopen an existing marked isolated directory. Refuses unmarked paths,
    /// symlinks, foreign files, and directories currently owned by another
    /// active settings session.
    pub fn reopen(path: &Path) -> io::Result<Self> {
        if !path.is_absolute() || path.file_name().is_none() {
            return Err(refused("isolated profile requires an absolute path"));
        }
        let parent = path
            .parent()
            .ok_or_else(|| refused("isolated profile requires a parent directory"))?;
        let canonical_parent = parent.canonicalize()?;
        if canonical_parent != parent || !canonical_parent.is_dir() {
            return Err(refused("isolated profile parent must be canonical"));
        }
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() || path.canonicalize()? != path {
            return Err(refused(
                "isolated profile path must be a canonical directory",
            ));
        }
        verify_directory_contents(path, false)?;
        let lock_path = acquire_owner_lock(path)?;
        let profile = Self {
            directory: path.to_path_buf(),
            lock_path,
        };
        profile.verify()?;
        Ok(profile)
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    pub fn verify(&self) -> io::Result<()> {
        let metadata = fs::symlink_metadata(&self.directory)?;
        if !metadata.is_dir()
            || metadata.file_type().is_symlink()
            || self.directory.canonicalize()? != self.directory
        {
            return Err(refused("isolated profile directory changed unexpectedly"));
        }
        verify_directory_contents(&self.directory, true)
    }

    /// Load canonical settings while explicitly distinguishing a fresh profile,
    /// a valid saved TOML file, and a corrupt TOML file (which is preserved
    /// untouched on disk while defaults are returned for safe display).
    pub fn load_with_status(&self) -> io::Result<(Settings, ProfileLoadStatus)> {
        self.verify()?;
        let toml_path = self.directory.join("settings.toml");
        if !toml_path.exists() {
            return Ok((Settings::default(), ProfileLoadStatus::Fresh));
        }
        let raw = fs::read_to_string(&toml_path)?;
        if toml::from_str::<toml::Value>(&raw).is_err() {
            return Ok((Settings::default(), ProfileLoadStatus::CorruptPreserved));
        }
        let loaded = SettingsFolder::at(&self.directory)
            .load()
            .resolve(None, None);
        Ok((loaded, ProfileLoadStatus::Loaded))
    }

    /// Persist canonical settings via `SettingsFolder` and verify exact
    /// round-trip readback. Strictly refuses to clobber a corrupt TOML file.
    pub fn save(&self, settings: &Settings) -> io::Result<()> {
        self.verify()?;
        let toml_path = self.directory.join("settings.toml");
        if toml_path.exists() {
            let raw = fs::read_to_string(&toml_path)?;
            if toml::from_str::<toml::Value>(&raw).is_err() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "refusing to overwrite corrupt settings.toml",
                ));
            }
        }
        SettingsFolder::at(&self.directory).save(&SettingsLayers::with_global(settings));
        self.verify()?;
        let readback = SettingsFolder::at(&self.directory)
            .load()
            .resolve(None, None);
        if readback != *settings {
            return Err(io::Error::other("isolated settings readback did not match"));
        }
        Ok(())
    }
}

impl Drop for CanonicalIsolatedProfile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.lock_path);
    }
}

fn acquire_owner_lock(dir: &Path) -> io::Result<PathBuf> {
    let lock_path = dir.join(ISOLATED_LOCK);
    use std::io::Write;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lock_path)
        .map_err(|e| {
            if e.kind() == io::ErrorKind::AlreadyExists {
                io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "isolated profile is already open by another settings owner",
                )
            } else {
                e
            }
        })?;
    let _ = writeln!(file, "pid={}", std::process::id());
    let _ = file.sync_all();
    Ok(lock_path)
}

fn verify_directory_contents(dir: &Path, expect_lock: bool) -> io::Result<()> {
    let mut saw_marker = false;
    let mut saw_lock = false;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let allowed = name == "settings.toml" || name == ISOLATED_MARKER || name == ISOLATED_LOCK;
        if !allowed || !entry.file_type()?.is_file() {
            return Err(refused("unexpected entry in isolated profile directory"));
        }
        if name == ISOLATED_MARKER {
            let marker_text = fs::read_to_string(entry.path())?;
            if marker_text != ISOLATED_MARKER_CONTENT {
                return Err(refused("isolated profile marker mismatch"));
            }
            saw_marker = true;
        }
        if name == ISOLATED_LOCK {
            saw_lock = true;
        }
    }
    if !saw_marker {
        return Err(refused("missing isolated profile marker"));
    }
    if expect_lock && !saw_lock {
        return Err(refused("isolated profile owner lock missing"));
    }
    Ok(())
}

/// Backing choice item mapping a UI dropdown option index to an optional voice ID.
#[derive(Debug, Clone, PartialEq, Eq)]
struct VoiceOption {
    label: String,
    id: Option<String>,
    selectable_local: bool,
}

/// Canonical settings dialog controller wired to `Settings`, `MultilingualSettings`,
/// the live native voice catalog, and optional marker-guarded isolated persistence.
pub struct CanonicalSettingsController {
    provider: Provider,
    catalog: Vec<OwnedCatalogVoice>,
    readiness: Option<RuntimeReadinessSummary>,
    runtime_control: Option<Box<dyn RuntimeSessionControlPort>>,
    selected_duration_idx: usize,
    committed: Settings,
    draft: Settings,
    profile: Option<CanonicalIsolatedProfile>,
    load_status: ProfileLoadStatus,
    active: Option<u32>,
    generation: u32,
    status: String,
    default_voice_options: Vec<VoiceOption>,
    en_voice_options: Vec<VoiceOption>,
    he_voice_options: Vec<VoiceOption>,
    ru_voice_options: Vec<VoiceOption>,
}

impl CanonicalSettingsController {
    pub fn new(
        provider: Provider,
        catalog: Vec<OwnedCatalogVoice>,
        profile: Option<CanonicalIsolatedProfile>,
    ) -> Self {
        Self::with_readiness_and_control(provider, catalog, profile, None, None)
    }

    pub fn with_readiness(
        provider: Provider,
        catalog: Vec<OwnedCatalogVoice>,
        profile: Option<CanonicalIsolatedProfile>,
        readiness: Option<RuntimeReadinessSummary>,
    ) -> Self {
        Self::with_readiness_and_control(provider, catalog, profile, readiness, None)
    }

    pub fn with_readiness_and_control(
        provider: Provider,
        catalog: Vec<OwnedCatalogVoice>,
        profile: Option<CanonicalIsolatedProfile>,
        readiness: Option<RuntimeReadinessSummary>,
        runtime_control: Option<Box<dyn RuntimeSessionControlPort>>,
    ) -> Self {
        let (settings, load_status) = match profile.as_ref() {
            Some(p) => p
                .load_with_status()
                .unwrap_or((Settings::default(), ProfileLoadStatus::CorruptPreserved)),
            None => (Settings::default(), ProfileLoadStatus::Fresh),
        };
        let default_duration_idx = if runtime_control
            .as_ref()
            .is_some_and(|c| c.is_live_reader_runtime())
        {
            3
        } else {
            0
        };
        let mut ctrl = Self {
            provider,
            catalog,
            readiness,
            runtime_control,
            selected_duration_idx: default_duration_idx,
            committed: settings.clone(),
            draft: settings,
            profile,
            load_status,
            active: None,
            generation: 0,
            status: String::new(),
            default_voice_options: Vec::new(),
            en_voice_options: Vec::new(),
            he_voice_options: Vec::new(),
            ru_voice_options: Vec::new(),
        };
        ctrl.rebuild_voice_options();
        ctrl
    }

    pub fn runtime_state(&self) -> Option<RuntimeSessionControlState> {
        self.runtime_control.as_ref().map(|c| c.status())
    }

    /// Forward a `FromUi` event belonging to a floating web tool dialog (`id >= 100`)
    /// directly to the live runtime worker without affecting Control Center state.
    pub fn route_tool_ui_event(&mut self, event: &FromUi) -> bool {
        self.runtime_control
            .as_mut()
            .is_some_and(|c| c.route_tool_ui_event(event))
    }

    fn selected_duration_secs(&self) -> Option<u64> {
        match self.selected_duration_idx {
            0 => Some(15),
            1 => Some(30),
            2 => Some(60),
            3 => None,
            _ => Some(15),
        }
    }

    pub fn committed(&self) -> &Settings {
        &self.committed
    }

    pub fn draft(&self) -> &Settings {
        &self.draft
    }

    pub fn load_status(&self) -> ProfileLoadStatus {
        self.load_status
    }

    pub fn status_text(&self) -> &str {
        &self.status
    }

    pub fn dirty(&self) -> bool {
        self.draft != self.committed
    }

    /// Synchronize a live in-session speech rate change (e.g. from `Ctrl+Alt+PageUp/Down`
    /// or `Ctrl+Shift+Cmd+]/[`) into Control Center draft/committed settings and
    /// isolated profile persistence (preserving corrupt files untouched), returning
    /// UI updates if the Control Center dialog is open.
    pub fn sync_live_voice_rate(&mut self, updated_voice: &VoiceSettings) -> Vec<ToUi> {
        let clamped_default = updated_voice.rate.clamp(-10, 10);
        self.draft.voice.rate = clamped_default;
        self.committed.voice.rate = clamped_default;

        if let Some(ref updated_ml) = updated_voice.multilingual {
            for target_ml in [
                self.draft.voice.multilingual.as_mut(),
                self.committed.voice.multilingual.as_mut(),
            ]
            .into_iter()
            .flatten()
            {
                if let (Some(dst), Some(src)) = (
                    target_ml.voices.english.as_mut(),
                    updated_ml.voices.english.as_ref(),
                ) {
                    dst.rate = src.rate.clamp(-10, 10);
                }
                if let (Some(dst), Some(src)) = (
                    target_ml.voices.hebrew.as_mut(),
                    updated_ml.voices.hebrew.as_ref(),
                ) {
                    dst.rate = src.rate.clamp(-10, 10);
                }
                if let (Some(dst), Some(src)) = (
                    target_ml.voices.russian.as_mut(),
                    updated_ml.voices.russian.as_ref(),
                ) {
                    dst.rate = src.rate.clamp(-10, 10);
                }
            }
        }

        if let Some(profile) = &self.profile {
            if let Err(err) = profile.save(&self.committed) {
                self.status = if err.kind() == io::ErrorKind::InvalidData {
                    "Live speech rate applied (corrupt settings.toml preserved untouched).".into()
                } else {
                    "Live speech rate applied for this session.".into()
                };
            } else {
                self.status = format!(
                    "Live speech rate saved ({}%).",
                    (50 + clamped_default * 5).clamp(5, 100)
                );
            }
        } else {
            self.status = format!(
                "Live speech rate updated ({}%).",
                (50 + clamped_default * 5).clamp(5, 100)
            );
        }

        let Some(id) = self.active else {
            return Vec::new();
        };
        let mut msgs = vec![ToUi::DialogSet {
            id,
            control: "voice.rate".into(),
            value: Value::Number(clamped_default),
        }];
        if let Some(ref ml) = self.draft.voice.multilingual {
            if let Some(ref en) = ml.voices.english {
                msgs.push(ToUi::DialogSet {
                    id,
                    control: CTRL_ML_EN_RATE.into(),
                    value: Value::Number(i32::from(en.rate)),
                });
            }
            if let Some(ref he) = ml.voices.hebrew {
                msgs.push(ToUi::DialogSet {
                    id,
                    control: CTRL_ML_HE_RATE.into(),
                    value: Value::Number(i32::from(he.rate)),
                });
            }
            if let Some(ref ru) = ml.voices.russian {
                msgs.push(ToUi::DialogSet {
                    id,
                    control: CTRL_ML_RU_RATE.into(),
                    value: Value::Number(i32::from(ru.rate)),
                });
            }
        }
        msgs.extend(self.status_messages(id));
        msgs
    }

    fn effective_ml(&self) -> MultilingualSettings {
        self.draft.voice.multilingual.clone().unwrap_or_default()
    }

    fn build_options_for(
        &self,
        lang: Option<ConfigLanguage>,
        selected_id: Option<&str>,
    ) -> Vec<VoiceOption> {
        let mut options = Vec::new();
        options.push(VoiceOption {
            label: if lang.is_none() {
                "System Default (local)".to_owned()
            } else {
                "Not set".to_owned()
            },
            id: None,
            selectable_local: true,
        });

        for v in &self.catalog {
            if v.provider != self.provider || !v.is_verified_local() {
                continue;
            }
            if let Some(wanted_lang) = lang {
                if v.supported_language() != Some(wanted_lang) {
                    continue;
                }
            }
            let locale = v.language_tag.as_deref().unwrap_or("unknown");
            let novelty = if v.is_novelty { " [novelty]" } else { "" };
            options.push(VoiceOption {
                label: format!("{} ({locale}, local){novelty}", v.display_name),
                id: Some(v.opaque_id.clone()),
                selectable_local: true,
            });
        }

        // If a persisted voice is missing or RemoteOnly/DownloadRequired,
        // surface it explicitly as unavailable instead of hiding or silently
        // substituting an online voice.
        if let Some(sel) = selected_id.filter(|s| !s.is_empty()) {
            let already_listed = options.iter().any(|o| o.id.as_deref() == Some(sel));
            if !already_listed {
                let reason =
                    self.catalog
                        .iter()
                        .find(|v| v.opaque_id == sel)
                        .map_or("not installed", |v| match v.availability {
                            Availability::RemoteOnly => "online-only, refused offline",
                            Availability::DownloadRequired => "download required",
                            Availability::Unknown => "unverified availability",
                            Availability::VerifiedInstalledLocal => {
                                "different language or provider"
                            }
                        });
                options.push(VoiceOption {
                    label: format!("Unavailable ({reason}): {sel}"),
                    id: Some(sel.to_owned()),
                    selectable_local: false,
                });
            }
        }
        options
    }

    fn rebuild_voice_options(&mut self) {
        let ml = self.effective_ml();
        self.default_voice_options =
            self.build_options_for(None, self.draft.voice.voice.as_deref());
        self.en_voice_options = self.build_options_for(
            Some(ConfigLanguage::English),
            ml.voices.english.as_ref().map(|c| c.id.as_str()),
        );
        self.he_voice_options = self.build_options_for(
            Some(ConfigLanguage::Hebrew),
            ml.voices.hebrew.as_ref().map(|c| c.id.as_str()),
        );
        self.ru_voice_options = self.build_options_for(
            Some(ConfigLanguage::Russian),
            ml.voices.russian.as_ref().map(|c| c.id.as_str()),
        );
    }

    fn availability_summary(&self) -> String {
        let ml = self.effective_ml();
        let default_rate = i16::try_from(self.draft.voice.rate).unwrap_or(0);
        let Ok(res) = resolve_with_safe_fallback(
            Some(&ml),
            self.draft.voice.voice.as_deref(),
            default_rate,
            self.provider,
            &self.catalog,
            1,
            true,
        ) else {
            return "Voice catalog validation failed.".to_owned();
        };

        let status_word = |s: VoiceStatus| match s {
            VoiceStatus::Ready => "local ready",
            VoiceStatus::MissingSelection => "not set",
            VoiceStatus::InvalidSelection => "invalid",
            VoiceStatus::DifferentProvider => "other provider",
            VoiceStatus::NotInstalled => "not installed",
            VoiceStatus::AmbiguousIdentity => "ambiguous",
            VoiceStatus::UnknownOrWrongLocale => "wrong locale",
            VoiceStatus::DownloadRequired => "download required",
            VoiceStatus::RemoteOnly => "online-only blocked",
            VoiceStatus::UnverifiedAvailability => "unverified",
        };
        let mode_label = match ml.mode {
            ConfigMode::Off => "Off (single default voice)",
            ConfigMode::MetadataOnly => "Metadata only",
            ConfigMode::Auto => "Automatic (EN/HE/RU)",
        };
        let fallback_note = if res.fallback_notices.is_empty() {
            match ml.fallback_language {
                Some(l) => format!("Fallback: {l:?}."),
                None => "Fallback: refuse unavailable unless local default applies.".to_owned(),
            }
        } else {
            let parts: Vec<String> = res
                .fallback_notices
                .iter()
                .map(|n| {
                    let who = n
                        .language
                        .map_or_else(|| "Default".to_owned(), |l| format!("{l:?}"));
                    let act = match &n.action {
                        FallbackAction::ConfiguredFallbackLanguage(l) => {
                            format!("fallback to {l:?}")
                        }
                        FallbackAction::VerifiedLocalDefault { .. } => {
                            "safe local default fallback".to_owned()
                        }
                        FallbackAction::RefusedNoLocalVoice => {
                            "refused (no local voice)".to_owned()
                        }
                    };
                    format!("{who}: {} -> {act}", status_word(n.status))
                })
                .collect();
            parts.join("; ")
        };
        let [s_en, s_he, s_ru] = res.statuses;
        if ml.mode == ConfigMode::Off {
            let def_ok = res.default_voice.is_some();
            format!(
                "Mode: {mode_label}. Default local voice: {}. {fallback_note}",
                if def_ok {
                    "verified local"
                } else {
                    "unavailable"
                }
            )
        } else {
            format!(
                "Mode: {mode_label}. EN: {}, HE: {}, RU: {}. {fallback_note}",
                status_word(s_en),
                status_word(s_he),
                status_word(s_ru)
            )
        }
    }

    fn selected_index(options: &[VoiceOption], id: Option<&str>) -> usize {
        options
            .iter()
            .position(|o| o.id.as_deref() == id)
            .unwrap_or(0)
    }

    fn spec(&self, id: u32) -> DialogSpec {
        let ml = self.effective_ml();
        let is_live_beta = self
            .runtime_control
            .as_ref()
            .is_some_and(|c| c.is_live_reader_runtime());
        let notice_text = if is_live_beta {
            "AllAloud Private Beta stays Off by default until you press Start Session. VoiceOver / NVDA / JAWS remain available independently."
        } else {
            "Isolated AllAloud settings preview. No live screen reader, speech or keyboard hook is active. Changes never alter your production profile."
        };
        let mut controls = vec![control(
            "preview.notice",
            "",
            ControlKind::Message {
                text: notice_text.into(),
            },
            true,
        )];

        if let Some(readiness) = &self.readiness {
            controls.push(control(
                "overview",
                "Guided Setup, Permissions & Safety",
                ControlKind::Group,
                true,
            ));
            controls.push(control(
                CTRL_READINESS_MODE,
                "Mode",
                ControlKind::Note {
                    text: readiness.mode_summary.clone(),
                },
                true,
            ));
            controls.push(control(
                CTRL_READINESS_PERMS,
                "Permissions & voices",
                ControlKind::Note {
                    text: readiness.permissions_and_voices.clone(),
                },
                true,
            ));
            controls.push(control(
                CTRL_ONBOARDING_GUIDE,
                "Activation",
                ControlKind::Note {
                    text: "Starts Off by default. Permissions never auto-start reading; press Start to begin or Stop / Emergency Stop anytime.".into(),
                },
                true,
            ));
            controls.push(control(
                CTRL_READINESS_RECOVERY,
                "Shortcuts & recovery",
                ControlKind::Note {
                    text: readiness.shortcuts_and_recovery.clone(),
                },
                true,
            ));
            controls.push(control(
                CTRL_READINESS_UNSUPPORTED,
                "Safety",
                ControlKind::Note {
                    text: readiness.unsupported_notice.clone(),
                },
                true,
            ));
            controls.push(control(
                CTRL_ONBOARDING_REMOVE,
                "Remove",
                ControlKind::Note {
                    text: "Portable only: no login item or system service. Quit AllAloud and delete its folder to uninstall.".into(),
                },
                true,
            ));
        }

        if let Some(ref rt_ctrl) = self.runtime_control {
            let st = rt_ctrl.status();
            let active = st.is_active();
            let can_start = st.can_start();
            controls.push(control(
                "session_control",
                if is_live_beta {
                    "AllAloud Reader Session (Opt-In)"
                } else {
                    "Runtime Control (Opt-In Bounded Test Session)"
                },
                ControlKind::Group,
                true,
            ));
            controls.push(control(
                CTRL_SESSION_STATE,
                "Runtime status",
                ControlKind::Text {
                    text: st.summary_text(),
                },
                true,
            ));
            controls.push(control(
                CTRL_SESSION_DURATION,
                "Session limit",
                ControlKind::Choice {
                    options: vec![
                        "15 seconds (bounded)".into(),
                        "30 seconds (bounded)".into(),
                        "60 seconds (bounded)".into(),
                        "Continuous (until Stop)".into(),
                    ],
                    selected: self.selected_duration_idx,
                },
                !active,
            ));
            controls.push(control(
                CTRL_ONBOARDING_RECHECK,
                "Re-check Permissions & Voices",
                ControlKind::Button { default: false },
                !active,
            ));
            controls.push(control(
                CTRL_SESSION_TEST_VOICE,
                "Test Voice",
                ControlKind::Button { default: false },
                !active && !matches!(st, RuntimeSessionControlState::Unavailable { .. }),
            ));
            controls.push(control(
                CTRL_SESSION_START,
                if is_live_beta {
                    "Start AllAloud Session"
                } else {
                    "Start Bounded Test Session"
                },
                ControlKind::Button { default: false },
                can_start,
            ));
            controls.push(control(
                CTRL_SESSION_STOP,
                "Stop Session",
                ControlKind::Button { default: false },
                active,
            ));
            controls.push(control(
                CTRL_SESSION_EMERGENCY,
                "Emergency Stop (Fail-Open)",
                ControlKind::Button { default: false },
                true,
            ));
            controls.push(control(
                CTRL_COMMAND_REFERENCE,
                "Command Reference",
                ControlKind::Button { default: false },
                true,
            ));
        }

        // Speech group
        controls.push(control("speech", "Speech", ControlKind::Group, true));
        controls.push(control(
            CTRL_DEFAULT_VOICE,
            "Default local voice",
            ControlKind::Choice {
                options: self
                    .default_voice_options
                    .iter()
                    .map(|o| o.label.clone())
                    .collect(),
                selected: Self::selected_index(
                    &self.default_voice_options,
                    self.draft.voice.voice.as_deref(),
                ),
            },
            true,
        ));
        controls.extend(
            SPEECH_REGISTRY_FIELDS
                .iter()
                .filter_map(|fid| registry_field(&self.draft, fid)),
        );

        // Multilingual Speech group
        controls.push(control(
            "multilingual",
            "Multilingual Speech",
            ControlKind::Group,
            true,
        ));
        controls.push(control(
            CTRL_ML_MODE,
            "Language switching mode",
            ControlKind::Choice {
                options: vec![
                    "Off (single voice)".into(),
                    "Metadata only".into(),
                    "Automatic (English / Hebrew / Russian)".into(),
                ],
                selected: mode_to_index(ml.mode),
            },
            true,
        ));
        controls.push(control(
            CTRL_ML_DEFAULT_LANG,
            "Default language",
            ControlKind::Choice {
                options: vec!["English".into(), "Hebrew".into(), "Russian".into()],
                selected: lang_to_index(ml.default_language),
            },
            true,
        ));
        controls.push(control(
            CTRL_ML_FALLBACK_LANG,
            "Fallback language",
            ControlKind::Choice {
                options: vec![
                    "None (safe local default / refuse)".into(),
                    "English".into(),
                    "Hebrew".into(),
                    "Russian".into(),
                ],
                selected: fallback_to_index(ml.fallback_language),
            },
            true,
        ));
        controls.push(control(
            CTRL_ML_EN_VOICE,
            "English local voice",
            ControlKind::Choice {
                options: self
                    .en_voice_options
                    .iter()
                    .map(|o| o.label.clone())
                    .collect(),
                selected: Self::selected_index(
                    &self.en_voice_options,
                    ml.voices.english.as_ref().map(|c| c.id.as_str()),
                ),
            },
            true,
        ));
        controls.push(control(
            CTRL_ML_EN_RATE,
            "English rate",
            ControlKind::Slider {
                min: -10,
                max: 10,
                value: i32::from(ml.voices.english.as_ref().map_or(0, |c| c.rate)),
            },
            true,
        ));
        controls.push(control(
            CTRL_ML_HE_VOICE,
            "Hebrew local voice",
            ControlKind::Choice {
                options: self
                    .he_voice_options
                    .iter()
                    .map(|o| o.label.clone())
                    .collect(),
                selected: Self::selected_index(
                    &self.he_voice_options,
                    ml.voices.hebrew.as_ref().map(|c| c.id.as_str()),
                ),
            },
            true,
        ));
        controls.push(control(
            CTRL_ML_HE_RATE,
            "Hebrew rate",
            ControlKind::Slider {
                min: -10,
                max: 10,
                value: i32::from(ml.voices.hebrew.as_ref().map_or(0, |c| c.rate)),
            },
            true,
        ));
        controls.push(control(
            CTRL_ML_RU_VOICE,
            "Russian local voice",
            ControlKind::Choice {
                options: self
                    .ru_voice_options
                    .iter()
                    .map(|o| o.label.clone())
                    .collect(),
                selected: Self::selected_index(
                    &self.ru_voice_options,
                    ml.voices.russian.as_ref().map(|c| c.id.as_str()),
                ),
            },
            true,
        ));
        controls.push(control(
            CTRL_ML_RU_RATE,
            "Russian rate",
            ControlKind::Slider {
                min: -10,
                max: 10,
                value: i32::from(ml.voices.russian.as_ref().map_or(0, |c| c.rate)),
            },
            true,
        ));
        controls.push(control(
            CTRL_ML_AVAILABILITY,
            "Voice availability",
            ControlKind::Note {
                text: self.availability_summary(),
            },
            true,
        ));

        // Reading & Typing groups
        for (group, title, fields) in [
            ("reading", "Reading & verbosity", READING_REGISTRY_FIELDS),
            ("typing", "Typing & interaction", TYPING_REGISTRY_FIELDS),
        ] {
            controls.push(control(group, title, ControlKind::Group, true));
            controls.extend(
                fields
                    .iter()
                    .filter_map(|fid| registry_field(&self.draft, fid)),
            );
        }

        controls.push(control(
            CTRL_STATUS,
            "Status",
            ControlKind::Text {
                text: self.status.clone(),
            },
            true,
        ));
        controls.extend([
            control(
                CTRL_RESET,
                "Reset to Defaults",
                ControlKind::Button { default: false },
                true,
            ),
            control(
                "apply",
                "Apply",
                ControlKind::Button { default: false },
                self.dirty(),
            ),
            control(
                "cancel",
                "Cancel",
                ControlKind::Button { default: false },
                true,
            ),
            control("ok", "Done", ControlKind::Button { default: true }, true),
        ]);

        let dialog_title = if is_live_beta {
            "AllAloud Control Center"
        } else {
            "AllAloud Settings Preview"
        };
        DialogSpec {
            id,
            title: dialog_title.into(),
            controls,
            keys: vec![],
        }
    }

    pub fn open(&mut self) -> Option<ToUi> {
        let id = if let Some(id) = self.active {
            id
        } else {
            self.generation = self.generation.checked_add(1)?;
            self.active = Some(self.generation);
            self.draft = self.committed.clone();
            self.rebuild_voice_options();
            self.status = match self.load_status {
                ProfileLoadStatus::CorruptPreserved => {
                    "Corrupt settings.toml detected: loaded safe defaults and preserved the original file untouched.".into()
                }
                _ if self.profile.is_some() => {
                    "Apply saves to the isolated preview profile.".into()
                }
                _ => "Apply retains settings for this preview session only.".into(),
            };
            self.generation
        };
        Some(ToUi::DialogShow {
            dialog: self.spec(id),
        })
    }

    fn status_messages(&self, id: u32) -> Vec<ToUi> {
        let mut msgs = vec![
            ToUi::DialogSet {
                id,
                control: CTRL_ML_AVAILABILITY.into(),
                value: Value::Text(self.availability_summary()),
            },
            ToUi::DialogSet {
                id,
                control: CTRL_STATUS.into(),
                value: Value::Text(self.status.clone()),
            },
            ToUi::DialogEnable {
                id,
                control: "apply".into(),
                enabled: self.dirty(),
            },
        ];
        if let Some(ref readiness) = self.readiness {
            msgs.push(ToUi::DialogSet {
                id,
                control: CTRL_READINESS_MODE.into(),
                value: Value::Text(readiness.mode_summary.clone()),
            });
            msgs.push(ToUi::DialogSet {
                id,
                control: CTRL_READINESS_PERMS.into(),
                value: Value::Text(readiness.permissions_and_voices.clone()),
            });
        }
        if let Some(ref rt_ctrl) = self.runtime_control {
            let st = rt_ctrl.status();
            let active = st.is_active();
            let can_start = st.can_start();
            msgs.push(ToUi::DialogSet {
                id,
                control: CTRL_SESSION_STATE.into(),
                value: Value::Text(st.summary_text()),
            });
            msgs.push(ToUi::DialogEnable {
                id,
                control: CTRL_SESSION_DURATION.into(),
                enabled: !active,
            });
            msgs.push(ToUi::DialogEnable {
                id,
                control: CTRL_ONBOARDING_RECHECK.into(),
                enabled: !active,
            });
            msgs.push(ToUi::DialogEnable {
                id,
                control: CTRL_SESSION_TEST_VOICE.into(),
                enabled: !active && !matches!(st, RuntimeSessionControlState::Unavailable { .. }),
            });
            msgs.push(ToUi::DialogEnable {
                id,
                control: CTRL_SESSION_START.into(),
                enabled: can_start,
            });
            msgs.push(ToUi::DialogEnable {
                id,
                control: CTRL_SESSION_STOP.into(),
                enabled: active,
            });
        }
        msgs
    }

    fn sync_all_controls(&self, id: u32) -> Vec<ToUi> {
        let spec = self.spec(id);
        let mut out = Vec::new();
        for ctrl in spec.controls {
            let value = match ctrl.kind {
                ControlKind::Slider { value, .. } => Some(Value::Number(value)),
                ControlKind::Choice { selected, .. } => Some(Value::Selected(selected)),
                ControlKind::CheckBox { checked } => Some(Value::Checked(checked)),
                ControlKind::Text { text } | ControlKind::Note { text } => Some(Value::Text(text)),
                _ => None,
            };
            if let Some(v) = value {
                out.push(ToUi::DialogSet {
                    id,
                    control: ctrl.id,
                    value: v,
                });
            }
        }
        out.push(ToUi::DialogEnable {
            id,
            control: "apply".into(),
            enabled: self.dirty(),
        });
        out
    }

    fn ensure_ml_mut(&mut self) -> &mut MultilingualSettings {
        self.draft
            .voice
            .multilingual
            .get_or_insert_with(MultilingualSettings::default)
    }

    fn apply_voice_selection(&mut self, control_id: &str, selected_idx: usize) -> bool {
        match control_id {
            CTRL_DEFAULT_VOICE => {
                let Some(opt) = self.default_voice_options.get(selected_idx) else {
                    return false;
                };
                if !opt.selectable_local {
                    return false;
                }
                self.draft.voice.voice = opt.id.clone();
                true
            }
            CTRL_ML_MODE => {
                let Some(mode) = index_to_mode(selected_idx) else {
                    return false;
                };
                self.ensure_ml_mut().mode = mode;
                true
            }
            CTRL_ML_DEFAULT_LANG => {
                let Some(lang) = index_to_lang(selected_idx) else {
                    return false;
                };
                self.ensure_ml_mut().default_language = lang;
                true
            }
            CTRL_ML_FALLBACK_LANG => {
                let Some(fb) = index_to_fallback(selected_idx) else {
                    return false;
                };
                self.ensure_ml_mut().fallback_language = fb;
                true
            }
            CTRL_ML_EN_VOICE | CTRL_ML_HE_VOICE | CTRL_ML_RU_VOICE => {
                let (opts, lang) = match control_id {
                    CTRL_ML_EN_VOICE => (&self.en_voice_options, ConfigLanguage::English),
                    CTRL_ML_HE_VOICE => (&self.he_voice_options, ConfigLanguage::Hebrew),
                    _ => (&self.ru_voice_options, ConfigLanguage::Russian),
                };
                let Some(opt) = opts.get(selected_idx) else {
                    return false;
                };
                if !opt.selectable_local {
                    return false;
                }
                let chosen_id = opt.id.clone();
                let provider = self.provider;
                let ml = self.ensure_ml_mut();
                let slot = match lang {
                    ConfigLanguage::English => &mut ml.voices.english,
                    ConfigLanguage::Hebrew => &mut ml.voices.hebrew,
                    ConfigLanguage::Russian => &mut ml.voices.russian,
                };
                let existing_rate = slot.as_ref().map_or(0, |c| c.rate);
                *slot = chosen_id.map(|id| VoiceChoice {
                    provider,
                    id,
                    rate: existing_rate,
                });
                true
            }
            _ => false,
        }
    }

    fn apply_lang_rate(&mut self, control_id: &str, value: i32) -> bool {
        if !(-10..=10).contains(&value) {
            return false;
        }
        let Ok(rate) = i16::try_from(value) else {
            return false;
        };
        let lang = match control_id {
            CTRL_ML_EN_RATE => ConfigLanguage::English,
            CTRL_ML_HE_RATE => ConfigLanguage::Hebrew,
            CTRL_ML_RU_RATE => ConfigLanguage::Russian,
            _ => return false,
        };
        let ml = self.ensure_ml_mut();
        let slot = match lang {
            ConfigLanguage::English => &mut ml.voices.english,
            ConfigLanguage::Hebrew => &mut ml.voices.hebrew,
            ConfigLanguage::Russian => &mut ml.voices.russian,
        };
        if let Some(choice) = slot.as_mut() {
            choice.rate = rate;
            true
        } else {
            false
        }
    }

    fn apply_draft(&mut self) -> bool {
        // Normalize empty Off multilingual config if untouched; keep explicit Off when configured.
        if let Some(ref ml) = self.draft.voice.multilingual {
            if ml.mode == ConfigMode::Off
                && ml.voices == LanguageVoices::default()
                && ml.fallback_language.is_none()
                && ml.default_language == ConfigLanguage::English
            {
                // Retain explicit Off only if user changed something or keep canonical None for defaults.
                if self.committed.voice.multilingual.is_none() {
                    self.draft.voice.multilingual = None;
                }
            }
        }
        if let Some(profile) = &self.profile {
            if let Err(err) = profile.save(&self.draft) {
                self.status = if err.kind() == io::ErrorKind::InvalidData {
                    "Refused to overwrite corrupt settings.toml; original file preserved untouched."
                        .into()
                } else {
                    "Could not verify the isolated settings save. Changes remain unapplied.".into()
                };
                return false;
            }
        }
        self.committed = self.draft.clone();
        let live_note = if let Some(ref mut rt_ctrl) = self.runtime_control {
            if rt_ctrl.status().is_active() {
                match rt_ctrl.reload_live_settings(&self.committed) {
                    Ok(msg) | Err(msg) => Some(msg),
                }
            } else {
                None
            }
        } else {
            None
        };
        self.status = if let Some(note) = live_note {
            note
        } else if self.profile.is_some() {
            "Applied to the isolated AllAloud profile.".into()
        } else {
            "Applied for this session only.".into()
        };
        true
    }

    fn cancel(&mut self) {
        self.draft = self.committed.clone();
        self.active = None;
    }

    pub fn event(&mut self, event: &FromUi) -> Vec<ToUi> {
        match event {
            FromUi::MainMenuCommand { id } if id == "settings_center" => {
                self.open().into_iter().collect()
            }
            FromUi::DialogChanged { id, control, value } if self.active == Some(*id) => {
                if control == CTRL_SESSION_DURATION {
                    if let Value::Selected(idx) = value {
                        if *idx <= 3 {
                            self.selected_duration_idx = *idx;
                        }
                    }
                    return self.status_messages(*id);
                }
                let mut changed = false;
                if let Value::Selected(idx) = value {
                    changed = self.apply_voice_selection(control, *idx);
                }
                if !changed {
                    if let Value::Number(n) = value {
                        changed = self.apply_lang_rate(control, *n);
                    }
                }
                if !changed {
                    if let Some(val) = registry_settings_value(control, value) {
                        changed = registry::set(&mut self.draft, control, val);
                    }
                }
                if changed {
                    self.status = if self.dirty() {
                        "Unsaved preview changes.".into()
                    } else {
                        "No unapplied preview changes.".into()
                    };
                }
                self.status_messages(*id)
            }
            FromUi::DialogPressed { id, control }
                if self.active == Some(*id) && control == CTRL_ONBOARDING_RECHECK =>
            {
                if let Some(ref mut rt_ctrl) = self.runtime_control {
                    if let Some(updated) = rt_ctrl.recheck_readiness() {
                        self.readiness = Some(updated);
                    }
                    let st = rt_ctrl.status();
                    self.status = format!(
                        "Re-checked permissions and local voices (session remains Off until started): {}",
                        st.summary_text()
                    );
                } else {
                    self.status = "Readiness check unavailable in settings-only mode.".into();
                }
                self.status_messages(*id)
            }
            FromUi::DialogPressed { id, control }
                if self.active == Some(*id) && control == CTRL_SESSION_TEST_VOICE =>
            {
                let settings_snapshot = self.draft.clone();
                if let Some(ref mut rt_ctrl) = self.runtime_control {
                    self.status = match rt_ctrl.test_voice(&settings_snapshot) {
                        Ok(msg) | Err(msg) => msg,
                    };
                } else {
                    self.status = "Voice test is unavailable in settings-only preview.".into();
                }
                self.status_messages(*id)
            }
            FromUi::DialogPressed { id, control }
                if self.active == Some(*id) && control == CTRL_SESSION_START =>
            {
                let secs = self.selected_duration_secs();
                let settings_snapshot = self.draft.clone();
                if let Some(ref mut rt_ctrl) = self.runtime_control {
                    self.status = match rt_ctrl.start_with_settings(secs, &settings_snapshot) {
                        Ok(msg) | Err(msg) => msg,
                    };
                }
                self.status_messages(*id)
            }
            FromUi::DialogPressed { id, control }
                if self.active == Some(*id) && control == CTRL_SESSION_STOP =>
            {
                if let Some(ref mut rt_ctrl) = self.runtime_control {
                    self.status = match rt_ctrl.stop_session() {
                        Ok(msg) | Err(msg) => msg,
                    };
                }
                self.status_messages(*id)
            }
            FromUi::DialogPressed { id, control }
                if self.active == Some(*id) && control == CTRL_SESSION_EMERGENCY =>
            {
                if let Some(ref mut rt_ctrl) = self.runtime_control {
                    self.status = rt_ctrl.emergency_stop();
                }
                self.status_messages(*id)
            }
            FromUi::DialogPressed { id, control }
                if self.active == Some(*id) && control == CTRL_COMMAND_REFERENCE =>
            {
                let locale = UiLocale::from_voice_settings(&self.draft.voice);
                let reference = locale.command_reference(self.provider);
                if let Some(ref mut readiness) = self.readiness {
                    readiness.shortcuts_and_recovery = reference.clone();
                }
                self.status = reference.clone();
                let mut msgs = self.status_messages(*id);
                if self.readiness.is_some() {
                    msgs.push(ToUi::DialogSet {
                        id: *id,
                        control: CTRL_READINESS_RECOVERY.into(),
                        value: Value::Text(reference),
                    });
                }
                msgs
            }
            FromUi::DialogPressed { id, control }
                if self.active == Some(*id) && control == CTRL_RESET =>
            {
                self.draft = Settings::default();
                self.rebuild_voice_options();
                self.status = if self.dirty() {
                    "Reset draft to defaults. Press Apply to save.".into()
                } else {
                    "Settings are already at defaults.".into()
                };
                self.sync_all_controls(*id)
            }
            FromUi::DialogPressed { id, control }
                if self.active == Some(*id) && matches!(control.as_str(), "apply" | "ok") =>
            {
                if self.apply_draft() && control == "ok" {
                    self.active = None;
                    vec![ToUi::DialogClose { id: *id }]
                } else {
                    self.status_messages(*id)
                }
            }
            FromUi::DialogPressed { id, control }
                if self.active == Some(*id) && control == "cancel" =>
            {
                self.cancel();
                vec![ToUi::DialogClose { id: *id }]
            }
            FromUi::DialogClosed { id } if self.active == Some(*id) => {
                self.cancel();
                Vec::new()
            }
            _ => Vec::new(),
        }
    }
}

fn control(id: &str, label: &str, kind: ControlKind, enabled: bool) -> Control {
    Control {
        id: id.into(),
        label: label.into(),
        kind,
        enabled,
        hidden: false,
    }
}

fn supported_registry_field(id: &str) -> bool {
    SPEECH_REGISTRY_FIELDS.contains(&id)
        || READING_REGISTRY_FIELDS.contains(&id)
        || TYPING_REGISTRY_FIELDS.contains(&id)
}

fn registry_field(settings: &Settings, id: &str) -> Option<Control> {
    let spec = registry::find(id)?;
    let label = spec.label.or(spec.tree_label)?().to_string();
    let value = registry::get(settings, id)?;
    let kind = match spec.kind {
        Kind::Range { min, max } => {
            let value = i32::try_from(value.as_i64()?).ok()?;
            if !(min..=max).contains(&value) {
                return None;
            }
            ControlKind::Slider { min, max, value }
        }
        Kind::Choice(choices) => {
            let choices = choices();
            let selected = choices.iter().position(|choice| choice.value == value)?;
            ControlKind::Choice {
                options: choices
                    .into_iter()
                    .map(|choice| choice.label.to_string())
                    .collect(),
                selected,
            }
        }
        Kind::Check { on, .. } => ControlKind::CheckBox {
            checked: value == on.value(),
        },
        _ => return None,
    };
    Some(Control {
        id: id.into(),
        label,
        kind,
        enabled: true,
        hidden: false,
    })
}

fn registry_settings_value(id: &str, value: &Value) -> Option<serde_json::Value> {
    if !supported_registry_field(id) {
        return None;
    }
    let spec = registry::find(id)?;
    match (spec.kind, value) {
        (Kind::Choice(choices), Value::Selected(index)) => {
            choices().into_iter().nth(*index).map(|choice| choice.value)
        }
        (Kind::Range { min, max }, Value::Number(number)) if (min..=max).contains(number) => {
            Some(serde_json::Value::from(*number))
        }
        (Kind::Check { on, off }, Value::Checked(checked)) => {
            Some(if *checked { on } else { off }.value())
        }
        _ => None,
    }
}

fn mode_to_index(mode: ConfigMode) -> usize {
    match mode {
        ConfigMode::Off => 0,
        ConfigMode::MetadataOnly => 1,
        ConfigMode::Auto => 2,
    }
}

fn index_to_mode(idx: usize) -> Option<ConfigMode> {
    match idx {
        0 => Some(ConfigMode::Off),
        1 => Some(ConfigMode::MetadataOnly),
        2 => Some(ConfigMode::Auto),
        _ => None,
    }
}

fn lang_to_index(lang: ConfigLanguage) -> usize {
    match lang {
        ConfigLanguage::English => 0,
        ConfigLanguage::Hebrew => 1,
        ConfigLanguage::Russian => 2,
    }
}

fn index_to_lang(idx: usize) -> Option<ConfigLanguage> {
    match idx {
        0 => Some(ConfigLanguage::English),
        1 => Some(ConfigLanguage::Hebrew),
        2 => Some(ConfigLanguage::Russian),
        _ => None,
    }
}

fn fallback_to_index(fb: Option<ConfigLanguage>) -> usize {
    match fb {
        None => 0,
        Some(ConfigLanguage::English) => 1,
        Some(ConfigLanguage::Hebrew) => 2,
        Some(ConfigLanguage::Russian) => 3,
    }
}

fn index_to_fallback(idx: usize) -> Option<Option<ConfigLanguage>> {
    match idx {
        0 => Some(None),
        1 => Some(Some(ConfigLanguage::English)),
        2 => Some(Some(ConfigLanguage::Hebrew)),
        3 => Some(Some(ConfigLanguage::Russian)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_dir(suffix: &str) -> io::Result<PathBuf> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        Ok(std::env::temp_dir().canonicalize()?.join(format!(
            "allaloud-ctrl-{}-{stamp}-{suffix}",
            std::process::id()
        )))
    }

    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sample_catalog(provider: Provider) -> Vec<OwnedCatalogVoice> {
        vec![
            OwnedCatalogVoice {
                provider,
                opaque_id: "voice-en-1".into(),
                display_name: "Samantha".into(),
                language_tag: Some("en-US".into()),
                availability: Availability::VerifiedInstalledLocal,
                is_novelty: false,
            },
            OwnedCatalogVoice {
                provider,
                opaque_id: "voice-he-1".into(),
                display_name: "Carmit".into(),
                language_tag: Some("he-IL".into()),
                availability: Availability::VerifiedInstalledLocal,
                is_novelty: false,
            },
            OwnedCatalogVoice {
                provider,
                opaque_id: "voice-ru-1".into(),
                display_name: "Milena".into(),
                language_tag: Some("ru-RU".into()),
                availability: Availability::VerifiedInstalledLocal,
                is_novelty: false,
            },
            OwnedCatalogVoice {
                provider,
                opaque_id: "NaturalVoiceEnumerator\\Edge-Aria".into(),
                display_name: "Aria Online (Natural)".into(),
                language_tag: Some("en-US".into()),
                availability: Availability::RemoteOnly,
                is_novelty: false,
            },
        ]
    }

    fn change(id: u32, control: &str, value: Value) -> FromUi {
        FromUi::DialogChanged {
            id,
            control: control.into(),
            value,
        }
    }

    fn press(id: u32, control: &str) -> FromUi {
        FromUi::DialogPressed {
            id,
            control: control.into(),
        }
    }

    #[test]
    fn full_lifecycle_create_modify_apply_reload_change_cancel_reload_and_reset() -> io::Result<()>
    {
        let dir = test_dir("full-lifecycle")?;
        let _cleanup = Cleanup(dir.clone());
        let catalog = sample_catalog(Provider::MacAvSpeech);

        // 1. Create -> modify -> apply
        {
            let profile = CanonicalIsolatedProfile::create(&dir)?;
            let mut ctrl = CanonicalSettingsController::new(
                Provider::MacAvSpeech,
                catalog.clone(),
                Some(profile),
            );
            assert!(ctrl.open().is_some());
            ctrl.event(&change(1, CTRL_DEFAULT_VOICE, Value::Selected(1))); // voice-en-1
            ctrl.event(&change(1, "voice.rate", Value::Number(4)));
            ctrl.event(&change(1, "voice.volume", Value::Number(72)));
            ctrl.event(&change(1, CTRL_ML_MODE, Value::Selected(2))); // Auto
            ctrl.event(&change(1, CTRL_ML_FALLBACK_LANG, Value::Selected(1))); // English
            ctrl.event(&change(1, CTRL_ML_EN_VOICE, Value::Selected(1)));
            ctrl.event(&change(1, CTRL_ML_EN_RATE, Value::Number(3)));
            ctrl.event(&change(1, CTRL_ML_HE_VOICE, Value::Selected(1)));
            ctrl.event(&change(1, CTRL_ML_HE_RATE, Value::Number(-2)));
            ctrl.event(&change(1, CTRL_ML_RU_VOICE, Value::Selected(1)));
            ctrl.event(&change(1, CTRL_ML_RU_RATE, Value::Number(1)));
            ctrl.event(&press(1, "apply"));
            assert!(!ctrl.dirty());
        }

        // 2. Reload -> verify exact persisted values -> change -> cancel
        {
            let profile = CanonicalIsolatedProfile::reopen(&dir)?;
            let mut ctrl = CanonicalSettingsController::new(
                Provider::MacAvSpeech,
                catalog.clone(),
                Some(profile),
            );
            assert_eq!(ctrl.load_status(), ProfileLoadStatus::Loaded);
            assert_eq!(ctrl.committed().voice.voice.as_deref(), Some("voice-en-1"));
            assert_eq!(ctrl.committed().voice.rate, 4);
            assert_eq!(ctrl.committed().voice.volume, 72);
            let ml = ctrl
                .committed()
                .voice
                .multilingual
                .as_ref()
                .ok_or_else(|| io::Error::other("missing persisted multilingual settings"))?;
            assert_eq!(ml.mode, ConfigMode::Auto);
            assert_eq!(ml.fallback_language, Some(ConfigLanguage::English));
            assert_eq!(
                ml.voices.english.as_ref().map(|c| (c.id.as_str(), c.rate)),
                Some(("voice-en-1", 3))
            );
            assert_eq!(
                ml.voices.hebrew.as_ref().map(|c| (c.id.as_str(), c.rate)),
                Some(("voice-he-1", -2))
            );
            assert_eq!(
                ml.voices.russian.as_ref().map(|c| (c.id.as_str(), c.rate)),
                Some(("voice-ru-1", 1))
            );

            assert!(ctrl.open().is_some());
            ctrl.event(&change(1, "voice.rate", Value::Number(-9)));
            ctrl.event(&change(1, CTRL_ML_MODE, Value::Selected(0)));
            assert!(ctrl.dirty());
            // Explicit Cancel button discards unapplied changes and closes dialog.
            let close_msgs = ctrl.event(&press(1, "cancel"));
            assert!(close_msgs
                .iter()
                .any(|m| matches!(m, ToUi::DialogClose { id: 1 })));
            assert_eq!(ctrl.draft().voice.rate, 4);
            assert_eq!(ctrl.committed().voice.rate, 4);

            // Reopen and verify window-close / Escape (DialogClosed) also discards draft.
            assert!(ctrl.open().is_some());
            ctrl.event(&change(1, "voice.rate", Value::Number(-8)));
            ctrl.event(&FromUi::DialogClosed { id: 1 });
            assert_eq!(ctrl.draft().voice.rate, 4);
            assert_eq!(ctrl.committed().voice.rate, 4);
        }

        // 3. Reload -> confirm canceled edits were NOT persisted -> Reset to Defaults -> Apply -> Reload
        {
            let profile = CanonicalIsolatedProfile::reopen(&dir)?;
            let mut ctrl = CanonicalSettingsController::new(
                Provider::MacAvSpeech,
                catalog.clone(),
                Some(profile),
            );
            assert_eq!(ctrl.committed().voice.rate, 4);
            assert!(ctrl.open().is_some());
            let updates = ctrl.event(&press(1, CTRL_RESET));
            assert!(!updates.is_empty());
            assert_eq!(ctrl.draft(), &Settings::default());
            ctrl.event(&press(1, "apply"));
        }

        let reopened = CanonicalIsolatedProfile::reopen(&dir)?;
        let final_ctrl =
            CanonicalSettingsController::new(Provider::MacAvSpeech, catalog, Some(reopened));
        assert_eq!(final_ctrl.committed(), &Settings::default());
        Ok(())
    }

    #[test]
    fn simultaneous_owner_unmarked_paths_invalid_voices_migration_and_corrupt_non_clobber(
    ) -> io::Result<()> {
        // 1. Unmarked path refusal.
        let unmarked = test_dir("unmarked")?;
        let _cleanup_u = Cleanup(unmarked.clone());
        fs::create_dir(&unmarked)?;
        fs::write(unmarked.join("settings.toml"), "[voice]\nrate = 2\n")?;
        assert!(CanonicalIsolatedProfile::reopen(&unmarked).is_err());

        // 2. Simultaneous owner refusal while held, then clean reopen after drop.
        let owned = test_dir("simultaneous")?;
        let _cleanup_o = Cleanup(owned.clone());
        {
            let _first = CanonicalIsolatedProfile::create(&owned)?;
            let second = CanonicalIsolatedProfile::reopen(&owned);
            assert_eq!(
                second.err().map(|e| e.kind()),
                Some(io::ErrorKind::AlreadyExists)
            );
        }
        assert!(CanonicalIsolatedProfile::reopen(&owned).is_ok());

        // 3. Legacy schema migration preserves user comments and loads Mode::Off, then upgrades cleanly.
        let mig = test_dir("migration")?;
        let _cleanup_m = Cleanup(mig.clone());
        {
            let profile = CanonicalIsolatedProfile::create(&mig)?;
            fs::write(
                mig.join("settings.toml"),
                "# User custom comment\n[voice]\nrate = 2\nvolume = 85\n",
            )?;
            drop(profile);
        }
        {
            let profile = CanonicalIsolatedProfile::reopen(&mig)?;
            let mut ctrl = CanonicalSettingsController::new(
                Provider::WindowsOneCore,
                sample_catalog(Provider::WindowsOneCore),
                Some(profile),
            );
            assert_eq!(ctrl.load_status(), ProfileLoadStatus::Loaded);
            assert_eq!(ctrl.committed().voice.rate, 2);
            assert_eq!(ctrl.committed().voice.volume, 85);
            assert!(ctrl.committed().voice.multilingual.is_none());
            assert!(ctrl.open().is_some());
            ctrl.event(&change(1, CTRL_ML_MODE, Value::Selected(2)));
            ctrl.event(&change(1, CTRL_ML_EN_VOICE, Value::Selected(1)));
            ctrl.event(&press(1, "apply"));
            let saved_text = fs::read_to_string(mig.join("settings.toml"))?;
            assert!(saved_text.contains("# User custom comment"));
        }

        // 4. Disappeared / RemoteOnly voices are surfaced explicitly and never selectable as local.
        {
            let profile = CanonicalIsolatedProfile::reopen(&mig)?;
            let mut broken = Settings::default();
            broken.voice.voice = Some("NaturalVoiceEnumerator\\Edge-Aria".into());
            broken.voice.multilingual = Some(MultilingualSettings {
                mode: ConfigMode::Auto,
                default_language: ConfigLanguage::English,
                fallback_language: None,
                voices: LanguageVoices {
                    english: Some(VoiceChoice {
                        provider: Provider::WindowsOneCore,
                        id: "NaturalVoiceEnumerator\\Edge-Aria".into(),
                        rate: 0,
                    }),
                    hebrew: Some(VoiceChoice {
                        provider: Provider::WindowsOneCore,
                        id: "disappeared-hebrew".into(),
                        rate: 0,
                    }),
                    russian: None,
                },
            });
            profile.save(&broken)?;
            drop(profile);
        }
        {
            let profile = CanonicalIsolatedProfile::reopen(&mig)?;
            let mut ctrl = CanonicalSettingsController::new(
                Provider::WindowsOneCore,
                sample_catalog(Provider::WindowsOneCore),
                Some(profile),
            );
            let Some(ToUi::DialogShow { dialog }) = ctrl.open() else {
                return Err(io::Error::other("expected DialogShow"));
            };
            // Ensure online-only Edge voice is NOT offered as a valid selectable local option,
            // and availability note explains the block/fallback clearly.
            let avail = dialog
                .controls
                .iter()
                .find(|c| c.id == CTRL_ML_AVAILABILITY)
                .ok_or_else(|| io::Error::other("missing availability note"))?;
            let ControlKind::Note { text } = &avail.kind else {
                return Err(io::Error::other("availability must be Note"));
            };
            assert!(text.contains("online-only blocked"), "avail={text}");
            assert!(text.contains("not installed"), "avail={text}");
        }

        // 5. Corrupt settings.toml is reported cleanly and NEVER clobbered on Apply.
        let corrupt = test_dir("corrupt")?;
        let _cleanup_c = Cleanup(corrupt.clone());
        {
            let _p = CanonicalIsolatedProfile::create(&corrupt)?;
            fs::write(corrupt.join("settings.toml"), "[voice\nrate = ???")?;
        }
        let reopened = CanonicalIsolatedProfile::reopen(&corrupt)?;
        let mut ctrl = CanonicalSettingsController::new(
            Provider::MacAvSpeech,
            sample_catalog(Provider::MacAvSpeech),
            Some(reopened),
        );
        assert_eq!(ctrl.load_status(), ProfileLoadStatus::CorruptPreserved);
        assert!(ctrl.open().is_some());
        assert!(ctrl.status_text().contains("Corrupt"));
        ctrl.event(&change(1, "voice.rate", Value::Number(-4)));
        ctrl.event(&press(1, "apply"));
        assert!(ctrl.status_text().contains("Refused to overwrite corrupt"));
        assert_eq!(
            fs::read_to_string(corrupt.join("settings.toml"))?,
            "[voice\nrate = ???"
        );
        Ok(())
    }

    #[test]
    fn runtime_session_control_starts_off_enforces_single_owner_and_emergency_stops() {
        let reg = SessionOwnerRegistry::new();
        let control =
            SingleOwnerTestSessionControl::new("silent-isolated-preview", Arc::clone(&reg));
        let mut ctrl = CanonicalSettingsController::with_readiness_and_control(
            Provider::MacAvSpeech,
            sample_catalog(Provider::MacAvSpeech),
            None,
            None,
            Some(Box::new(control)),
        );
        // Opt-in MUST start strictly OFF.
        assert_eq!(
            ctrl.runtime_state(),
            Some(RuntimeSessionControlState::Inactive)
        );
        assert!(!reg.is_owned());
        assert!(ctrl.open().is_some());

        // Select 30s bounded duration and start opt-in test session.
        ctrl.event(&change(1, CTRL_SESSION_DURATION, Value::Selected(1)));
        ctrl.event(&press(1, CTRL_SESSION_START));
        assert_eq!(
            ctrl.runtime_state(),
            Some(RuntimeSessionControlState::TestSessionActive {
                duration_secs: 30,
                scope: "silent-isolated-preview".into(),
            })
        );
        assert!(reg.is_owned());
        // Duplicate owner attempt MUST be refused while active.
        assert!(reg.try_claim().is_err());

        // Normal stop releases the single owner lease cleanly.
        ctrl.event(&press(1, CTRL_SESSION_STOP));
        assert_eq!(
            ctrl.runtime_state(),
            Some(RuntimeSessionControlState::StoppedCleanly)
        );
        assert!(!reg.is_owned());

        // Restart and trigger independent Emergency Stop.
        ctrl.event(&press(1, CTRL_SESSION_START));
        assert!(reg.is_owned());
        ctrl.event(&press(1, CTRL_SESSION_EMERGENCY));
        assert_eq!(
            ctrl.runtime_state(),
            Some(RuntimeSessionControlState::EmergencyStopped)
        );
        assert!(!reg.is_owned());
    }

    struct MockLiveControl {
        state: RuntimeSessionControlState,
        last_duration: Option<Option<u64>>,
        last_test_voice_rate: Option<i32>,
    }

    impl RuntimeSessionControlPort for MockLiveControl {
        fn status(&self) -> RuntimeSessionControlState {
            self.state.clone()
        }
        fn start_bounded_test_session(&mut self, duration_secs: u64) -> Result<String, String> {
            self.start_with_settings(Some(duration_secs), &Settings::default())
        }
        fn start_with_settings(
            &mut self,
            duration_secs: Option<u64>,
            _settings: &Settings,
        ) -> Result<String, String> {
            self.last_duration = Some(duration_secs);
            self.state = RuntimeSessionControlState::TestSessionActive {
                duration_secs: duration_secs.unwrap_or(0),
                scope: "live".into(),
            };
            Ok("Started continuous".into())
        }
        fn stop_session(&mut self) -> Result<String, String> {
            self.state = RuntimeSessionControlState::StoppedCleanly;
            Ok("Stopped".into())
        }
        fn emergency_stop(&mut self) -> String {
            self.state = RuntimeSessionControlState::EmergencyStopped;
            "Emergency".into()
        }
        fn test_voice(&mut self, settings: &Settings) -> Result<String, String> {
            self.last_test_voice_rate = Some(settings.voice.rate);
            Ok(format!("Tested voice at rate {}", settings.voice.rate))
        }
        fn is_live_reader_runtime(&self) -> bool {
            true
        }
    }

    #[test]
    fn live_control_center_defaults_to_continuous_and_exposes_test_voice() {
        let mut ctrl = CanonicalSettingsController::with_readiness_and_control(
            Provider::MacAvSpeech,
            sample_catalog(Provider::MacAvSpeech),
            None,
            None,
            Some(Box::new(MockLiveControl {
                state: RuntimeSessionControlState::Inactive,
                last_duration: None,
                last_test_voice_rate: None,
            })),
        );
        // Must still launch strictly OFF!
        assert_eq!(
            ctrl.runtime_state(),
            Some(RuntimeSessionControlState::Inactive)
        );
        let Some(ToUi::DialogShow { dialog }) = ctrl.open() else {
            return;
        };
        let dur = dialog
            .controls
            .iter()
            .find(|c| c.id == CTRL_SESSION_DURATION);
        assert!(matches!(
            dur.map(|c| &c.kind),
            Some(ControlKind::Choice { selected: 3, .. })
        ));
        assert!(dialog
            .controls
            .iter()
            .any(|c| c.id == CTRL_SESSION_TEST_VOICE));
        assert!(dialog
            .controls
            .iter()
            .any(|c| c.id == CTRL_COMMAND_REFERENCE));
        // Command Reference button surfaces platform-accurate commands immediately while staying Off.
        ctrl.event(&press(1, CTRL_COMMAND_REFERENCE));
        assert!(ctrl.status_text().contains("macOS Commands"));
        assert!(ctrl.status_text().contains("Object Review"));
        assert_eq!(
            ctrl.runtime_state(),
            Some(RuntimeSessionControlState::Inactive)
        );
        // Draft rate is passed directly to Test Voice before Apply.
        ctrl.event(&change(1, "voice.rate", Value::Number(5)));
        ctrl.event(&press(1, CTRL_SESSION_TEST_VOICE));
        assert!(ctrl.status_text().contains("Tested voice at rate 5"));
        // Starting without touching duration starts Continuous (duration_secs == 0).
        ctrl.event(&press(1, CTRL_SESSION_START));
        assert_eq!(
            ctrl.runtime_state(),
            Some(RuntimeSessionControlState::TestSessionActive {
                duration_secs: 0,
                scope: "live".into(),
            })
        );
    }

    #[test]
    fn live_voice_rate_sync_updates_ui_persists_cleanly_and_preserves_corrupt_files(
    ) -> io::Result<()> {
        let dir = test_dir("live-rate-sync")?;
        let _cleanup = Cleanup(dir.clone());
        let catalog = sample_catalog(Provider::MacAvSpeech);

        {
            let profile = CanonicalIsolatedProfile::create(&dir)?;
            let mut ctrl = CanonicalSettingsController::new(
                Provider::MacAvSpeech,
                catalog.clone(),
                Some(profile),
            );
            assert!(ctrl.open().is_some());
            ctrl.event(&change(1, CTRL_ML_MODE, Value::Selected(2)));
            ctrl.event(&change(1, CTRL_ML_EN_VOICE, Value::Selected(1)));
            ctrl.event(&press(1, "apply"));

            let mut updated = ctrl.committed().voice.clone();
            updated.rate = 3;
            if let Some(ref mut ml) = updated.multilingual {
                if let Some(ref mut en) = ml.voices.english {
                    en.rate = 4;
                }
            }
            let msgs = ctrl.sync_live_voice_rate(&updated);
            assert!(msgs.iter().any(|m| matches!(
                m,
                ToUi::DialogSet {
                    id: 1,
                    control,
                    value: Value::Number(3)
                } if control == "voice.rate"
            )));
            assert!(msgs.iter().any(|m| matches!(
                m,
                ToUi::DialogSet {
                    id: 1,
                    control,
                    value: Value::Number(4)
                } if control == CTRL_ML_EN_RATE
            )));
            assert!(!ctrl.dirty());
        }

        // Reopen profile and confirm live rate persisted cleanly!
        {
            let profile = CanonicalIsolatedProfile::reopen(&dir)?;
            let ctrl = CanonicalSettingsController::new(
                Provider::MacAvSpeech,
                catalog.clone(),
                Some(profile),
            );
            assert_eq!(ctrl.committed().voice.rate, 3);
            assert_eq!(
                ctrl.committed()
                    .voice
                    .multilingual
                    .as_ref()
                    .and_then(|m| m.voices.english.as_ref())
                    .map(|c| c.rate),
                Some(4)
            );
        }

        // Corrupt settings.toml MUST remain untouched on live rate sync.
        let corrupt = test_dir("live-rate-corrupt")?;
        let _cleanup_c = Cleanup(corrupt.clone());
        {
            let _p = CanonicalIsolatedProfile::create(&corrupt)?;
            fs::write(corrupt.join("settings.toml"), "[voice\nbroken = !!!")?;
        }
        let reopened = CanonicalIsolatedProfile::reopen(&corrupt)?;
        let mut ctrl =
            CanonicalSettingsController::new(Provider::MacAvSpeech, catalog, Some(reopened));
        let mut updated = ctrl.committed().voice.clone();
        updated.rate = 2;
        let _ = ctrl.sync_live_voice_rate(&updated);
        assert_eq!(
            fs::read_to_string(corrupt.join("settings.toml"))?,
            "[voice\nbroken = !!!"
        );
        Ok(())
    }
}
