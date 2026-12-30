//! Native Windows OneCore and SAPI 5 voice catalog adapters and canonical
//! `allaloud-language` multilingual planning bridge.
//!
//! Strictly classifies `NaturalVoiceEnumerator\Edge-*` and `Online (Natural)`
//! endpoints as `Availability::RemoteOnly` so online/cloud voices are NEVER
//! selected automatically or used as fallbacks.

use super::onecore::OneCoreEngine;
use super::sapi5::Sapi5Engine;
use super::{TtsEngine, TtsError};
use allaloud_core::settings::multilingual::{
    Language as ConfigLanguage, Mode as ConfigMode, Provider,
};
use allaloud_core::settings::VoiceSettings;
use allaloud_runtime::speech::multilingual::{
    canonical_multilingual_settings, classify_windows_onecore_availability,
    classify_windows_sapi5_availability, resolve_with_safe_fallback, Admission, Availability,
    DocumentFragment, DocumentPlanner, DocumentStatus, FallbackAction, Language as PlanLang,
    LanguageMode, OwnedCatalogVoice, Profile, SafeProfileResolution, VoiceStatus,
};

/// Enumerate installed local Windows OneCore voices with strict offline classification.
pub fn enumerate_onecore_catalog() -> Result<Vec<OwnedCatalogVoice>, TtsError> {
    let oc = OneCoreEngine::new()?;
    Ok(oc
        .get_voices()
        .into_iter()
        .map(|v| {
            let availability = classify_windows_onecore_availability(&v.id, &v.name);
            OwnedCatalogVoice {
                provider: Provider::WindowsOneCore,
                opaque_id: v.id,
                display_name: v.name,
                language_tag: v.language,
                availability,
                is_novelty: false,
            }
        })
        .collect())
}

/// Enumerate Windows SAPI 5 voices with strict offline classification.
/// `NaturalVoiceEnumerator\Edge-*` and `Online (Natural)` entries are marked
/// `Availability::RemoteOnly` and NEVER admitted as verified local voices.
pub fn enumerate_sapi5_catalog() -> Result<Vec<OwnedCatalogVoice>, TtsError> {
    let s5 = Sapi5Engine::new()?;
    Ok(s5
        .get_voices()
        .into_iter()
        .map(|v| {
            let availability = classify_windows_sapi5_availability(&v.id, &v.name);
            OwnedCatalogVoice {
                provider: Provider::WindowsSapi5,
                opaque_id: v.id,
                display_name: v.name,
                language_tag: v.language,
                availability,
                is_novelty: false,
            }
        })
        .collect())
}

/// Enumerate the catalog for the requested Windows provider.
pub fn enumerate_provider_catalog(provider: Provider) -> Result<Vec<OwnedCatalogVoice>, TtsError> {
    match provider {
        Provider::WindowsOneCore => enumerate_onecore_catalog(),
        Provider::WindowsSapi5 => enumerate_sapi5_catalog(),
        Provider::MacAvSpeech | Provider::LinuxSpeechDispatcher => Err(TtsError::InitFailed(
            "non-Windows speech provider is not available on Windows".into(),
        )),
    }
}

/// One planned child segment for Windows OneCore/SAPI 5.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlannedWindowsSegment {
    pub voice_id: String,
    pub rate: i16,
    pub text: String,
}

/// Plan ordinary text through the canonical `allaloud-language` Unicode 16 planner
/// using an already-resolved [`SafeProfileResolution`].
pub fn plan_windows_segments(
    text: &str,
    resolution: &SafeProfileResolution,
    source_revision: u64,
    allow_default_fallback: bool,
) -> Result<Vec<PlannedWindowsSegment>, TtsError> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    if resolution.mode == ConfigMode::Off {
        let def = resolution
            .default_voice
            .as_ref()
            .ok_or_else(|| TtsError::VoiceNotFound("no verified local default voice".into()))?;
        return Ok(vec![PlannedWindowsSegment {
            voice_id: def.opaque_id.clone(),
            rate: def.rate,
            text: text.to_owned(),
        }]);
    }

    let profile = resolution.as_language_profile();
    let rev = source_revision.max(1);
    let mut planner = DocumentPlanner::new(Admission::Ordinary, profile, &[], &[], rev, None)
        .map_err(|_| TtsError::SynthesisFailed("multilingual planner init failed".into()))?;

    let bytes = text.as_bytes();
    let mut cursor = 0usize;
    let mut frag = DocumentFragment::default();
    let mut out = Vec::new();

    loop {
        while cursor < bytes.len() && planner.room() > 0 {
            let take = planner.room().min(bytes.len() - cursor);
            let chunk = bytes
                .get(cursor..cursor + take)
                .ok_or_else(|| TtsError::SynthesisFailed("chunk bounds error".into()))?;
            let eof = cursor + take == bytes.len();
            planner
                .feed(rev, resolution.generation, chunk, eof)
                .map_err(|_| {
                    TtsError::SynthesisFailed("multilingual planner feed failed".into())
                })?;
            cursor += take;
        }
        match planner
            .next_fragment(rev, resolution.generation, &mut frag, |_| {})
            .map_err(|_| TtsError::SynthesisFailed("multilingual planner step failed".into()))?
        {
            DocumentStatus::NeedInput => {
                if cursor >= bytes.len() {
                    planner
                        .feed(rev, resolution.generation, &[], true)
                        .map_err(|_| TtsError::SynthesisFailed("multilingual EOF failed".into()))?;
                }
            }
            DocumentStatus::Done => break,
            DocumentStatus::Fragment => {
                for run in &frag.runs {
                    let start_rel =
                        run.start.utf8.checked_sub(frag.start.utf8).ok_or_else(|| {
                            TtsError::SynthesisFailed("run start underflow".into())
                        })?;
                    let end_rel = run
                        .end
                        .utf8
                        .checked_sub(frag.start.utf8)
                        .ok_or_else(|| TtsError::SynthesisFailed("run end underflow".into()))?;
                    let slice = frag
                        .text
                        .get(start_rel..end_rel)
                        .ok_or_else(|| TtsError::SynthesisFailed("run slice bounds".into()))?;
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
                        })
                        .ok_or_else(|| {
                            TtsError::VoiceNotFound("no verified local voice for language".into())
                        })?;
                    out.push(PlannedWindowsSegment {
                        voice_id: binding.opaque_id.clone(),
                        rate: binding.rate,
                        text: slice.to_owned(),
                    });
                }
            }
        }
    }
    Ok(out)
}

/// Content-free receipt from non-speaking Windows native catalog & readback
/// qualification (metadata/COM/WinRT readback only; never claims audible speech).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowsCatalogQualificationReceipt {
    pub passed: bool,
    pub onecore_total: usize,
    pub onecore_verified_local: usize,
    pub onecore_en: usize,
    pub onecore_he: usize,
    pub onecore_ru: usize,
    pub sapi5_total: usize,
    pub sapi5_verified_local: usize,
    pub sapi5_remote_only_blocked: usize,
    pub planned_mixed_runs: usize,
    pub exact_reconstruction: bool,
    pub disappeared_voice_safe_fallback: bool,
    pub remote_voice_refused: bool,
    pub onecore_rate_readback_ok: bool,
    pub onecore_volume_readback_ok: bool,
    pub sapi5_rate_readback_ok: bool,
    pub sapi5_volume_readback_ok: bool,
    pub protected_refused: bool,
}

/// Run safe, zero-audio native Windows OneCore + SAPI 5 catalog, readback,
/// fallback, and `allaloud-language` planning qualification.
pub fn qualify_windows_multilingual_catalog() -> WindowsCatalogQualificationReceipt {
    let onecore_catalog = enumerate_onecore_catalog().unwrap_or_default();
    let sapi5_catalog = enumerate_sapi5_catalog().unwrap_or_default();

    let onecore_total = onecore_catalog.len();
    let onecore_verified_local = onecore_catalog
        .iter()
        .filter(|v| v.is_verified_local())
        .count();
    let onecore_en = onecore_catalog
        .iter()
        .filter(|v| {
            v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::English)
        })
        .count();
    let onecore_he = onecore_catalog
        .iter()
        .filter(|v| v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::Hebrew))
        .count();
    let onecore_ru = onecore_catalog
        .iter()
        .filter(|v| {
            v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::Russian)
        })
        .count();

    let sapi5_total = sapi5_catalog.len();
    let sapi5_verified_local = sapi5_catalog
        .iter()
        .filter(|v| v.is_verified_local())
        .count();
    let sapi5_remote_only_blocked = sapi5_catalog
        .iter()
        .filter(|v| v.availability == Availability::RemoteOnly)
        .count();

    let pick = |lang: ConfigLanguage| {
        onecore_catalog
            .iter()
            .find(|v| v.is_verified_local() && v.supported_language() == Some(lang))
    };
    let en = pick(ConfigLanguage::English);
    let he = pick(ConfigLanguage::Hebrew);
    let ru = pick(ConfigLanguage::Russian);

    let mut planned_mixed_runs = 0usize;
    let mut exact_reconstruction = false;
    if let Some(en_v) = en {
        let settings: VoiceSettings = canonical_multilingual_settings(
            Provider::WindowsOneCore,
            ConfigMode::Auto,
            ConfigLanguage::English,
            Some(ConfigLanguage::English),
            Some(&en_v.opaque_id),
            he.map(|v| v.opaque_id.as_str()),
            ru.map(|v| v.opaque_id.as_str()),
            2,
            -1,
            1,
            80,
        );
        if let Ok(res) = resolve_with_safe_fallback(
            settings.multilingual.as_ref(),
            settings.voice.as_deref(),
            2,
            Provider::WindowsOneCore,
            &onecore_catalog,
            1,
            true,
        ) {
            let sample = "Order #42: Hello world! שלום עולם — Привет мир! A😀e\u{0301}";
            if let Ok(segs) = plan_windows_segments(sample, &res, 1, true) {
                planned_mixed_runs = segs.len();
                let recon: String = segs.iter().map(|s| s.text.as_str()).collect();
                exact_reconstruction = recon == sample && !segs.is_empty();
            }
        }
    }

    // Disappeared voice triggers explicit safe local fallback (never RemoteOnly).
    let disappeared_voice_safe_fallback = if let Some(en_v) = en {
        let cfg = canonical_multilingual_settings(
            Provider::WindowsOneCore,
            ConfigMode::Auto,
            ConfigLanguage::English,
            None,
            Some(&en_v.opaque_id),
            Some("HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Speech_OneCore\\Voices\\Tokens\\Disappeared_HE_9999"),
            Some("NaturalVoiceEnumerator\\Edge-ru-RU-SvetlanaNeural"),
            0,
            0,
            0,
            75,
        );
        resolve_with_safe_fallback(
            cfg.multilingual.as_ref(),
            cfg.voice.as_deref(),
            0,
            Provider::WindowsOneCore,
            &onecore_catalog,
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

    // Explicitly verify synthetic or real SAPI 5 Edge/Online voices are refused.
    let mut sapi_probe_catalog = sapi5_catalog.clone();
    let synthetic_remote_id =
        "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Speech\\Voices\\Tokens\\NaturalVoiceEnumerator\\Edge-en-US-AriaNeural";
    if !sapi_probe_catalog
        .iter()
        .any(|v| v.availability == Availability::RemoteOnly)
    {
        sapi_probe_catalog.push(OwnedCatalogVoice {
            provider: Provider::WindowsSapi5,
            opaque_id: synthetic_remote_id.to_owned(),
            display_name: "Microsoft Aria Online (Natural) - English (United States)".to_owned(),
            language_tag: Some("en-US".to_owned()),
            availability: classify_windows_sapi5_availability(
                synthetic_remote_id,
                "Microsoft Aria Online (Natural) - English (United States)",
            ),
            is_novelty: false,
        });
    }
    let remote_id = sapi_probe_catalog
        .iter()
        .find(|v| v.availability == Availability::RemoteOnly)
        .map(|v| v.opaque_id.as_str())
        .unwrap_or(synthetic_remote_id);
    let remote_cfg = canonical_multilingual_settings(
        Provider::WindowsSapi5,
        ConfigMode::Auto,
        ConfigLanguage::English,
        None,
        Some(remote_id),
        None,
        None,
        0,
        0,
        0,
        80,
    );
    let remote_voice_refused = resolve_with_safe_fallback(
        remote_cfg.multilingual.as_ref(),
        remote_cfg.voice.as_deref(),
        0,
        Provider::WindowsSapi5,
        &sapi_probe_catalog,
        3,
        false,
    )
    .is_ok_and(|res| {
        res.statuses.first() == Some(&VoiceStatus::RemoteOnly)
            && res
                .language_voices
                .first()
                .and_then(Option::as_ref)
                .is_none()
            && res.default_voice.is_none()
    });

    // Live WinRT OneCore & COM SAPI 5 rate/volume readback (zero audio!).
    let (onecore_rate_readback_ok, onecore_volume_readback_ok) =
        if let Ok(mut oc) = OneCoreEngine::new() {
            let r = oc.set_rate_verified(3).ok() == Some(1600);
            let v = oc.set_volume_verified(72).ok() == Some(72);
            (r, v)
        } else {
            (false, false)
        };

    let (sapi5_rate_readback_ok, sapi5_volume_readback_ok) = if let Ok(mut s5) = Sapi5Engine::new()
    {
        let r = s5.set_rate(3).is_ok() && s5.get_rate() == 3;
        let v = s5.set_volume(72).is_ok() && s5.get_volume() == 72;
        (r, v)
    } else {
        (false, false)
    };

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

    let passed = onecore_verified_local > 0
        && exact_reconstruction
        && disappeared_voice_safe_fallback
        && remote_voice_refused
        && onecore_rate_readback_ok
        && onecore_volume_readback_ok
        && sapi5_rate_readback_ok
        && sapi5_volume_readback_ok
        && protected_refused;

    WindowsCatalogQualificationReceipt {
        passed,
        onecore_total,
        onecore_verified_local,
        onecore_en,
        onecore_he,
        onecore_ru,
        sapi5_total,
        sapi5_verified_local,
        sapi5_remote_only_blocked,
        planned_mixed_runs,
        exact_reconstruction,
        disappeared_voice_safe_fallback,
        remote_voice_refused,
        onecore_rate_readback_ok,
        onecore_volume_readback_ok,
        sapi5_rate_readback_ok,
        sapi5_volume_readback_ok,
        protected_refused,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_catalog_qualification_rejects_remote_edge_and_verifies_local_readback() {
        let r = qualify_windows_multilingual_catalog();
        assert!(r.remote_voice_refused, "remote Edge voice must be refused");
        assert!(r.protected_refused, "protected input must be refused");
        if r.onecore_verified_local > 0 {
            assert!(r.exact_reconstruction, "receipt={r:?}");
            assert!(r.disappeared_voice_safe_fallback, "receipt={r:?}");
            assert!(r.onecore_rate_readback_ok, "receipt={r:?}");
            assert!(r.onecore_volume_readback_ok, "receipt={r:?}");
        }
        if r.sapi5_verified_local > 0 {
            assert!(r.sapi5_rate_readback_ok, "receipt={r:?}");
            assert!(r.sapi5_volume_readback_ok, "receipt={r:?}");
        }
    }
}
