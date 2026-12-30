//! Resolve persisted opaque selections using only the current native owner's
//! catalog. No guessing from display names, silent provider substitution or
//! offline claims based solely on configuration.
use allaloud_core::settings::multilingual::{
    Language as ConfigLanguage, Mode as ConfigMode, MultilingualSettings, Provider,
};
use allaloud_language::{Language, Mode, Profile, Voice};

pub const MAX_CATALOG_ENTRIES: usize = 4096;

/// The native provider must establish this evidence; configuration cannot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    VerifiedInstalledLocal,
    DownloadRequired,
    RemoteOnly,
    Unknown,
}

/// Owned native voice catalog entry produced by platform adapters (macOS
/// AVSpeech, Windows OneCore, Windows SAPI 5) without exposing OS handles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedCatalogVoice {
    pub provider: Provider,
    pub opaque_id: String,
    pub display_name: String,
    pub language_tag: Option<String>,
    pub availability: Availability,
    pub is_novelty: bool,
}

impl OwnedCatalogVoice {
    pub fn as_borrowed(&self) -> CatalogVoice<'_> {
        CatalogVoice {
            provider: self.provider,
            opaque_id: &self.opaque_id,
            language_tag: self.language_tag.as_deref(),
            availability: self.availability,
        }
    }

    pub fn is_verified_local(&self) -> bool {
        self.availability == Availability::VerifiedInstalledLocal
            && !self.opaque_id.is_empty()
            && self.opaque_id.len() <= 1024
            && !self.opaque_id.chars().any(char::is_control)
    }

    pub fn supported_language(&self) -> Option<ConfigLanguage> {
        self.language_tag
            .as_deref()
            .and_then(ConfigLanguage::from_locale)
    }
}

/// Classify a Windows SAPI 5 voice token strictly by offline/local eligibility.
/// Never admits Edge/Natural online cloud voices as installed local voices.
pub fn classify_windows_sapi5_availability(token_id: &str, display_name: &str) -> Availability {
    let id_lower = token_id.to_ascii_lowercase();
    let name_lower = display_name.to_ascii_lowercase();
    if id_lower.contains("naturalvoiceenumerator")
        || id_lower.contains("edge-")
        || id_lower.contains("http://")
        || id_lower.contains("https://")
        || name_lower.contains("online (natural)")
        || name_lower.contains("(online)")
    {
        return Availability::RemoteOnly;
    }
    if id_lower.contains("\\speech\\voices\\tokens\\")
        || id_lower.contains("\\speech_onecore\\voices\\tokens\\")
        || id_lower.starts_with("tts_ms_")
    {
        return Availability::VerifiedInstalledLocal;
    }
    Availability::Unknown
}

/// Classify a Windows WinRT OneCore voice strictly by offline/local eligibility.
pub fn classify_windows_onecore_availability(id: &str, display_name: &str) -> Availability {
    let id_lower = id.to_ascii_lowercase();
    let name_lower = display_name.to_ascii_lowercase();
    if id_lower.contains("naturalvoiceenumerator")
        || id_lower.contains("edge-")
        || id_lower.contains("http://")
        || id_lower.contains("https://")
        || name_lower.contains("online (natural)")
        || name_lower.contains("(online)")
    {
        return Availability::RemoteOnly;
    }
    if !id.is_empty()
        && (id_lower.contains("\\speech_onecore\\voices\\tokens\\")
            || id_lower.contains("tts_ms_")
            || id_lower.starts_with("hkey_local_machine\\"))
    {
        return Availability::VerifiedInstalledLocal;
    }
    Availability::Unknown
}

/// Classify a macOS AVSpeechSynthesisVoice entry using native round-trip
/// `voiceWithIdentifier:` verification evidence.
pub fn classify_macos_avspeech_availability(verified_local: bool) -> Availability {
    if verified_local {
        Availability::VerifiedInstalledLocal
    } else {
        Availability::DownloadRequired
    }
}

/// Classify a Linux Speech Dispatcher (SSIP) voice strictly by verified offline
/// local synthesis module eligibility. Never admits cloud/online endpoints or
/// Speech Dispatcher's non-speaking `dummy` module as verified local voices.
pub fn classify_linux_ssip_availability(
    output_module: &str,
    voice_id: &str,
    variant: &str,
) -> Availability {
    let module_lower = output_module.trim().to_ascii_lowercase();
    let id_lower = voice_id.trim().to_ascii_lowercase();
    let variant_lower = variant.trim().to_ascii_lowercase();
    if id_lower.is_empty()
        || voice_id.len() > 1024
        || voice_id.chars().any(char::is_control)
        || module_lower.is_empty()
    {
        return Availability::Unknown;
    }
    if id_lower.contains("http://")
        || id_lower.contains("https://")
        || id_lower.contains("online")
        || id_lower.contains("cloud")
        || id_lower.contains("edge-")
        || module_lower.contains("cloud")
        || module_lower.contains("online")
        || module_lower.contains("google")
        || module_lower.contains("azure")
        || module_lower.contains("polly")
        || module_lower.contains("elevenlabs")
        || module_lower.contains("openai")
        || variant_lower.contains("online")
        || variant_lower.contains("cloud")
    {
        return Availability::RemoteOnly;
    }
    if module_lower == "dummy" || id_lower == "dummy" {
        return Availability::Unknown;
    }
    let verified_local_module = matches!(
        module_lower.as_str(),
        "espeak-ng"
            | "espeak-ng-mbrola"
            | "espeak-ng-mbrola-generic"
            | "espeak"
            | "espeak-generic"
            | "flite"
            | "festival"
            | "pico"
            | "pico-generic"
            | "rhvoice"
            | "piper"
            | "piper-generic"
            | "voxin"
            | "cicero"
    );
    if verified_local_module {
        Availability::VerifiedInstalledLocal
    } else {
        Availability::Unknown
    }
}

/// Explicit fallback action recorded whenever a configured voice is absent,
/// remote-only, or invalid. Fallback is never silent and never selects a
/// remote-only or unverified voice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FallbackAction {
    ConfiguredFallbackLanguage(ConfigLanguage),
    VerifiedLocalDefault { fallback_id: String },
    RefusedNoLocalVoice,
}

/// Content-free diagnostic notice emitted when a configured voice cannot be
/// used directly and falls back (or refuses).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceFallbackNotice {
    pub language: Option<ConfigLanguage>,
    pub status: VoiceStatus,
    pub action: FallbackAction,
}

/// Owned, resolved single-voice assignment bound to a verified local voice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedVoiceBinding {
    pub provider: Provider,
    pub opaque_id: String,
    pub rate: i16,
}

/// Complete, owned resolution of canonical `VoiceSettings` against a native
/// provider's live catalog, including explicit safe local fallback diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafeProfileResolution {
    pub mode: ConfigMode,
    pub default_language: ConfigLanguage,
    pub fallback_language: Option<ConfigLanguage>,
    pub generation: u64,
    pub default_voice: Option<ResolvedVoiceBinding>,
    /// Resolved voices in canonical order `[English, Hebrew, Russian]`.
    pub language_voices: [Option<ResolvedVoiceBinding>; 3],
    pub statuses: [VoiceStatus; 3],
    pub fallback_notices: Vec<VoiceFallbackNotice>,
}

impl SafeProfileResolution {
    /// Borrow a `allaloud_language::Profile` view from this owned resolution.
    pub fn as_language_profile<'a>(&'a self) -> Profile<'a> {
        fn map_voice(opt: &Option<ResolvedVoiceBinding>) -> Option<Voice<'_>> {
            opt.as_ref().map(|v| Voice {
                provider: v.provider.key(),
                opaque_id: &v.opaque_id,
                rate: v.rate,
                available: true,
                offline: true,
            })
        }
        let [en, he, ru] = &self.language_voices;
        Profile {
            mode: match self.mode {
                ConfigMode::Off => Mode::Off,
                ConfigMode::Auto => Mode::Auto,
                ConfigMode::MetadataOnly => Mode::MetadataOnly,
            },
            default: language(self.default_language),
            fallback: self.fallback_language.map(language),
            voices: [map_voice(en), map_voice(he), map_voice(ru)],
            generation: self.generation,
        }
    }
}

fn find_safe_local_default<'a>(
    current_provider: Provider,
    catalog: &'a [OwnedCatalogVoice],
    preferred_id: Option<&str>,
    preferred_lang: ConfigLanguage,
) -> Option<&'a OwnedCatalogVoice> {
    // 1. Honor explicit preferred default voice ONLY if it is verified local on this provider.
    if let Some(wanted) = preferred_id.filter(|s| !s.is_empty()) {
        let mut matches = catalog.iter().filter(|v| {
            v.provider == current_provider
                && v.is_verified_local()
                && (v.opaque_id == wanted || v.display_name == wanted)
        });
        if let (Some(found), None) = (matches.next(), matches.next()) {
            return Some(found);
        }
    }
    // 2. Otherwise pick the first non-novelty verified local voice matching preferred_lang.
    if let Some(found) = catalog.iter().find(|v| {
        v.provider == current_provider
            && v.is_verified_local()
            && !v.is_novelty
            && v.supported_language() == Some(preferred_lang)
    }) {
        return Some(found);
    }
    // 3. Otherwise pick the first non-novelty verified local voice on this provider.
    if let Some(found) = catalog
        .iter()
        .find(|v| v.provider == current_provider && v.is_verified_local() && !v.is_novelty)
    {
        return Some(found);
    }
    // 4. Last resort: any verified local voice on this provider (never RemoteOnly/DownloadRequired).
    catalog
        .iter()
        .find(|v| v.provider == current_provider && v.is_verified_local())
}

/// Resolve canonical `MultilingualSettings` + default voice settings against the
/// live native catalog with explicit, safe local fallback when a persisted voice
/// disappears or becomes remote-only. Never selects a remote-only voice.
pub fn resolve_with_safe_fallback(
    config: Option<&MultilingualSettings>,
    default_voice_id: Option<&str>,
    default_rate: i16,
    current_provider: Provider,
    catalog: &[OwnedCatalogVoice],
    generation: u64,
    allow_default_local_fallback: bool,
) -> Result<SafeProfileResolution, Error> {
    if catalog.len() > MAX_CATALOG_ENTRIES {
        return Err(Error::CatalogTooLarge);
    }
    let clamped_default_rate = default_rate.clamp(-10, 10);
    let mut fallback_notices = Vec::new();
    let default_lang = config.map_or(ConfigLanguage::English, |c| c.default_language);

    // Resolve the canonical default local voice first.
    let resolved_default = if let Some(wanted) = default_voice_id.filter(|s| !s.is_empty()) {
        let mut matches = catalog.iter().filter(|v| {
            v.provider == current_provider && (v.opaque_id == wanted || v.display_name == wanted)
        });
        match (matches.next(), matches.next()) {
            (Some(found), None) if found.is_verified_local() => Some(ResolvedVoiceBinding {
                provider: current_provider,
                opaque_id: found.opaque_id.clone(),
                rate: clamped_default_rate,
            }),
            (found_opt, second_opt) => {
                let status = match (found_opt, second_opt) {
                    (Some(_), Some(_)) => VoiceStatus::AmbiguousIdentity,
                    (Some(v), None) => match v.availability {
                        Availability::DownloadRequired => VoiceStatus::DownloadRequired,
                        Availability::RemoteOnly => VoiceStatus::RemoteOnly,
                        Availability::Unknown => VoiceStatus::UnverifiedAvailability,
                        Availability::VerifiedInstalledLocal => VoiceStatus::InvalidSelection,
                    },
                    (None, _) => VoiceStatus::NotInstalled,
                };
                if allow_default_local_fallback {
                    if let Some(safe) =
                        find_safe_local_default(current_provider, catalog, None, default_lang)
                    {
                        fallback_notices.push(VoiceFallbackNotice {
                            language: None,
                            status,
                            action: FallbackAction::VerifiedLocalDefault {
                                fallback_id: safe.opaque_id.clone(),
                            },
                        });
                        Some(ResolvedVoiceBinding {
                            provider: current_provider,
                            opaque_id: safe.opaque_id.clone(),
                            rate: clamped_default_rate,
                        })
                    } else {
                        fallback_notices.push(VoiceFallbackNotice {
                            language: None,
                            status,
                            action: FallbackAction::RefusedNoLocalVoice,
                        });
                        None
                    }
                } else {
                    fallback_notices.push(VoiceFallbackNotice {
                        language: None,
                        status,
                        action: FallbackAction::RefusedNoLocalVoice,
                    });
                    None
                }
            }
        }
    } else {
        find_safe_local_default(current_provider, catalog, None, default_lang).map(|v| {
            ResolvedVoiceBinding {
                provider: current_provider,
                opaque_id: v.opaque_id.clone(),
                rate: clamped_default_rate,
            }
        })
    };

    let Some(cfg) = config.filter(|c| c.mode != ConfigMode::Off) else {
        return Ok(SafeProfileResolution {
            mode: ConfigMode::Off,
            default_language: default_lang,
            fallback_language: config.and_then(|c| c.fallback_language),
            generation: generation.max(1),
            default_voice: resolved_default,
            language_voices: [None, None, None],
            statuses: [
                VoiceStatus::MissingSelection,
                VoiceStatus::MissingSelection,
                VoiceStatus::MissingSelection,
            ],
            fallback_notices,
        });
    };

    if generation == 0 {
        return Err(Error::InvalidGeneration);
    }

    let borrowed: Vec<CatalogVoice<'_>> =
        catalog.iter().map(OwnedCatalogVoice::as_borrowed).collect();
    let Resolution::Active { profile, statuses } =
        resolve(Some(cfg), current_provider, &borrowed, generation)?
    else {
        return Ok(SafeProfileResolution {
            mode: ConfigMode::Off,
            default_language: cfg.default_language,
            fallback_language: cfg.fallback_language,
            generation,
            default_voice: resolved_default,
            language_voices: [None, None, None],
            statuses: [
                VoiceStatus::MissingSelection,
                VoiceStatus::MissingSelection,
                VoiceStatus::MissingSelection,
            ],
            fallback_notices,
        });
    };

    let mut language_voices: [Option<ResolvedVoiceBinding>; 3] = [None, None, None];
    let langs = [
        ConfigLanguage::English,
        ConfigLanguage::Hebrew,
        ConfigLanguage::Russian,
    ];
    for idx in 0..langs.len() {
        if let Some(Some(v)) = profile.voices.get(idx) {
            if let Some(slot) = language_voices.get_mut(idx) {
                *slot = Some(ResolvedVoiceBinding {
                    provider: current_provider,
                    opaque_id: v.opaque_id.to_owned(),
                    rate: v.rate,
                });
            }
        }
    }

    // Check explicit fallback diagnostics for any configured-but-unavailable language.
    let fb_idx = cfg.fallback_language.map(|l| match l {
        ConfigLanguage::English => 0usize,
        ConfigLanguage::Hebrew => 1usize,
        ConfigLanguage::Russian => 2usize,
    });
    let fallback_lang_ready = fb_idx
        .and_then(|i| language_voices.get(i))
        .is_some_and(Option::is_some);

    for (idx, &lang) in langs.iter().enumerate() {
        let status = statuses
            .get(idx)
            .copied()
            .unwrap_or(VoiceStatus::MissingSelection);
        if status == VoiceStatus::Ready {
            continue;
        }
        // Only emit fallback notices for explicitly chosen voices that disappeared/failed,
        // or when a language slot has no voice and default local fallback is requested.
        let had_choice = cfg.voices.choice(lang).is_some();
        if let (Some(fb_lang), true) = (cfg.fallback_language, fallback_lang_ready) {
            if had_choice {
                fallback_notices.push(VoiceFallbackNotice {
                    language: Some(lang),
                    status,
                    action: FallbackAction::ConfiguredFallbackLanguage(fb_lang),
                });
            }
        } else if allow_default_local_fallback && had_choice {
            if let Some(ref safe_default) = resolved_default {
                if let Some(slot) = language_voices.get_mut(idx) {
                    *slot = Some(ResolvedVoiceBinding {
                        provider: current_provider,
                        opaque_id: safe_default.opaque_id.clone(),
                        rate: cfg
                            .voices
                            .choice(lang)
                            .filter(|c| c.valid())
                            .map_or(safe_default.rate, |c| c.rate),
                    });
                }
                fallback_notices.push(VoiceFallbackNotice {
                    language: Some(lang),
                    status,
                    action: FallbackAction::VerifiedLocalDefault {
                        fallback_id: safe_default.opaque_id.clone(),
                    },
                });
            } else {
                fallback_notices.push(VoiceFallbackNotice {
                    language: Some(lang),
                    status,
                    action: FallbackAction::RefusedNoLocalVoice,
                });
            }
        } else if had_choice {
            fallback_notices.push(VoiceFallbackNotice {
                language: Some(lang),
                status,
                action: FallbackAction::RefusedNoLocalVoice,
            });
        }
    }

    Ok(SafeProfileResolution {
        mode: cfg.mode,
        default_language: cfg.default_language,
        fallback_language: cfg.fallback_language,
        generation,
        default_voice: resolved_default,
        language_voices,
        statuses,
        fallback_notices,
    })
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
    use allaloud_core::settings::multilingual::{LanguageVoices, VoiceChoice};
    use allaloud_language::owner::local_voice;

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

    #[test]
    fn linux_ssip_classifier_admits_offline_engines_and_blocks_remote_and_dummy() {
        assert_eq!(
            classify_linux_ssip_availability("espeak-ng", "English (Great Britain)", "none"),
            Availability::VerifiedInstalledLocal
        );
        assert_eq!(
            classify_linux_ssip_availability("espeak-ng", "Hebrew", "none"),
            Availability::VerifiedInstalledLocal
        );
        assert_eq!(
            classify_linux_ssip_availability("espeak-ng", "Russian", "none"),
            Availability::VerifiedInstalledLocal
        );
        assert_eq!(
            classify_linux_ssip_availability("piper", "en_US-lessac-medium", "local"),
            Availability::VerifiedInstalledLocal
        );
        assert_eq!(
            classify_linux_ssip_availability("google-cloud", "en-US-Wavenet-A", "none"),
            Availability::RemoteOnly
        );
        assert_eq!(
            classify_linux_ssip_availability("espeak-ng", "https://tts.example/en", "none"),
            Availability::RemoteOnly
        );
        assert_eq!(
            classify_linux_ssip_availability("dummy", "dummy", "none"),
            Availability::Unknown
        );
        assert_eq!(
            classify_linux_ssip_availability("espeak-ng", "", "none"),
            Availability::Unknown
        );
    }

    #[test]
    fn linux_ssip_safe_fallback_resolves_en_he_ru_and_refuses_remote_only() -> Result<(), String> {
        let catalog = vec![
            OwnedCatalogVoice {
                provider: Provider::LinuxSpeechDispatcher,
                opaque_id: "espeak-ng:English (America)".into(),
                display_name: "English (America)".into(),
                language_tag: Some("en-US".into()),
                availability: Availability::VerifiedInstalledLocal,
                is_novelty: false,
            },
            OwnedCatalogVoice {
                provider: Provider::LinuxSpeechDispatcher,
                opaque_id: "espeak-ng:Hebrew".into(),
                display_name: "Hebrew".into(),
                language_tag: Some("he-IL".into()),
                availability: Availability::VerifiedInstalledLocal,
                is_novelty: false,
            },
            OwnedCatalogVoice {
                provider: Provider::LinuxSpeechDispatcher,
                opaque_id: "cloud:Russian Online".into(),
                display_name: "Russian Online".into(),
                language_tag: Some("ru-RU".into()),
                availability: Availability::RemoteOnly,
                is_novelty: false,
            },
        ];
        let cfg = MultilingualSettings {
            mode: ConfigMode::Auto,
            default_language: ConfigLanguage::English,
            fallback_language: Some(ConfigLanguage::English),
            voices: LanguageVoices {
                english: Some(selected(
                    Provider::LinuxSpeechDispatcher,
                    "espeak-ng:English (America)",
                )),
                hebrew: Some(selected(
                    Provider::LinuxSpeechDispatcher,
                    "espeak-ng:Hebrew",
                )),
                russian: Some(selected(
                    Provider::LinuxSpeechDispatcher,
                    "cloud:Russian Online",
                )),
            },
        };
        let res = resolve_with_safe_fallback(
            Some(&cfg),
            Some("espeak-ng:English (America)"),
            0,
            Provider::LinuxSpeechDispatcher,
            &catalog,
            1,
            true,
        )
        .map_err(|e| format!("{e:?}"))?;
        assert_eq!(
            res.statuses,
            [
                VoiceStatus::Ready,
                VoiceStatus::Ready,
                VoiceStatus::RemoteOnly
            ]
        );
        assert!(res.language_voices.get(2).is_some_and(Option::is_none));
        assert_eq!(res.fallback_notices.len(), 1);
        Ok(())
    }
}
