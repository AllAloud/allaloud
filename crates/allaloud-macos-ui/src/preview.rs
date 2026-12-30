//! Explicit settings-only preview controller. Shared registry, canonical
//! `Settings`/`MultilingualSettings`, and `CanonicalSettingsController` own
//! every setting's semantics. A real reader remains the owner of live
//! settings; preview changes never contact or activate it.

use allaloud_core::settings::multilingual::Provider;
use allaloud_core::settings::{Settings, VoiceSettings};
use allaloud_runtime::settings_controller::{
    CanonicalIsolatedProfile, CanonicalSettingsController, ProfileLoadStatus,
    RuntimeReadinessSummary, RuntimeSessionControlPort, RuntimeSessionControlState,
    ISOLATED_MARKER, ISOLATED_MARKER_CONTENT,
};
use allaloud_runtime::speech::multilingual::OwnedCatalogVoice;
use allaloud_ui_model::{FromUi, ToUi};
#[cfg(unix)]
use std::fs;
use std::io;
use std::path::Path;

/// Never load an existing user profile. Wraps [`CanonicalIsolatedProfile`] with
/// Unix-specific `0o700` mode, `(dev, ino)` identity, and `nlink == 1` checks.
pub struct IsolatedProfile {
    inner: CanonicalIsolatedProfile,
    #[cfg(unix)]
    identity: (u64, u64),
}

#[cfg(unix)]
fn refused() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "preview requires a new private settings directory",
    )
}

impl IsolatedProfile {
    pub fn create(path: &Path) -> io::Result<Self> {
        let inner = CanonicalIsolatedProfile::create(path)?;
        #[cfg(unix)]
        let identity = {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
            let marker = path.join(ISOLATED_MARKER);
            fs::set_permissions(&marker, fs::Permissions::from_mode(0o600))?;
            let metadata = fs::symlink_metadata(path)?;
            (metadata.dev(), metadata.ino())
        };
        let profile = Self {
            inner,
            #[cfg(unix)]
            identity,
        };
        profile.verify()?;
        Ok(profile)
    }

    /// Reopen a previously created isolated preview directory to verify
    /// relaunch settings persistence. Strictly refuses any directory lacking
    /// the `.allaloud-isolated-preview` marker or already held by another owner.
    pub fn reopen(path: &Path) -> io::Result<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let metadata = fs::symlink_metadata(path)?;
            if metadata.mode() & 0o077 != 0 {
                return Err(refused());
            }
        }
        let inner = CanonicalIsolatedProfile::reopen(path)?;
        #[cfg(unix)]
        let identity = {
            use std::os::unix::fs::MetadataExt;
            let metadata = fs::symlink_metadata(path)?;
            (metadata.dev(), metadata.ino())
        };
        let profile = Self {
            inner,
            #[cfg(unix)]
            identity,
        };
        profile.verify()?;
        Ok(profile)
    }

    pub fn directory(&self) -> &Path {
        self.inner.directory()
    }

    fn verify(&self) -> io::Result<()> {
        self.inner.verify()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let metadata = fs::symlink_metadata(self.inner.directory())?;
            if (metadata.dev(), metadata.ino()) != self.identity || metadata.mode() & 0o077 != 0 {
                return Err(refused());
            }
            for entry in fs::read_dir(self.inner.directory())? {
                let entry = entry?;
                if entry.metadata()?.nlink() != 1 {
                    return Err(refused());
                }
            }
        }
        Ok(())
    }

    fn into_inner(self) -> CanonicalIsolatedProfile {
        self.inner
    }

    pub fn save(&self, settings: &Settings) -> io::Result<()> {
        self.verify()?;
        self.inner.save(settings)?;
        self.verify()
    }
}

/// Canonical settings preview controller for macOS AppKit (`ToUi`/`FromUi`).
pub struct Preview {
    controller: CanonicalSettingsController,
}

impl Preview {
    pub fn new(profile: Option<IsolatedProfile>) -> Self {
        Self::with_catalog(profile, Vec::new())
    }

    pub fn with_catalog(profile: Option<IsolatedProfile>, catalog: Vec<OwnedCatalogVoice>) -> Self {
        Self::with_catalog_and_readiness(profile, catalog, None)
    }

    pub fn with_catalog_and_readiness(
        profile: Option<IsolatedProfile>,
        catalog: Vec<OwnedCatalogVoice>,
        readiness: Option<RuntimeReadinessSummary>,
    ) -> Self {
        Self::with_catalog_readiness_and_control(profile, catalog, readiness, None)
    }

    pub fn with_catalog_readiness_and_control(
        profile: Option<IsolatedProfile>,
        catalog: Vec<OwnedCatalogVoice>,
        readiness: Option<RuntimeReadinessSummary>,
        runtime_control: Option<Box<dyn RuntimeSessionControlPort>>,
    ) -> Self {
        let inner = profile.map(IsolatedProfile::into_inner);
        Self {
            controller: CanonicalSettingsController::with_readiness_and_control(
                Provider::MacAvSpeech,
                catalog,
                inner,
                readiness,
                runtime_control,
            ),
        }
    }

    pub fn runtime_state(&self) -> Option<RuntimeSessionControlState> {
        self.controller.runtime_state()
    }

    pub fn committed(&self) -> &Settings {
        self.controller.committed()
    }

    pub fn draft(&self) -> &Settings {
        self.controller.draft()
    }

    pub fn load_status(&self) -> ProfileLoadStatus {
        self.controller.load_status()
    }

    pub fn open(&mut self) -> Option<ToUi> {
        self.controller.open()
    }

    pub fn event(&mut self, event: &FromUi) -> Vec<ToUi> {
        self.controller.event(event)
    }

    pub fn route_tool_ui_event(&mut self, event: &FromUi) -> bool {
        self.controller.route_tool_ui_event(event)
    }

    pub fn sync_live_voice_rate(&mut self, updated_voice: &VoiceSettings) -> Vec<ToUi> {
        self.controller.sync_live_voice_rate(updated_voice)
    }
}

/// Expose marker constants for tests and callers.
pub fn isolated_marker_name() -> &'static str {
    ISOLATED_MARKER
}

pub fn isolated_marker_content() -> &'static str {
    ISOLATED_MARKER_CONTENT
}

#[cfg(test)]
mod tests {
    use super::*;
    use allaloud_core::settings::multilingual::{Language as ConfigLanguage, Mode as ConfigMode};
    use allaloud_core::settings::registry::{self, Kind};
    use allaloud_runtime::settings_file::SettingsFolder;
    use allaloud_runtime::speech::multilingual::Availability;
    use allaloud_ui_model::{ControlKind, Value};
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_path(suffix: &str) -> io::Result<std::path::PathBuf> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        Ok(std::env::temp_dir().canonicalize()?.join(format!(
            "allaloud-ui-{}-{stamp}-{suffix}",
            std::process::id()
        )))
    }
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sample_catalog() -> Vec<OwnedCatalogVoice> {
        vec![
            OwnedCatalogVoice {
                provider: Provider::MacAvSpeech,
                opaque_id: "com.apple.voice.compact.en-US.Samantha".into(),
                display_name: "Samantha".into(),
                language_tag: Some("en-US".into()),
                availability: Availability::VerifiedInstalledLocal,
                is_novelty: false,
            },
            OwnedCatalogVoice {
                provider: Provider::MacAvSpeech,
                opaque_id: "com.apple.voice.compact.he-IL.Carmit".into(),
                display_name: "Carmit".into(),
                language_tag: Some("he-IL".into()),
                availability: Availability::VerifiedInstalledLocal,
                is_novelty: false,
            },
            OwnedCatalogVoice {
                provider: Provider::MacAvSpeech,
                opaque_id: "com.apple.voice.compact.ru-RU.Milena".into(),
                display_name: "Milena".into(),
                language_tag: Some("ru-RU".into()),
                availability: Availability::VerifiedInstalledLocal,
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
    fn preview_uses_real_registry_values_and_refuses_unsupported_or_invalid_fields() {
        let mut preview = Preview::with_catalog(None, sample_catalog());
        let Some(ToUi::DialogShow { dialog }) = preview.open() else {
            assert!(preview.open().is_some());
            return;
        };
        assert!(dialog
            .controls
            .iter()
            .any(|c| c.id == "voice.default_local"));
        assert!(dialog
            .controls
            .iter()
            .any(|c| c.id == "voice.multilingual.mode"));
        assert!(dialog
            .controls
            .iter()
            .any(|c| c.id == "voice.multilingual.en_voice"));
        assert!(dialog
            .controls
            .iter()
            .any(|c| c.id == "voice.multilingual.he_voice"));
        assert!(dialog
            .controls
            .iter()
            .any(|c| c.id == "voice.multilingual.ru_voice"));
        assert!(!dialog.controls.iter().any(|c| c.id == "voice.synthesizer"));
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
                    allaloud_core::settings::TypingEcho::None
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
        drop(preview);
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
    fn isolated_profile_reopen_restores_persisted_multilingual_settings_and_refuses_unmarked_dirs(
    ) -> io::Result<()> {
        let path = test_path("reopen-profile")?;
        let _cleanup = Cleanup(path.clone());
        {
            let profile = IsolatedProfile::create(&path)?;
            let mut preview = Preview::with_catalog(Some(profile), sample_catalog());
            let _ = preview.open();
            preview.event(&change(1, "voice.rate", Value::Number(4)));
            preview.event(&change(1, "voice.volume", Value::Number(70)));
            preview.event(&change(1, "voice.multilingual.mode", Value::Selected(2)));
            preview.event(&change(
                1,
                "voice.multilingual.en_voice",
                Value::Selected(1),
            ));
            preview.event(&change(
                1,
                "voice.multilingual.he_voice",
                Value::Selected(1),
            ));
            preview.event(&change(
                1,
                "voice.multilingual.ru_voice",
                Value::Selected(1),
            ));
            preview.event(&press(1, "apply"));
            assert_eq!(preview.committed().voice.rate, 4);
            assert_eq!(preview.committed().voice.volume, 70);
        }
        // Relaunch against the same isolated profile directory.
        let reopened = IsolatedProfile::reopen(&path)?;
        let mut relaunched = Preview::with_catalog(Some(reopened), sample_catalog());
        assert_eq!(relaunched.committed().voice.rate, 4);
        assert_eq!(relaunched.committed().voice.volume, 70);
        let ml = relaunched
            .committed()
            .voice
            .multilingual
            .as_ref()
            .ok_or_else(|| io::Error::other("missing persisted multilingual settings"))?;
        assert_eq!(ml.mode, ConfigMode::Auto);
        assert_eq!(ml.default_language, ConfigLanguage::English);
        assert_eq!(
            ml.voices.hebrew.as_ref().map(|v| v.id.as_str()),
            Some("com.apple.voice.compact.he-IL.Carmit")
        );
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
