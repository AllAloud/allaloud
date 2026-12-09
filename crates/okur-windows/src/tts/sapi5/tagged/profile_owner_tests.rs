//! Hosted metadata/idle-owner qualification only. The real private SAPI
//! stream is bound but NOT probed or authorized for playback. No tags or
//! native START/END receipts are fabricated.
use super::*;

fn err(error: TtsError) -> String {
    error.to_string()
}

#[test]
fn native_profile_owner_idle_controls_and_retirement() -> Result<(), String> {
    let _audio = crate::TEST_AUDIO_LOCK.lock().map_err(|_| "audio lock")?;
    let _mta = crate::com::Mta::enter().map_err(|_| "native MTA")?;
    let engine = profile::select_exact(None, 1, 73).map_err(err)?;
    let (factory, stream) = TaggedSapiFactory::prepare_selected(engine, false).map_err(err)?;
    let stream = stream.ok_or("private bound stream absent")?;
    let before = stream.position().map_err(err)?;
    // Do not claim this unprobed native stream as a live selected route.
    assert!(factory.make(Synthesizer::Sapi5).is_err());
    assert!(factory.health().is_err());
    let mut facade = TaggedEngine {
        selected: factory.selected.clone(),
    };
    assert_eq!((facade.get_rate(), facade.get_volume()), (1, 73));
    facade.set_rate(-4).map_err(err)?;
    facade.set_volume(39).map_err(err)?;
    {
        let selected = factory.voice().map_err(err)?;
        let voice = selected.as_ref().ok_or("original voice absent")?;
        let (mut rate, mut volume) = (0, 0);
        unsafe {
            voice
                .engine
                .voice
                .GetRate(&mut rate)
                .map_err(|_| "native rate")?;
            voice
                .engine
                .voice
                .GetVolume(&mut volume)
                .map_err(|_| "native volume")?;
        }
        assert_eq!((rate, volume), (-4, 39));
        assert!(!voice.route_proven && voice.operation.is_none());
        assert!(voice.configuration_valid && !voice.claimed);
    }
    assert_eq!((facade.get_rate(), facade.get_volume()), (-4, 39));
    assert!(facade.set_rate(11).is_err());
    assert!(facade.set_volume(101).is_err());
    assert_eq!((facade.get_rate(), facade.get_volume()), (-4, 39));
    assert_eq!(stream.position().map_err(err)?, before);
    assert!(factory.health().is_err());
    factory.finish().map_err(err)?;
    assert!(factory.voice().is_err());
    assert!(facade.set_rate(0).is_err());
    assert!(facade.set_volume(100).is_err());
    assert!(factory.make(Synthesizer::Sapi5).is_err());
    drop(facade);
    drop(factory);
    drop(stream);
    // Replacement is a different private owner after original disposal.
    let replacement = profile::select_exact(None, 2, 58).map_err(err)?;
    let (replacement, replacement_stream) =
        TaggedSapiFactory::prepare_selected(replacement, false).map_err(err)?;
    assert!(replacement.health().is_err());
    replacement.finish().map_err(err)?;
    drop(replacement);
    drop(replacement_stream);
    println!("SAPI tagged prepared owner: actual_idle_controls=true invalid_unchanged=true unprobed_refused=true original_retired=true replacement_separate=true no_speech=true");
    Ok(())
}

// A native write really occurs, but the test deliberately reports a
// verification failure afterwards. This is not a claim that SAPI
// spontaneously failed or that a playback stop was exercised.
#[test]
fn native_profile_owner_uncertain_write_is_sticky() -> Result<(), String> {
    let _audio = crate::TEST_AUDIO_LOCK.lock().map_err(|_| "audio lock")?;
    let _mta = crate::com::Mta::enter().map_err(|_| "native MTA")?;
    let engine = profile::select_exact(None, 0, 100).map_err(err)?;
    let (factory, stream) = TaggedSapiFactory::prepare_selected(engine, false).map_err(err)?;
    let mut facade = TaggedEngine {
        selected: factory.selected.clone(),
    };
    {
        let mut selected = factory.voice().map_err(err)?;
        let voice = selected.as_mut().ok_or("original voice absent")?;
        let mut native_write = false;
        let outcome = voice.configure_idle(|engine| {
            profile::set_rate_exact(engine, 3)?;
            native_write = true;
            Err(failure("controlled post-write verification failure"))
        });
        assert!(native_write && outcome.is_err() && !voice.configuration_valid);
        let mut observed = 0;
        unsafe { voice.engine.voice.GetRate(&mut observed) }.map_err(|_| "native rate")?;
        assert_eq!(observed, 3);
    }
    assert!(facade.set_rate(0).is_err());
    assert!(facade.set_volume(20).is_err());
    {
        let selected = factory.voice().map_err(err)?;
        let voice = selected.as_ref().ok_or("original voice absent")?;
        let (mut rate, mut volume) = (0, 0);
        unsafe {
            voice
                .engine
                .voice
                .GetRate(&mut rate)
                .map_err(|_| "native rate")?;
            voice
                .engine
                .voice
                .GetVolume(&mut volume)
                .map_err(|_| "native volume")?;
        }
        assert_eq!((rate, volume), (3, 100));
        assert!(voice.operation.is_none() && !voice.route_proven && !voice.configuration_valid);
    }
    assert!(factory.health().is_err());
    factory.finish().map_err(err)?;
    drop(facade);
    drop(factory);
    drop(stream);
    println!("SAPI tagged prepared owner: actual_write=true injected_verification_failure=true sticky_refusal=true no_retry=true disposed=true no_speech=true");
    Ok(())
}

// A real prepared private SAPI stream is present, but the original
// settings session has retired before the audible native invocation.
// Check the actual position and event inventory, not a modeled receipt.
#[test]
fn native_profile_owner_retired_probe_never_speaks() -> Result<(), String> {
    let _audio = crate::TEST_AUDIO_LOCK.lock().map_err(|_| "audio lock")?;
    let _mta = crate::com::Mta::enter().map_err(|_| "native MTA")?;
    let engine = profile::select_exact(None, 0, 100).map_err(err)?;
    let (factory, stream) = TaggedSapiFactory::prepare_selected(engine, false).map_err(err)?;
    let stream = stream.ok_or("private stream absent")?;
    let before = stream.position().map_err(err)?;
    {
        let selected = factory.voice().map_err(err)?;
        let voice = selected.as_ref().ok_or("original voice absent")?;
        let mut attempted = false;
        let result =
            ControlledStream::probe_while(&voice.engine, Some(&stream), &|| false, &mut attempted);
        assert!(result.is_err() && !attempted);
        assert_eq!(event_source_info(&voice.engine).map_err(err)?.ulCount, 0);
        assert!(!voice.route_proven && voice.operation.is_none());
    }
    assert_eq!(stream.position().map_err(err)?, before);
    assert!(factory.health().is_err());
    factory.finish().map_err(err)?;
    drop(factory);
    drop(stream);
    println!("SAPI selected settings pre-invocation refusal: actual_prepared_stream=true speak_attempted=false events=0 position_unchanged=true");
    Ok(())
}

#[test]
fn native_profile_owner_fresh_queue_requires_proven_valid_route() -> Result<(), String> {
    let _audio = crate::TEST_AUDIO_LOCK.lock().map_err(|_| "audio lock")?;
    let _mta = crate::com::Mta::enter().map_err(|_| "native MTA")?;
    let engine = profile::select_exact(None, 0, 100).map_err(err)?;
    let (factory, stream) = TaggedSapiFactory::prepare_selected(engine, false).map_err(err)?;
    let stream = stream.ok_or("private prepared stream absent")?;
    assert!(factory.enable_synthetic_transcript().is_err());
    assert!(factory.retire_synthetic_transcript().is_err());
    let before = stream.position().map_err(err)?;
    {
        let mut selected = factory.voice().map_err(err)?;
        let voice = selected.as_mut().ok_or("original voice absent")?;
        assert!(!voice.synthetic_transcript);
        assert!(!voice.route_proven);
        assert!(voice.fresh_queue_position().is_err());
        voice.configuration_valid = false;
        assert!(voice.fresh_queue_position().is_err());
        assert!(voice.operation.is_none());
        assert_eq!(event_source_info(&voice.engine).map_err(err)?.ulCount, 0);
    }
    assert_eq!(stream.position().map_err(err)?, before);
    assert!(factory.health().is_err());
    factory.finish().map_err(err)?;
    drop(factory);
    drop(stream);
    Ok(())
}
