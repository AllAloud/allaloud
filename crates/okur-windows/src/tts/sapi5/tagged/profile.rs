//! Native selected-profile preparation on the original initialized MTA.
//! Only an exact installed token (or the actual SAPI default) is permitted.
//! Shared by private qualification and explicit portable startup. No
//! synthesis, system setting change, voice installation or fallback here.
use super::{Sapi5Engine, TtsEngine, TtsError};

fn failure(message: impl std::fmt::Display) -> TtsError {
    TtsError::SynthesisFailed(message.to_string())
}
fn stage(operation: &str, error: impl std::fmt::Display) -> TtsError {
    failure(format!("{operation}: {error}"))
}

const MAX_TOKEN_BYTES: usize = 4096;

fn valid_token(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_TOKEN_BYTES && !id.contains('\0')
}

fn actual_token(engine: &Sapi5Engine) -> Result<String, TtsError> {
    let id = unsafe { engine.voice.GetVoice() }
        .and_then(|token| unsafe { token.GetId() })
        .map(super::owned)
        .map_err(|error| stage("read actual selected SAPI token", error))?;
    if !valid_token(&id) {
        return Err(failure("actual selected SAPI token unavailable"));
    }
    Ok(id)
}

pub(super) fn set_rate_exact(engine: &mut Sapi5Engine, rate: i32) -> Result<(), TtsError> {
    if !(-10..=10).contains(&rate) {
        return Err(failure("unsupported exact SAPI rate"));
    }
    engine.set_rate(rate)?;
    let mut observed = 0;
    // SAFETY: this private voice remains on its original initialized MTA.
    unsafe { engine.voice.GetRate(&mut observed) }
        .map_err(|error| stage("read actual SAPI rate", error))?;
    if observed != rate {
        return Err(failure("actual SAPI rate mismatch"));
    }
    Ok(())
}

pub(super) fn set_volume_exact(engine: &mut Sapi5Engine, volume: u16) -> Result<(), TtsError> {
    if volume > 100 {
        return Err(failure("unsupported exact SAPI volume"));
    }
    engine.set_volume(volume)?;
    let mut observed = 0;
    // SAFETY: this private voice remains on its original initialized MTA.
    unsafe { engine.voice.GetVolume(&mut observed) }
        .map_err(|error| stage("read actual SAPI volume", error))?;
    if observed != volume {
        return Err(failure("actual SAPI volume mismatch"));
    }
    Ok(())
}

// The compatibility catalog deliberately returns a partial list on
// enumeration errors. It is not an exact-selection proof. Retain only
// the one matching native token and require witnessed enumeration end.
fn visit_installed_tokens(
    mut visit: impl FnMut(String, windows::Win32::Media::Speech::ISpObjectToken) -> Result<(), TtsError>,
) -> Result<(), TtsError> {
    use windows::{
        core::PCWSTR,
        Win32::{
            Media::Speech::{
                ISpObjectToken, ISpObjectTokenCategory, SpObjectTokenCategory, SPCAT_VOICES,
            },
            System::Com::{CoCreateInstance, CLSCTX_ALL},
        },
    };
    let category: ISpObjectTokenCategory =
        unsafe { CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_ALL) }
            .map_err(|error| stage("exact SAPI voice category", error))?;
    unsafe { category.SetId(SPCAT_VOICES, false) }
        .map_err(|error| stage("exact SAPI voice category selection", error))?;
    let tokens = unsafe { category.EnumTokens(PCWSTR::null(), PCWSTR::null()) }
        .map_err(|error| stage("exact installed SAPI token enumeration", error))?;
    for index in 0..=4096 {
        let mut slot: [Option<ISpObjectToken>; 1] = [None];
        let mut fetched = 0;
        unsafe { tokens.Next(1, slot.as_mut_ptr(), Some(&mut fetched)) }
            .map_err(|error| stage("exact installed SAPI token next", error))?;
        match (fetched, slot[0].take()) {
            (0, None) => return Ok(()),
            (1, Some(token)) if index < 4096 => {
                let id = unsafe { token.GetId() }
                    .map(super::owned)
                    .map_err(|error| stage("exact installed SAPI token identity", error))?;
                if !valid_token(&id) {
                    return Err(failure("invalid installed SAPI token identity"));
                }
                visit(id, token)?;
            }
            _ => {
                return Err(failure(
                    "incomplete or excessive installed SAPI token enumeration",
                ))
            }
        }
    }
    Err(failure("installed SAPI token enumeration not exhausted"))
}

fn exact_installed_token(
    requested: &str,
) -> Result<windows::Win32::Media::Speech::ISpObjectToken, TtsError> {
    let mut matched = None;
    visit_installed_tokens(|id, token| {
        if id == requested {
            if matched.is_some() {
                return Err(failure("exact installed SAPI token ambiguous"));
            }
            matched = Some(token);
        }
        Ok(())
    })?;
    matched.ok_or_else(|| failure("exact installed SAPI token absent"))
}

/// Complete native catalog, not the compatibility list that can be partial.
/// Names are presentation metadata, never a selection key.
#[cfg(feature = "native-preview-qualification")]
pub(super) fn installed_catalog() -> Result<Vec<okur_core::speech::InstalledVoice>, TtsError> {
    let mut catalog: Vec<okur_core::speech::InstalledVoice> = Vec::new();
    let mut bytes = 0usize;
    visit_installed_tokens(|id, token| {
        let name = unsafe { token.GetStringValue(windows::core::PCWSTR::null()) }
            .map(super::owned)
            .map_err(|error| stage("read installed SAPI display name", error))?;
        if name.is_empty()
            || name.len() > MAX_TOKEN_BYTES
            || name.contains('\0')
            || catalog.iter().any(|voice| voice.id == id)
        {
            return Err(failure(
                "invalid or duplicate installed SAPI catalog identity",
            ));
        }
        bytes = bytes
            .checked_add(id.len())
            .and_then(|n| n.checked_add(name.len()))
            .filter(|n| *n <= 256 * 1024)
            .ok_or_else(|| failure("installed SAPI catalog exceeds metadata limit"))?;
        catalog.push(okur_core::speech::InstalledVoice { id, name });
        Ok(())
    })?;
    if catalog.is_empty() {
        return Err(failure("installed SAPI catalog unavailable"));
    }
    Ok(catalog)
}

/// Verify actual properties again after binding/probing. None is justified
/// by the original newly constructed voice's independently sampled default,
/// never by absent readback or the requested ID alone.
pub(super) fn observed(
    engine: &Sapi5Engine,
    requested: &okur_core::settings::selected_profile::SelectedProfile,
) -> Result<okur_core::settings::selected_profile::SelectedProfile, TtsError> {
    use okur_core::settings::selected_profile::SelectedProfile;
    let actual = actual_token(engine)?;
    let voice_id = match requested.voice_id.as_deref() {
        Some(id) if actual == id => Some(actual),
        None if engine.default_voice().as_deref() == Some(actual.as_str()) => None,
        _ => return Err(failure("actual bound SAPI token differed")),
    };
    let (mut rate, mut volume) = (0, 0);
    unsafe {
        engine
            .voice
            .GetRate(&mut rate)
            .map_err(|error| stage("actual bound SAPI rate", error))?;
        engine
            .voice
            .GetVolume(&mut volume)
            .map_err(|error| stage("actual bound SAPI volume", error))?;
    }
    let observed = SelectedProfile {
        voice_id,
        rate,
        volume,
    };
    if &observed != requested {
        return Err(failure("actual bound SAPI configuration differed"));
    }
    Ok(observed)
}

pub(super) fn reconfigure_exact(
    engine: &mut Sapi5Engine,
    settings: &okur_core::settings::VoiceSettings,
) -> Result<(), TtsError> {
    use okur_core::settings::selected_profile::SelectedProfile;
    if !(-10..=10).contains(&settings.rate)
        || settings.volume > 100
        || settings.voice.as_deref().is_some_and(|id| !valid_token(id))
    {
        return Err(failure("unsupported exact SAPI profile"));
    }
    let id = settings
        .voice
        .clone()
        .or_else(|| engine.default_voice())
        .ok_or_else(|| failure("original default SAPI token unavailable"))?;
    let current = actual_token(engine)?;
    let token = if current != id {
        Some(exact_installed_token(&id)?)
    } else {
        None
    };
    // All of this runs on the original speech worker, never the hook.
    // An unnecessary empty asynchronous Speak/PURGE on a genuinely idle
    // native voice can open an audio device even though no speech is queued.
    // Only omit it on a successful original native completion observation.
    use windows::Win32::Media::Speech::{SPRS_DONE, SPVOICESTATUS};
    let mut status = SPVOICESTATUS::default();
    unsafe { engine.voice.GetStatus(&mut status, std::ptr::null_mut()) }
        .map_err(|error| stage("original SAPI profile transition status", error))?;
    status
        .hrLastResult
        .ok()
        .map_err(|error| stage("original SAPI profile transition result", error))?;
    if status.dwRunningState != SPRS_DONE.0 as u32
        || status.ulCurrentStream != status.ulLastStreamQueued
    {
        // Earlier utterances must actually retire before the change.
        engine.stop()?;
        engine.wait_until_done(750)?;
    }
    if let Some(token) = token {
        unsafe { engine.voice.SetVoice(&token) }
            .map_err(|error| stage("select exact SAPI profile token", error))?;
    }
    set_rate_exact(engine, settings.rate)?;
    set_volume_exact(engine, settings.volume)?;
    observed(
        engine,
        &SelectedProfile {
            voice_id: settings.voice.clone(),
            rate: settings.rate,
            volume: settings.volume,
        },
    )?;
    Ok(())
}

pub(super) fn select_exact(
    requested: Option<&str>,
    rate: i32,
    volume: u16,
) -> Result<Sapi5Engine, TtsError> {
    // Reject malformed requests before constructing or changing a voice.
    if !(-10..=10).contains(&rate) || volume > 100 || requested.is_some_and(|id| !valid_token(id)) {
        return Err(failure("unsupported exact SAPI profile"));
    }
    let mut engine = Sapi5Engine::new_on_initialized_mta()?;
    let original_default = actual_token(&engine)?;
    let id = requested.unwrap_or(&original_default);
    let token = exact_installed_token(id)?;
    if requested.is_some() {
        // SAFETY: exact unique token from this original native enumeration.
        // Do not resolve a display name, change global defaults or retry.
        unsafe { engine.voice.SetVoice(&token) }
            .map_err(|error| stage("select exact installed SAPI profile token", error))?;
    }
    if actual_token(&engine)? != id {
        return Err(failure("actual SAPI profile token mismatch"));
    }
    set_rate_exact(&mut engine, rate)?;
    set_volume_exact(&mut engine, volume)?;
    // A voice may alter properties when selected; verify all three after
    // configuration as well as each individual call.
    let mut observed_rate = 0;
    let mut observed_volume = 0;
    unsafe {
        engine
            .voice
            .GetRate(&mut observed_rate)
            .map_err(|error| stage("verify actual profile rate", error))?;
        engine
            .voice
            .GetVolume(&mut observed_volume)
            .map_err(|error| stage("verify actual profile volume", error))?;
    }
    if actual_token(&engine)? != id || observed_rate != rate || observed_volume != volume {
        return Err(failure("actual SAPI profile configuration mismatch"));
    }
    Ok(engine)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err(error: TtsError) -> String {
        error.to_string()
    }

    fn independently_check(
        engine: &Sapi5Engine,
        expected: &str,
        rate: i32,
        volume: u16,
    ) -> Result<(), String> {
        // Independent native readbacks, not the cached TtsEngine getters.
        let token = unsafe { engine.voice.GetVoice() }
            .and_then(|token| unsafe { token.GetId() })
            .map(super::super::owned)
            .map_err(|_| "native token readback failed")?;
        assert!(token == expected, "exact native token differed");
        let (mut actual_rate, mut actual_volume) = (0, 0);
        unsafe {
            engine
                .voice
                .GetRate(&mut actual_rate)
                .map_err(|_| "native rate readback failed")?;
            engine
                .voice
                .GetVolume(&mut actual_volume)
                .map_err(|_| "native volume readback failed")?;
        }
        assert_eq!((actual_rate, actual_volume), (rate, volume));
        assert_eq!((engine.get_rate(), engine.get_volume()), (rate, volume));
        Ok(())
    }

    #[test]
    fn native_exact_profile_default_and_explicit_token() -> Result<(), String> {
        let _audio = crate::TEST_AUDIO_LOCK
            .lock()
            .map_err(|_| "audio fixture lock")?;
        let _mta = crate::com::Mta::enter().map_err(|_| "native MTA unavailable")?;
        let baseline = Sapi5Engine::new_on_initialized_mta().map_err(err)?;
        let default = actual_token(&baseline).map_err(err)?;
        let catalog = super::super::voice_tokens();
        assert!(!catalog.is_empty());
        let other = catalog
            .iter()
            .find(|(id, _, _)| valid_token(id) && id != &default);
        let explicit = other.map(|(id, _, _)| id.as_str()).unwrap_or(&default);
        let private_default = select_exact(None, -3, 42).map_err(err)?;
        independently_check(&private_default, &default, -3, 42)?;
        drop(private_default);
        let private_explicit = select_exact(Some(explicit), 4, 67).map_err(err)?;
        independently_check(&private_explicit, explicit, 4, 67)?;
        drop(private_explicit);
        // Selecting a private COM voice must not change the global default.
        let fresh = Sapi5Engine::new_on_initialized_mta().map_err(err)?;
        assert!(actual_token(&fresh).map_err(err)? == default);
        println!("SAPI native exact profile: default=true explicit=true distinct_installed={} native_rate_volume=true default_unchanged=true no_speech=true", other.is_some());
        Ok(())
    }

    #[test]
    fn native_exact_profile_rejects_missing_alias_and_invalid_bounds() -> Result<(), String> {
        let _audio = crate::TEST_AUDIO_LOCK
            .lock()
            .map_err(|_| "audio fixture lock")?;
        let _mta = crate::com::Mta::enter().map_err(|_| "native MTA unavailable")?;
        let catalog = super::super::voice_tokens();
        assert!(!catalog.is_empty());
        let missing = "AllAloud-private-nonexistent-SAPI-token";
        assert!(!catalog.iter().any(|(id, _, _)| id == missing));
        assert!(select_exact(Some(missing), 0, 100).is_err());
        let alias = catalog
            .iter()
            .find(|(_, name, _)| valid_token(name) && !catalog.iter().any(|(id, _, _)| id == name));
        if let Some((_, name, _)) = alias {
            assert!(select_exact(Some(name), 0, 100).is_err());
        }
        for (id, rate, volume) in [
            (Some(""), 0, 100),
            (Some("a\0b"), 0, 100),
            (None, -11, 100),
            (None, 11, 100),
            (None, 0, 101),
        ] {
            assert!(select_exact(id, rate, volume).is_err());
        }
        println!("SAPI native exact profile refusal: missing=true display_alias_tested={} malformed=true bounds=true no_fallback=true no_speech=true", alias.is_some());
        Ok(())
    }

    #[test]
    fn native_portable_original_profile_transition_rejects_alias_and_reads_back_properties(
    ) -> Result<(), String> {
        use okur_core::settings::{Synthesizer, VoiceSettings};
        let _audio = crate::TEST_AUDIO_LOCK
            .lock()
            .map_err(|_| "audio fixture lock")?;
        let _mta = crate::com::Mta::enter().map_err(|_| "native MTA unavailable")?;
        let mut engine = select_exact(None, 0, 100).map_err(err)?;
        let original = actual_token(&engine).map_err(err)?;
        let settings = VoiceSettings {
            synthesizer: Synthesizer::Sapi5,
            voice: Some(original.clone()),
            rate: 2,
            volume: 73,
            ..Default::default()
        };
        let missing = VoiceSettings {
            voice: Some("AllAloud-private-nonexistent-SAPI-token".into()),
            ..settings.clone()
        };
        assert!(reconfigure_exact(&mut engine, &missing).is_err());
        let catalog = super::super::voice_tokens();
        if let Some((_, name, _)) = catalog
            .iter()
            .find(|(_, name, _)| valid_token(name) && !catalog.iter().any(|(id, _, _)| id == name))
        {
            let alias = VoiceSettings {
                voice: Some(name.clone()),
                ..settings.clone()
            };
            assert!(reconfigure_exact(&mut engine, &alias).is_err());
        }
        independently_check(&engine, &original, 0, 100)?;
        reconfigure_exact(&mut engine, &settings).map_err(err)?;
        independently_check(&engine, &original, 2, 73)?;
        let reset = VoiceSettings {
            voice: None,
            rate: -1,
            volume: 86,
            ..settings
        };
        reconfigure_exact(&mut engine, &reset).map_err(err)?;
        independently_check(&engine, &original, -1, 86)?;
        Ok(())
    }

    #[test]
    fn native_exact_profile_rate_volume_changes_are_verified() -> Result<(), String> {
        let _audio = crate::TEST_AUDIO_LOCK
            .lock()
            .map_err(|_| "audio fixture lock")?;
        let _mta = crate::com::Mta::enter().map_err(|_| "native MTA unavailable")?;
        let mut engine = select_exact(None, 0, 100).map_err(err)?;
        let token = actual_token(&engine).map_err(err)?;
        for (rate, volume) in [(-10, 0), (10, 100), (2, 55)] {
            set_rate_exact(&mut engine, rate).map_err(err)?;
            set_volume_exact(&mut engine, volume).map_err(err)?;
            independently_check(&engine, &token, rate, volume)?;
        }
        assert!(set_rate_exact(&mut engine, 11).is_err());
        assert!(set_volume_exact(&mut engine, 101).is_err());
        independently_check(&engine, &token, 2, 55)?;
        println!("SAPI native exact profile controls: actual_readback=true invalid_unchanged=true no_speech=true");
        Ok(())
    }
}
