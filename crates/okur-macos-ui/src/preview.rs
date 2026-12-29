//! Explicit settings-only preview controller. Shared registry and Settings
//! types own every setting's semantics. A real reader remains the owner of
//! live settings; preview changes never contact or activate it.
use okur_core::settings::registry::{self, Kind};
use okur_core::settings::{Settings, SettingsStore};
use okur_core::settings_layers::SettingsLayers;
use okur_runtime::settings_file::SettingsFolder;
use okur_ui_model::{Control, ControlKind, DialogSpec, FromUi, ToUi, Value};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const SPEECH: &[&str] = &[
    "voice.rate",
    "voice.volume",
    "voice.punctuation",
    "voice.indicate_caps",
];
const READING: &[&str] = &["verbosity.level", "say_all_unit", "voice.say_all_caps"];
const TYPING: &[&str] = &["typing_echo", "confirm_exit"];
const STATUS_ID: &str = "preview.status";
const ISOLATED_MARKER: &str = ".allaloud-isolated-preview";
const ISOLATED_MARKER_CONTENT: &str = "allaloud-isolated-settings-preview-v1\n";

/// Never load an existing user profile. An explicit, canonical new directory
/// is the only durable preview destination. The caller can otherwise use
/// the entirely in-memory preview.
pub struct IsolatedProfile {
    directory: PathBuf,
    #[cfg(unix)]
    identity: (u64, u64),
}

fn refused() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "preview requires a new private settings directory",
    )
}

impl IsolatedProfile {
    pub fn create(path: &Path) -> io::Result<Self> {
        if !path.is_absolute() || path.file_name().is_none() {
            return Err(refused());
        }
        let parent = path.parent().ok_or_else(refused)?;
        let canonical_parent = parent.canonicalize()?;
        // Refuse paths through symlinks or "..". A fresh directory under a
        // known canonical parent cannot alias an existing production profile.
        if canonical_parent != parent || !canonical_parent.is_dir() {
            return Err(refused());
        }
        match fs::symlink_metadata(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            _ => return Err(refused()),
        }
        let builder = {
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                let mut builder = fs::DirBuilder::new();
                builder.mode(0o700);
                builder
            }
            #[cfg(not(unix))]
            {
                fs::DirBuilder::new()
            }
        };
        builder.create(path)?;
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() || path.canonicalize()? != path {
            return Err(refused());
        }
        #[cfg(unix)]
        let identity = {
            use std::os::unix::fs::MetadataExt;
            (metadata.dev(), metadata.ino())
        };
        let marker = path.join(ISOLATED_MARKER);
        {
            use std::io::Write;
            let mut opts = fs::OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let mut file = opts.open(&marker)?;
            file.write_all(ISOLATED_MARKER_CONTENT.as_bytes())?;
            file.sync_all()?;
        }
        let profile = Self {
            directory: path.to_path_buf(),
            #[cfg(unix)]
            identity,
        };
        profile.verify()?;
        Ok(profile)
    }

    /// Reopen a previously created isolated preview directory to verify
    /// relaunch settings persistence. Strictly refuses any directory lacking
    /// the `.allaloud-isolated-preview` marker so a live production profile
    /// can never be opened.
    pub fn reopen(path: &Path) -> io::Result<Self> {
        if !path.is_absolute() || path.file_name().is_none() {
            return Err(refused());
        }
        let parent = path.parent().ok_or_else(refused)?;
        let canonical_parent = parent.canonicalize()?;
        if canonical_parent != parent || !canonical_parent.is_dir() {
            return Err(refused());
        }
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() || path.canonicalize()? != path {
            return Err(refused());
        }
        #[cfg(unix)]
        let identity = {
            use std::os::unix::fs::MetadataExt;
            if metadata.mode() & 0o077 != 0 {
                return Err(refused());
            }
            (metadata.dev(), metadata.ino())
        };
        let profile = Self {
            directory: path.to_path_buf(),
            #[cfg(unix)]
            identity,
        };
        profile.verify()?;
        Ok(profile)
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    fn verify(&self) -> io::Result<()> {
        let metadata = fs::symlink_metadata(&self.directory)?;
        if !metadata.is_dir()
            || metadata.file_type().is_symlink()
            || self.directory.canonicalize()? != self.directory
        {
            return Err(refused());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if (metadata.dev(), metadata.ino()) != self.identity || metadata.mode() & 0o077 != 0 {
                return Err(refused());
            }
        }
        // This preview owns its marker plus one global settings file only.
        // Refuse a replaced folder, symlink, unknown file, missing marker, or
        // preexisting temp file before SettingsFolder can inspect or write it.
        let mut saw_marker = false;
        for entry in fs::read_dir(&self.directory)? {
            let entry = entry?;
            let name = entry.file_name();
            let allowed = name == "settings.toml" || name == ISOLATED_MARKER;
            if !allowed || !entry.file_type()?.is_file() {
                return Err(refused());
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if entry.metadata()?.nlink() != 1 {
                    return Err(refused());
                }
            }
            if name == ISOLATED_MARKER {
                let marker_text = fs::read_to_string(entry.path())?;
                if marker_text != ISOLATED_MARKER_CONTENT {
                    return Err(refused());
                }
                saw_marker = true;
            }
        }
        if !saw_marker {
            return Err(refused());
        }
        Ok(())
    }

    fn save(&self, settings: &Settings) -> io::Result<()> {
        self.verify()?;
        // Existing core persistence uses a temporary, fsync and rename.
        // Its trait returns no status, so independently check readback.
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

fn supported(id: &str) -> bool {
    SPEECH.contains(&id) || READING.contains(&id) || TYPING.contains(&id)
}

fn field(settings: &Settings, id: &str) -> Option<Control> {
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

fn control(id: &str, label: &str, kind: ControlKind, enabled: bool) -> Control {
    Control {
        id: id.into(),
        label: label.into(),
        kind,
        enabled,
        hidden: false,
    }
}

fn settings_value(id: &str, value: &Value) -> Option<serde_json::Value> {
    if !supported(id) {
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

pub struct Preview {
    committed: Settings,
    draft: Settings,
    profile: Option<IsolatedProfile>,
    active: Option<u32>,
    generation: u32,
    status: String,
}

impl Preview {
    pub fn new(profile: Option<IsolatedProfile>) -> Self {
        let settings = profile.as_ref().map_or_else(Settings::default, |p| {
            SettingsFolder::at(p.directory()).load().resolve(None, None)
        });
        Self {
            committed: settings.clone(),
            draft: settings,
            profile,
            active: None,
            generation: 0,
            status: String::new(),
        }
    }

    pub fn committed(&self) -> &Settings {
        &self.committed
    }

    pub fn draft(&self) -> &Settings {
        &self.draft
    }

    fn dirty(&self) -> bool {
        self.draft != self.committed
    }

    fn spec(&self, id: u32) -> DialogSpec {
        let mut controls = vec![control(
            "preview.notice",
            "",
            ControlKind::Message {
                text: "Settings preview only. No screen reader, speech or input monitoring is running. These preferences do not affect your live profile.".into(),
            },
            true,
        )];
        for (group, title, fields) in [
            ("speech", "Speech", SPEECH),
            ("reading", "Reading & verbosity", READING),
            ("typing", "Typing & interaction", TYPING),
        ] {
            controls.push(control(group, title, ControlKind::Group, true));
            controls.extend(fields.iter().filter_map(|id| field(&self.draft, id)));
        }
        controls.push(control(
            STATUS_ID,
            "",
            ControlKind::Text {
                text: self.status.clone(),
            },
            true,
        ));
        controls.extend([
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
        DialogSpec {
            id,
            title: "AllAloud Settings Preview".into(),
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
            self.status = if self.profile.is_some() {
                "Apply saves to the new isolated preview profile.".into()
            } else {
                "Apply retains settings for this preview session only.".into()
            };
            self.generation
        };
        Some(ToUi::DialogShow {
            dialog: self.spec(id),
        })
    }

    fn messages(&self, id: u32) -> Vec<ToUi> {
        vec![
            ToUi::DialogSet {
                id,
                control: STATUS_ID.into(),
                value: Value::Text(self.status.clone()),
            },
            ToUi::DialogEnable {
                id,
                control: "apply".into(),
                enabled: self.dirty(),
            },
        ]
    }

    fn apply(&mut self) -> bool {
        if let Some(profile) = &self.profile {
            if profile.save(&self.draft).is_err() {
                self.status =
                    "Could not verify the isolated settings save. Changes remain unapplied.".into();
                return false;
            }
        }
        self.committed = self.draft.clone();
        self.status = if self.profile.is_some() {
            "Applied to the isolated preview profile. No live reader changed.".into()
        } else {
            "Applied for this preview session. No live reader changed.".into()
        };
        true
    }

    fn cancel(&mut self) {
        self.draft = self.committed.clone();
        self.active = None;
    }

    /// The helper delegates preview edits to this typed controller rather
    /// than making settings logic part of AppKit. Unknown IDs/values do
    /// nothing; the shared renderer validates events independently as well.
    pub fn event(&mut self, event: &FromUi) -> Vec<ToUi> {
        match event {
            FromUi::MainMenuCommand { id } if id == "settings_center" => {
                self.open().into_iter().collect()
            }
            FromUi::DialogChanged { id, control, value } if self.active == Some(*id) => {
                if let Some(value) = settings_value(control, value) {
                    if registry::set(&mut self.draft, control, value) {
                        self.status = if self.dirty() {
                            "Unsaved preview changes.".into()
                        } else {
                            "No unapplied preview changes.".into()
                        };
                    }
                }
                self.messages(*id)
            }
            FromUi::DialogPressed { id, control }
                if self.active == Some(*id) && matches!(control.as_str(), "apply" | "ok") =>
            {
                if self.apply() && control == "ok" {
                    self.active = None;
                    vec![ToUi::DialogClose { id: *id }]
                } else {
                    self.messages(*id)
                }
            }
            FromUi::DialogClosed { id } if self.active == Some(*id) => {
                self.cancel();
                Vec::new()
            }
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_path(suffix: &str) -> io::Result<PathBuf> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        Ok(std::env::temp_dir().canonicalize()?.join(format!(
            "allaloud-ui-{}-{stamp}-{suffix}",
            std::process::id()
        )))
    }
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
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
    fn preview_uses_real_registry_values_and_refuses_unsupported_or_invalid_fields() {
        let mut preview = Preview::new(None);
        let Some(ToUi::DialogShow { dialog }) = preview.open() else {
            assert!(preview.active.is_some());
            return;
        };
        let actual = dialog.controls.iter().filter(|c| supported(&c.id)).count();
        assert_eq!(actual, SPEECH.len() + READING.len() + TYPING.len());
        assert!(!dialog
            .controls
            .iter()
            .any(|c| c.id == "voice.voice" || c.id == "voice.synthesizer"));
        let before = preview.draft().clone();
        preview.event(&change(dialog.id, "voice.rate", Value::Number(100)));
        preview.event(&change(dialog.id, "voice.synthesizer", Value::Selected(1)));
        preview.event(&change(dialog.id, "typing_echo", Value::Selected(99)));
        assert_eq!(preview.draft(), &before);
        preview.event(&change(dialog.id, "voice.rate", Value::Number(-3)));
        assert_eq!(preview.draft().voice.rate, -3);
        let spec = registry::find("typing_echo");
        assert!(matches!(
            spec,
            Some(registry::SettingSpec {
                kind: Kind::Choice(_),
                ..
            })
        ));
        if let Some(registry::SettingSpec {
            kind: Kind::Choice(choices),
            ..
        }) = spec
        {
            let index = choices()
                .iter()
                .position(|c| c.value == serde_json::json!("none"));
            assert!(index.is_some(), "missing none registry choice");
            if let Some(index) = index {
                preview.event(&change(dialog.id, "typing_echo", Value::Selected(index)));
                assert_eq!(
                    preview.draft().typing_echo,
                    okur_core::settings::TypingEcho::None
                );
            }
        }
    }

    #[test]
    fn cancel_discards_only_unapplied_changes_and_reopen_retires_old_id() {
        let mut preview = Preview::new(None);
        let _ = preview.open();
        preview.event(&change(1, "voice.rate", Value::Number(4)));
        preview.event(&FromUi::DialogClosed { id: 1 });
        assert_eq!(preview.draft().voice.rate, preview.committed().voice.rate);
        let _ = preview.open();
        assert_eq!(preview.active, Some(2));
        preview.event(&change(1, "voice.rate", Value::Number(5)));
        assert_ne!(preview.draft().voice.rate, 5);
        preview.event(&change(2, "voice.rate", Value::Number(3)));
        preview.event(&press(2, "apply"));
        assert_eq!(preview.committed().voice.rate, 3);
        preview.event(&change(2, "voice.rate", Value::Number(8)));
        preview.event(&FromUi::DialogClosed { id: 2 });
        assert_eq!(preview.committed().voice.rate, 3);
    }

    #[test]
    fn isolated_profile_is_fresh_and_apply_has_verified_real_settings_file() -> io::Result<()> {
        let path = test_path("profile")?;
        let cleanup = Cleanup(path.clone());
        let profile = IsolatedProfile::create(&path)?;
        assert!(IsolatedProfile::create(&path).is_err());
        let mut preview = Preview::new(Some(profile));
        let _ = preview.open();
        preview.event(&change(1, "voice.rate", Value::Number(6)));
        preview.event(&FromUi::DialogClosed { id: 1 });
        assert!(!path.join("settings.toml").exists());
        let _ = preview.open();
        preview.event(&change(2, "voice.rate", Value::Number(-6)));
        preview.event(&press(2, "apply"));
        assert_eq!(preview.committed().voice.rate, -6);
        assert_eq!(
            SettingsFolder::at(&path)
                .load()
                .resolve(None, None)
                .voice
                .rate,
            -6
        );
        drop(cleanup);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn refuses_existing_symlink_or_profile_temporary_file() -> io::Result<()> {
        let path = test_path("symlink")?;
        let root = IsolatedProfile::create(&path)?;
        let _cleanup = Cleanup(path.clone());
        let link = path.join("link");
        std::os::unix::fs::symlink(path.join("missing"), &link)?;
        assert!(IsolatedProfile::create(&link).is_err());
        assert!(root.save(&Settings::default()).is_err());
        fs::remove_file(&link)?;
        fs::write(path.join("settings.toml.tmp"), "synthetic foreign data")?;
        assert!(root.save(&Settings::default()).is_err());
        Ok(())
    }

    #[test]
    fn corrupt_settings_file_loads_defaults_and_save_refuses_to_clobber() -> io::Result<()> {
        let path = test_path("corrupt-profile")?;
        let root = IsolatedProfile::create(&path)?;
        let _cleanup = Cleanup(path.clone());
        fs::write(path.join("settings.toml"), "[voice\nrate = ???")?;
        let loaded = SettingsFolder::at(&path).load().resolve(None, None);
        assert_eq!(loaded, Settings::default());
        let mut modified = Settings::default();
        modified.voice.rate = -4;
        assert!(root.save(&modified).is_err());
        let preserved = fs::read_to_string(path.join("settings.toml"))?;
        assert_eq!(preserved, "[voice\nrate = ???");
        Ok(())
    }

    #[test]
    fn isolated_profile_reopen_restores_persisted_settings_and_refuses_unmarked_dirs(
    ) -> io::Result<()> {
        let path = test_path("reopen-profile")?;
        let _cleanup = Cleanup(path.clone());
        {
            let profile = IsolatedProfile::create(&path)?;
            let mut preview = Preview::new(Some(profile));
            let _ = preview.open();
            preview.event(&change(1, "voice.rate", Value::Number(4)));
            preview.event(&change(1, "voice.volume", Value::Number(70)));
            preview.event(&press(1, "apply"));
            assert_eq!(preview.committed().voice.rate, 4);
            assert_eq!(preview.committed().voice.volume, 70);
        }
        // Relaunch against the same isolated profile directory.
        let reopened = IsolatedProfile::reopen(&path)?;
        let mut relaunched = Preview::new(Some(reopened));
        assert_eq!(relaunched.committed().voice.rate, 4);
        assert_eq!(relaunched.committed().voice.volume, 70);
        assert_eq!(relaunched.draft().voice.rate, 4);
        assert_eq!(relaunched.draft().voice.volume, 70);
        if let Some(ToUi::DialogShow { dialog }) = relaunched.open() {
            let rate_ctrl = dialog.controls.iter().find(|c| c.id == "voice.rate");
            assert!(matches!(
                rate_ctrl.map(|c| &c.kind),
                Some(ControlKind::Slider { value: 4, .. })
            ));
            let vol_ctrl = dialog.controls.iter().find(|c| c.id == "voice.volume");
            assert!(matches!(
                vol_ctrl.map(|c| &c.kind),
                Some(ControlKind::Slider { value: 70, .. })
            ));
        } else {
            return Err(io::Error::other(
                "reopened preview failed to emit DialogShow",
            ));
        }

        // Unmarked existing directory (e.g. a real user profile) MUST be refused.
        let unmarked = test_path("unmarked-dir")?;
        let _cleanup_unmarked = Cleanup(unmarked.clone());
        fs::create_dir(&unmarked)?;
        fs::write(unmarked.join("settings.toml"), "[voice]\nrate = 2\n")?;
        assert!(IsolatedProfile::reopen(&unmarked).is_err());
        Ok(())
    }
}
