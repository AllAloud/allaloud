//! Native macOS AVSpeech voice catalog adapter and canonical `allaloud-language`
//! multilingual planning bridge.
//!
//! Portable mapping and planning helpers compile on every host so CI verifies
//! them on Linux and macOS; live AVSpeech enumeration is gated to macOS.

use allaloud_core::settings::multilingual::{
    Language as ConfigLanguage, Mode as ConfigMode, Provider,
};
use allaloud_core::settings::VoiceSettings;
use allaloud_runtime::speech::multilingual::{
    canonical_multilingual_settings, classify_macos_avspeech_availability,
    resolve_with_safe_fallback, Admission, DocumentFragment, DocumentPlanner, DocumentStatus,
    FallbackAction, Language as PlanLang, LanguageMode, OwnedCatalogVoice, Profile,
    SafeProfileResolution, VoiceFallbackNotice, VoiceStatus,
};

/// Platform-neutral representation of a macOS voice descriptor for catalog
/// conversion and portable testing.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MacVoiceInfo {
    pub id: String,
    pub name: String,
    pub language: String,
    pub verified_local: bool,
    pub is_novelty: bool,
    pub is_personal: bool,
}

/// Map macOS AVSpeech voice descriptors into the canonical runtime catalog.
pub fn catalog_from_mac_voices(voices: &[MacVoiceInfo]) -> Vec<OwnedCatalogVoice> {
    voices
        .iter()
        .map(|v| OwnedCatalogVoice {
            provider: Provider::MacAvSpeech,
            opaque_id: v.id.clone(),
            display_name: v.name.clone(),
            language_tag: (!v.language.is_empty()).then_some(v.language.clone()),
            availability: classify_macos_avspeech_availability(v.verified_local),
            is_novelty: v.is_novelty,
        })
        .collect()
}

/// One planned child segment for macOS AVSpeech: `(voice_id, rate_i16, volume_u8, text)`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlannedMacSegment {
    pub voice_id: String,
    pub rate: i16,
    pub volume: u8,
    pub text: String,
}

/// Plan ordinary text through the canonical `allaloud-language` Unicode 16 planner
/// using an already-resolved [`SafeProfileResolution`]. Preserves exact byte and
/// character ordering without losing punctuation, digits, or combining marks.
pub fn plan_segments_for_resolution(
    text: &str,
    resolution: &SafeProfileResolution,
    default_volume: u8,
    source_revision: u64,
    allow_default_fallback: bool,
) -> Option<Vec<PlannedMacSegment>> {
    let volume = default_volume.min(100);
    if text.trim().is_empty() {
        return Some(Vec::new());
    }
    if resolution.mode == ConfigMode::Off {
        let def = resolution.default_voice.as_ref()?;
        return Some(vec![PlannedMacSegment {
            voice_id: def.opaque_id.clone(),
            rate: def.rate,
            volume,
            text: text.to_owned(),
        }]);
    }

    let profile = resolution.as_language_profile();
    let rev = source_revision.max(1);
    let mut planner =
        DocumentPlanner::new(Admission::Ordinary, profile, &[], &[], rev, None).ok()?;

    let bytes = text.as_bytes();
    let mut cursor = 0usize;
    let mut frag = DocumentFragment::default();
    let mut out = Vec::new();

    loop {
        while cursor < bytes.len() && planner.room() > 0 {
            let take = planner.room().min(bytes.len() - cursor);
            let chunk = bytes.get(cursor..cursor + take)?;
            let eof = cursor + take == bytes.len();
            planner.feed(rev, resolution.generation, chunk, eof).ok()?;
            cursor += take;
        }
        match planner
            .next_fragment(rev, resolution.generation, &mut frag, |_| {})
            .ok()?
        {
            DocumentStatus::NeedInput => {
                if cursor >= bytes.len() {
                    planner.feed(rev, resolution.generation, &[], true).ok()?;
                }
            }
            DocumentStatus::Done => break,
            DocumentStatus::Fragment => {
                for run in &frag.runs {
                    let start_rel = run.start.utf8.checked_sub(frag.start.utf8)?;
                    let end_rel = run.end.utf8.checked_sub(frag.start.utf8)?;
                    let slice = frag.text.get(start_rel..end_rel)?;
                    if slice.is_empty() {
                        continue;
                    }
                    let idx = match run.effective {
                        Some(PlanLang::En) => Some(0usize),
                        Some(PlanLang::He) => Some(1usize),
                        Some(PlanLang::Ru) => Some(2usize),
                        _ => None,
                    };
                    let binding = idx
                        .and_then(|i| resolution.language_voices.get(i).and_then(Option::as_ref))
                        .or(if allow_default_fallback {
                            resolution.default_voice.as_ref()
                        } else {
                            None
                        })?;
                    out.push(PlannedMacSegment {
                        voice_id: binding.opaque_id.clone(),
                        rate: binding.rate,
                        volume,
                        text: slice.to_owned(),
                    });
                }
            }
        }
    }
    Some(out)
}

/// Content-free receipt from non-speaking native catalog & multilingual planning
/// qualification (strictly metadata/planning only; never claims audible speech).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CatalogQualificationReceipt {
    pub passed: bool,
    pub total_voices: usize,
    pub verified_local_voices: usize,
    pub en_local: usize,
    pub he_local: usize,
    pub ru_local: usize,
    pub planned_mixed_runs: usize,
    pub exact_reconstruction: bool,
    pub disappeared_voice_safe_fallback: bool,
    pub nonexistent_voice_refused: bool,
    pub protected_refused: bool,
}

/// Run the deterministic catalog/planner qualification against a provided catalog
/// (called with live `AVSpeechSynthesisVoice` entries on macOS and with fixture
/// catalogs in portable unit tests).
pub fn qualify_catalog_entries(
    catalog: &[OwnedCatalogVoice],
    verify_exists: impl Fn(&str) -> bool,
) -> CatalogQualificationReceipt {
    let pick_lang = |lang: ConfigLanguage| -> Option<&OwnedCatalogVoice> {
        catalog
            .iter()
            .find(|v| {
                v.provider == Provider::MacAvSpeech
                    && v.is_verified_local()
                    && !v.is_novelty
                    && v.supported_language() == Some(lang)
            })
            .or_else(|| {
                catalog.iter().find(|v| {
                    v.provider == Provider::MacAvSpeech
                        && v.is_verified_local()
                        && v.supported_language() == Some(lang)
                })
            })
    };

    let en = pick_lang(ConfigLanguage::English);
    let he = pick_lang(ConfigLanguage::Hebrew);
    let ru = pick_lang(ConfigLanguage::Russian);

    let total_voices = catalog.len();
    let verified_local_voices = catalog.iter().filter(|v| v.is_verified_local()).count();
    let en_local = catalog
        .iter()
        .filter(|v| {
            v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::English)
        })
        .count();
    let he_local = catalog
        .iter()
        .filter(|v| v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::Hebrew))
        .count();
    let ru_local = catalog
        .iter()
        .filter(|v| {
            v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::Russian)
        })
        .count();

    let mut planned_mixed_runs = 0usize;
    let mut exact_reconstruction = false;
    let mut all_selected_exist = false;

    if let (Some(en_v), Some(he_v), Some(ru_v)) = (en, he, ru) {
        all_selected_exist = verify_exists(&en_v.opaque_id)
            && verify_exists(&he_v.opaque_id)
            && verify_exists(&ru_v.opaque_id);
        let settings: VoiceSettings = canonical_multilingual_settings(
            Provider::MacAvSpeech,
            ConfigMode::Auto,
            ConfigLanguage::English,
            Some(ConfigLanguage::English),
            Some(&en_v.opaque_id),
            Some(&he_v.opaque_id),
            Some(&ru_v.opaque_id),
            2,
            -1,
            1,
            80,
        );
        if let Ok(resolved) = resolve_with_safe_fallback(
            settings.multilingual.as_ref(),
            settings.voice.as_deref(),
            2,
            Provider::MacAvSpeech,
            catalog,
            1,
            false,
        ) {
            let sample = "Order #42: Hello world! שלום עולם — Привет мир! A😀e\u{0301}";
            if let Some(segs) = plan_segments_for_resolution(sample, &resolved, 80, 1, false) {
                planned_mixed_runs = segs.len();
                let recon: String = segs.iter().map(|s| s.text.as_str()).collect();
                exact_reconstruction = recon == sample && segs.len() >= 3;
            }
        }
    }

    // Verify disappeared user-selected voice triggers explicit safe local fallback.
    let disappeared_voice_safe_fallback = if let Some(en_v) = en {
        let missing_cfg = canonical_multilingual_settings(
            Provider::MacAvSpeech,
            ConfigMode::Auto,
            ConfigLanguage::English,
            None,
            Some(&en_v.opaque_id),
            Some("com.allaloud.disappeared.hebrew.9999"),
            Some("com.allaloud.disappeared.russian.9999"),
            0,
            0,
            0,
            75,
        );
        resolve_with_safe_fallback(
            missing_cfg.multilingual.as_ref(),
            missing_cfg.voice.as_deref(),
            0,
            Provider::MacAvSpeech,
            catalog,
            2,
            true,
        )
        .is_ok_and(|res| {
            res.statuses == [VoiceStatus::Ready, VoiceStatus::NotInstalled, VoiceStatus::NotInstalled]
                && res.fallback_notices.len() == 2
                && res.fallback_notices.iter().all(|n| {
                    matches!(
                        n.action,
                        FallbackAction::VerifiedLocalDefault { ref fallback_id } if fallback_id == &en_v.opaque_id
                    )
                })
        })
    } else {
        false
    };

    let nonexistent_voice_refused = !verify_exists("com.allaloud.invalid.voice.9999");

    // Verify protected input is refused before planning.
    let protected_refused = DocumentPlanner::new(
        Admission::Protected,
        Profile {
            mode: LanguageMode::Auto,
            default: PlanLang::En,
            fallback: None,
            voices: [None, None, None],
            generation: 1,
        },
        &[],
        &[],
        1,
        None,
    )
    .is_err();

    let passed = all_selected_exist
        && exact_reconstruction
        && disappeared_voice_safe_fallback
        && nonexistent_voice_refused
        && protected_refused
        && verified_local_voices > 0;

    CatalogQualificationReceipt {
        passed,
        total_voices,
        verified_local_voices,
        en_local,
        he_local,
        ru_local,
        planned_mixed_runs,
        exact_reconstruction,
        disappeared_voice_safe_fallback,
        nonexistent_voice_refused,
        protected_refused,
    }
}

#[cfg(target_os = "macos")]
pub fn enumerate_native_catalog() -> Vec<OwnedCatalogVoice> {
    let raw: Vec<MacVoiceInfo> = crate::reader_native::list_voices()
        .into_iter()
        .map(|v| MacVoiceInfo {
            id: v.id,
            name: v.name,
            language: v.language,
            verified_local: v.verified_local,
            is_novelty: v.is_novelty,
            is_personal: v.is_personal,
        })
        .collect();
    catalog_from_mac_voices(&raw)
}

#[cfg(target_os = "macos")]
pub fn qualify_native_multilingual_catalog() -> CatalogQualificationReceipt {
    let catalog = enumerate_native_catalog();
    qualify_catalog_entries(&catalog, crate::reader_native::voice_exists)
}

/// Convenience helper re-exporting fallback notice type for native callers.
pub type MacFallbackNotice = VoiceFallbackNotice;

#[cfg(test)]
mod tests {
    use super::*;
    use allaloud_runtime::speech::multilingual::Availability;

    fn synthetic_mac_voices() -> Vec<MacVoiceInfo> {
        vec![
            MacVoiceInfo {
                id: "com.apple.voice.compact.en-US.Samantha".into(),
                name: "Samantha".into(),
                language: "en-US".into(),
                verified_local: true,
                is_novelty: false,
                is_personal: false,
            },
            MacVoiceInfo {
                id: "com.apple.voice.compact.he-IL.Carmit".into(),
                name: "Carmit".into(),
                language: "he-IL".into(),
                verified_local: true,
                is_novelty: false,
                is_personal: false,
            },
            MacVoiceInfo {
                id: "com.apple.voice.compact.ru-RU.Milena".into(),
                name: "Milena".into(),
                language: "ru-RU".into(),
                verified_local: true,
                is_novelty: false,
                is_personal: false,
            },
            MacVoiceInfo {
                id: "com.apple.voice.enhanced.en-US.Undownloaded".into(),
                name: "Undownloaded".into(),
                language: "en-US".into(),
                verified_local: false,
                is_novelty: false,
                is_personal: false,
            },
        ]
    }

    #[test]
    fn mac_catalog_maps_availability_and_plans_exact_multilingual_runs() {
        let voices = synthetic_mac_voices();
        let catalog = catalog_from_mac_voices(&voices);
        assert_eq!(catalog.len(), 4);
        assert_eq!(
            catalog.get(3).map(|v| v.availability),
            Some(Availability::DownloadRequired)
        );
        let receipt = qualify_catalog_entries(&catalog, |id| {
            voices.iter().any(|v| v.id == id && v.verified_local)
        });
        assert!(receipt.passed, "receipt={receipt:?}");
        assert_eq!(receipt.verified_local_voices, 3);
        assert!(receipt.exact_reconstruction);
        assert!(receipt.disappeared_voice_safe_fallback);
        assert!(receipt.nonexistent_voice_refused);
        assert!(receipt.protected_refused);
    }
}
