//! Resolve persisted opaque selections using only the current native owner's
//! catalog. No guessing from display names, silent provider substitution or
//! offline claims based solely on configuration.
use okur_core::settings::multilingual::{
    Language as ConfigLanguage, Mode as ConfigMode, MultilingualSettings, Provider,
};
use okur_language::{Language, Mode, Profile, Voice};

pub const MAX_CATALOG_ENTRIES: usize = 4096;

/// The native provider must establish this evidence; configuration cannot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    VerifiedInstalledLocal,
    DownloadRequired,
    RemoteOnly,
    Unknown,
}

#[derive(Debug, Clone, Copy)]
pub struct CatalogVoice<'a> {
    pub provider: Provider,
    pub opaque_id: &'a str,
    pub language_tag: Option<&'a str>,
    pub availability: Availability,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceStatus {
    Ready,
    MissingSelection,
    InvalidSelection,
    DifferentProvider,
    NotInstalled,
    AmbiguousIdentity,
    UnknownOrWrongLocale,
    DownloadRequired,
    RemoteOnly,
    UnverifiedAvailability,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidGeneration,
    CatalogTooLarge,
}

/// Diagnostics have stable order English, Hebrew, Russian and never embed
/// native voice IDs or source content.
#[derive(Debug, Clone, Copy)]
pub enum Resolution<'a> {
    Bypass,
    Active {
        profile: Profile<'a>,
        statuses: [VoiceStatus; 3],
    },
}

fn language(l: ConfigLanguage) -> Language {
    match l {
        ConfigLanguage::English => Language::En,
        ConfigLanguage::Hebrew => Language::He,
        ConfigLanguage::Russian => Language::Ru,
    }
}

fn resolve_voice<'a>(
    config: &'a MultilingualSettings,
    current_provider: Provider,
    catalog: &'a [CatalogVoice<'a>],
    lang: ConfigLanguage,
) -> (Option<Voice<'a>>, VoiceStatus) {
    let Some(selection) = config.voices.choice(lang) else {
        return (None, VoiceStatus::MissingSelection);
    };
    if !selection.valid() {
        return (None, VoiceStatus::InvalidSelection);
    }
    if selection.provider != current_provider {
        return (None, VoiceStatus::DifferentProvider);
    }
    let mut matching = catalog
        .iter()
        .filter(|voice| voice.provider == selection.provider && voice.opaque_id == selection.id);
    let Some(found) = matching.next() else {
        return (None, VoiceStatus::NotInstalled);
    };
    if matching.next().is_some() {
        return (None, VoiceStatus::AmbiguousIdentity);
    }
    if found.language_tag.and_then(ConfigLanguage::from_locale) != Some(lang) {
        return (None, VoiceStatus::UnknownOrWrongLocale);
    }
    let status = match found.availability {
        Availability::VerifiedInstalledLocal => VoiceStatus::Ready,
        Availability::DownloadRequired => VoiceStatus::DownloadRequired,
        Availability::RemoteOnly => VoiceStatus::RemoteOnly,
        Availability::Unknown => VoiceStatus::UnverifiedAvailability,
    };
    if status != VoiceStatus::Ready {
        return (None, status);
    }
    (
        Some(Voice {
            provider: selection.provider.key(),
            opaque_id: found.opaque_id,
            rate: selection.rate,
            available: true,
            offline: true,
        }),
        status,
    )
}

/// Current native provider is fixed for this parent. Catalog and settings must
/// be captured together, and any change must advance profile generation before
/// admitting another child. Off does no catalog lookup whatsoever.
pub fn resolve<'a>(
    config: Option<&'a MultilingualSettings>,
    current_provider: Provider,
    catalog: &'a [CatalogVoice<'a>],
    generation: u64,
) -> Result<Resolution<'a>, Error> {
    let Some(config) = config.filter(|c| c.mode != ConfigMode::Off) else {
        return Ok(Resolution::Bypass);
    };
    if generation == 0 {
        return Err(Error::InvalidGeneration);
    }
    if catalog.len() > MAX_CATALOG_ENTRIES {
        return Err(Error::CatalogTooLarge);
    }
    let resolved = [
        ConfigLanguage::English,
        ConfigLanguage::Hebrew,
        ConfigLanguage::Russian,
    ]
    .map(|lang| resolve_voice(config, current_provider, catalog, lang));
    let profile = Profile {
        mode: match config.mode {
            ConfigMode::Off => Mode::Off,
            ConfigMode::Auto => Mode::Auto,
            ConfigMode::MetadataOnly => Mode::MetadataOnly,
        },
        default: language(config.default_language),
        fallback: config.fallback_language.map(language),
        voices: resolved.map(|(voice, _)| voice),
        generation,
    };
    Ok(Resolution::Active {
        profile,
        statuses: resolved.map(|(_, status)| status),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use okur_core::settings::multilingual::{LanguageVoices, VoiceChoice};
    use okur_language::owner::local_voice;

    fn selected(provider: Provider, id: &str) -> VoiceChoice {
        VoiceChoice {
            provider,
            id: id.to_string(),
            rate: 2,
        }
    }
    fn config() -> MultilingualSettings {
        MultilingualSettings {
            mode: ConfigMode::Auto,
            default_language: ConfigLanguage::English,
            fallback_language: None,
            voices: LanguageVoices {
                english: Some(selected(Provider::MacAvSpeech, "opaque-en")),
                hebrew: Some(selected(Provider::MacAvSpeech, "opaque-he")),
                russian: Some(selected(Provider::MacAvSpeech, "opaque-ru")),
            },
        }
    }
    fn entry<'a>(
        id: &'a str,
        locale: &'static str,
        availability: Availability,
    ) -> CatalogVoice<'a> {
        CatalogVoice {
            provider: Provider::MacAvSpeech,
            opaque_id: id,
            language_tag: Some(locale),
            availability,
        }
    }
    #[test]
    fn exact_local_ids_and_locale_verified_no_name_based_fallback() -> Result<(), &'static str> {
        let conf = config();
        let cat = [
            entry("opaque-en", "en-US", Availability::VerifiedInstalledLocal),
            entry("opaque-he", "he-IL", Availability::VerifiedInstalledLocal),
            entry("opaque-ru", "ru-RU", Availability::VerifiedInstalledLocal),
        ];
        let Ok(Resolution::Active { profile, statuses }) =
            resolve(Some(&conf), Provider::MacAvSpeech, &cat, 3)
        else {
            return Err("active profile expected");
        };
        assert_eq!(statuses, [VoiceStatus::Ready; 3]);
        assert_eq!(
            local_voice(profile, Language::He).map(|v| (v.opaque_id, v.rate, v.provider)),
            Some(("opaque-he", 2, "macos-avspeech"))
        );
        assert_eq!(profile.generation, 3);
        assert_eq!(profile.fallback, None);
        let Ok(Resolution::Active { statuses, profile }) =
            resolve(Some(&conf), Provider::WindowsSapi5, &cat, 4)
        else {
            return Err("active profile expected");
        };
        assert_eq!(statuses, [VoiceStatus::DifferentProvider; 3]);
        assert!(profile.voices.iter().all(Option::is_none));
        Ok(())
    }
    #[test]
    fn duplicates_missing_disk_and_conflicting_tags_do_not_admit() -> Result<(), &'static str> {
        let conf = config();
        let cat = [
            entry("opaque-en", "en-US", Availability::VerifiedInstalledLocal),
            entry("opaque-en", "en-US", Availability::VerifiedInstalledLocal),
            entry("opaque-he", "he-IL", Availability::DownloadRequired),
            entry("opaque-ru", "ru-Latn", Availability::VerifiedInstalledLocal),
        ];
        let Ok(Resolution::Active { statuses, profile }) =
            resolve(Some(&conf), Provider::MacAvSpeech, &cat, 5)
        else {
            return Err("active profile expected");
        };
        assert_eq!(
            statuses,
            [
                VoiceStatus::AmbiguousIdentity,
                VoiceStatus::DownloadRequired,
                VoiceStatus::UnknownOrWrongLocale
            ]
        );
        assert!(profile.voices.iter().all(Option::is_none));
        let cat = [
            entry("opaque-en", "en-US", Availability::RemoteOnly),
            entry("opaque-he", "he-IL", Availability::Unknown),
        ];
        let Ok(Resolution::Active { statuses, profile }) =
            resolve(Some(&conf), Provider::MacAvSpeech, &cat, 5)
        else {
            return Err("active profile expected");
        };
        assert_eq!(
            statuses,
            [
                VoiceStatus::RemoteOnly,
                VoiceStatus::UnverifiedAvailability,
                VoiceStatus::NotInstalled
            ]
        );
        assert!(profile.voices.iter().all(Option::is_none));
        Ok(())
    }
    #[test]
    fn off_bypasses_catalog_even_if_absent_and_bad_selection_is_refused() -> Result<(), &'static str>
    {
        let mut conf = config();
        conf.mode = ConfigMode::Off;
        assert!(matches!(
            resolve(Some(&conf), Provider::MacAvSpeech, &[], 0),
            Ok(Resolution::Bypass)
        ));
        assert!(matches!(
            resolve(None, Provider::MacAvSpeech, &[], 0),
            Ok(Resolution::Bypass)
        ));
        conf.mode = ConfigMode::MetadataOnly;
        conf.voices.english = Some(VoiceChoice {
            rate: 999,
            ..selected(Provider::MacAvSpeech, "opaque-en")
        });
        conf.voices.hebrew = None;
        conf.fallback_language = Some(ConfigLanguage::Russian);
        let cat = [entry(
            "opaque-ru",
            "ru-RU",
            Availability::VerifiedInstalledLocal,
        )];
        let Ok(Resolution::Active { statuses, profile }) =
            resolve(Some(&conf), Provider::MacAvSpeech, &cat, 8)
        else {
            return Err("active profile expected");
        };
        assert_eq!(
            statuses,
            [
                VoiceStatus::InvalidSelection,
                VoiceStatus::MissingSelection,
                VoiceStatus::Ready
            ]
        );
        assert_eq!(profile.mode, Mode::MetadataOnly);
        assert_eq!(profile.fallback, Some(Language::Ru));
        assert!(matches!(
            resolve(Some(&conf), Provider::MacAvSpeech, &[], 0),
            Err(Error::InvalidGeneration)
        ));
        Ok(())
    }
}
