//! Explicit synthetic fixture tool, never starts or enables a reader.
#[cfg(target_os = "macos")]
fn run() -> i32 {
    use allaloud_macos::native::{preflight, read_fixture_text, FixtureError};
    let mut args = std::env::args().skip(1);
    let command = args.next();
    match command.as_deref() {
        Some("--preflight") if args.next().is_none() => {
            let state = preflight();
            println!(
                "{{\"event\":\"preflight\",\"accessibility\":{},\"input_monitoring\":{},\"secure_input\":{}}}",
                state.accessibility, state.input_monitoring, state.secure_input
            );
            if state.accessibility && !state.secure_input {
                0
            } else {
                77
            }
        }
        Some("--speech-smoke") if args.next().is_none() => {
            let (speech, status) = allaloud_macos::speech_probe::synthetic_speech();
            let passed = status == 0 && speech.passed();
            println!(
                "{{\"event\":\"speech_smoke\",\"passed\":{passed},\"observations\":{},\"first_onset_ms\":{},\"recovery_onset_ms\":{},\"audible_verified\":false}}",
                speech.observations, speech.first_onset_ms, speech.recovery_onset_ms
            );
            if passed {
                0
            } else {
                1
            }
        }
        Some("--fixture-speak") => {
            let Some(pid) = args
                .next()
                .and_then(|arg| arg.parse::<i32>().ok())
                .filter(|pid| *pid > 0)
            else {
                return 2;
            };
            if args.next().is_some() {
                return 2;
            }
            let sample = match allaloud_macos::native::read_fixture_sample(pid) {
                Ok(sample) => sample,
                Err(error) => {
                    println!("{{\"event\":\"fixture_speak\",\"admission\":\"{error:?}\"}}");
                    return if error == FixtureError::PermissionDenied {
                        77
                    } else {
                        1
                    };
                }
            };
            let plan = match allaloud_macos::fixture_plan::plan_for_fixture(
                sample.text,
                sample.title_verified,
            ) {
                Ok(plan) => plan,
                Err(error) => {
                    println!("{{\"event\":\"fixture_speak\",\"engine_plan\":\"{error:?}\"}}");
                    return 1;
                }
            };
            let (receipt, status) = allaloud_macos::speech_probe::speak_fixture_plan(&plan);
            let passed = status == 0 && receipt.passed();
            println!(
                "{{\"event\":\"fixture_speak\",\"passed\":{passed},\"engine_plan\":true,\"started\":{},\"finished\":{},\"native_idle\":{},\"max_callback_onset_ms\":{},\"audible_verified\":false}}",
                receipt.started, receipt.finished, receipt.native_idle, receipt.max_callback_onset_ms
            );
            if passed {
                0
            } else {
                1
            }
        }
        Some("--fixture-text" | "--fixture-protected" | "--fixture-background") => {
            let Some(pid) = args
                .next()
                .and_then(|arg| arg.parse::<i32>().ok())
                .filter(|pid| *pid > 0)
            else {
                return 2;
            };
            let text_probe = command.as_deref() == Some("--fixture-text");
            let caret = match args.next() {
                None => 6,
                Some(raw) if text_probe => match raw.parse::<usize>() {
                    Ok(offset) => offset,
                    Err(_) => return 2,
                },
                Some(_) => return 2,
            };
            if args.next().is_some() {
                return 2;
            }
            match read_fixture_text(pid) {
                Ok(sample) => {
                    // No raw UI contents leave the process even for the synthetic target.
                    let matched = text_probe && sample.text == "Alpha beta.\nA😀e\u{0301} אב";
                    let matched_caret = sample.caret == caret && sample.selection.is_none();
                    println!("{{\"event\":\"fixture_text\",\"expected_text\":{matched},\"expected_caret\":{matched_caret}}}");
                    if matched && matched_caret {
                        0
                    } else {
                        1
                    }
                }
                Err(error) => {
                    let expected = match command.as_deref() {
                        Some("--fixture-protected") => error == FixtureError::Protected,
                        Some("--fixture-background") => error == FixtureError::WrongTarget,
                        _ => false,
                    };
                    println!("{{\"event\":\"fixture_text\",\"status\":\"{error:?}\",\"expected_rejection\":{expected}}}");
                    if expected {
                        0
                    } else if error == FixtureError::PermissionDenied {
                        77
                    } else {
                        1
                    }
                }
            }
        }
        Some("--qualify-owned-fixture") => {
            let Some(pid_a) = args
                .next()
                .and_then(|v| v.parse::<i32>().ok())
                .filter(|p| *p > 0)
            else {
                return 2;
            };
            let Some(pid_b) = args
                .next()
                .and_then(|v| v.parse::<i32>().ok())
                .filter(|p| *p > 0)
            else {
                return 2;
            };
            if args.next().is_some() {
                return 2;
            }
            use allaloud_core::settings::multilingual::{
                Language as ConfigLanguage, Mode as ConfigMode, Provider,
            };
            use allaloud_macos::reader_native::{
                app_launch_epoch_ms, scoped_read, AxNotification, TapAuthority,
            };
            use allaloud_macos::runtime_adapter::{
                MacAvSpeechMode, MacAvSpeechSink, MacForegroundDiscovery, MacInputSafety,
                MacPerAppSubscriptions,
            };
            use allaloud_runtime::lifecycle::{
                AppIdentity, DailyLifecyclePolicy, EventDisposition, InputSafetyPort,
                SessionOwnerRegistry,
            };
            use allaloud_runtime::native_reader::NativeReaderRuntime;
            use allaloud_runtime::speech::multilingual::{
                canonical_multilingual_settings, Admission, NativeSpeechSink,
            };
            use allaloud_runtime::SessionGate;
            use std::sync::{mpsc, Arc};

            let (Some(epoch_a), Some(epoch_b)) =
                (app_launch_epoch_ms(pid_a), app_launch_epoch_ms(pid_b))
            else {
                println!(
                    "{{\"event\":\"macos_owned_fixture_lab\",\"passed\":false,\"reason\":\"missing-pid\"}}"
                );
                return 1;
            };
            let app_a = AppIdentity {
                pid: u32::try_from(pid_a).unwrap_or(0),
                launch_epoch_ms: epoch_a,
                app_id: "mac-beta-fixture-a".into(),
            };
            let app_b = AppIdentity {
                pid: u32::try_from(pid_b).unwrap_or(0),
                launch_epoch_ms: epoch_b,
                app_id: "mac-beta-fixture-b".into(),
            };

            let Ok(sink) = MacAvSpeechSink::new(MacAvSpeechMode::IsolatedAudioCapture) else {
                println!(
                    "{{\"event\":\"macos_owned_fixture_lab\",\"passed\":false,\"reason\":\"avspeech-init-failed\"}}"
                );
                return 1;
            };
            let catalog = sink.catalog();
            let pick = |lang: ConfigLanguage| {
                catalog
                    .iter()
                    .find(|v| {
                        v.is_verified_local()
                            && !v.is_novelty
                            && v.supported_language() == Some(lang)
                    })
                    .map(|v| v.opaque_id.clone())
            };
            let (Some(en_id), Some(he_id), Some(ru_id)) = (
                pick(ConfigLanguage::English),
                pick(ConfigLanguage::Hebrew),
                pick(ConfigLanguage::Russian),
            ) else {
                println!(
                    "{{\"event\":\"macos_owned_fixture_lab\",\"passed\":false,\"reason\":\"missing-local-voices\"}}"
                );
                return 1;
            };

            let settings = canonical_multilingual_settings(
                Provider::MacAvSpeech,
                ConfigMode::Auto,
                ConfigLanguage::English,
                Some(ConfigLanguage::English),
                Some(&en_id),
                Some(&he_id),
                Some(&ru_id),
                2,
                -1,
                1,
                80,
            );
            let mut discovery = MacForegroundDiscovery::scoped_to_fixtures(vec![pid_a, pid_b]);
            discovery.set_owned_fixture_target(Some(app_a.clone()));
            let (ax_tx, _ax_rx) = mpsc::sync_channel::<AxNotification>(64);
            let reg = SessionOwnerRegistry::new();
            let gate = SessionGate::new(888);
            let authority = Arc::new(TapAuthority::new());
            let policy = DailyLifecyclePolicy {
                opt_in_enabled: true,
                ..DailyLifecyclePolicy::default()
            };
            let Ok((mut rt, _)) = NativeReaderRuntime::new(
                policy,
                Arc::clone(&reg),
                gate,
                discovery,
                MacPerAppSubscriptions::new(ax_tx),
                MacInputSafety::new(authority),
                sink,
                settings,
            ) else {
                return 1;
            };
            if rt.start().is_err() {
                println!(
                    "{{\"event\":\"macos_owned_fixture_lab\",\"passed\":false,\"reason\":\"start-failed\"}}"
                );
                return 1;
            }
            let Some(att_a1) = rt.active_attachment().cloned() else {
                return 1;
            };
            let observer_a_attached = rt.lifecycle_mut().subscriptions_mut().active_count() == 1;
            // Before a verified non-protected focus snapshot arrives, input safety MUST stay fail-open.
            let fail_open_before_focus = rt.lifecycle().input_safety().is_fail_open();

            // Real scoped AX read of owned App A (non-focus-stealing background read, zero audio/tap).
            let mut ax_a_ok = false;
            let mut admitted_on_verified_focus = false;
            let mut spoke_en_he_ru = false;
            let mut total_pcm_bytes = 0u64;
            let mut real_synth_samples = 0usize;
            if let Ok(snap_a) = scoped_read(pid_a, epoch_a, false) {
                let focus_a = snap_a.to_focus_event(1);
                let disp = rt.handle_native_focus(
                    &app_a,
                    att_a1.app_epoch,
                    att_a1.subscription_id,
                    snap_a.element_hash,
                    1,
                    100,
                    if snap_a.is_protected {
                        Admission::Protected
                    } else {
                        Admission::Ordinary
                    },
                    focus_a,
                );
                ax_a_ok = disp == EventDisposition::ProcessedSpoken;
                admitted_on_verified_focus = !rt.lifecycle().input_safety().is_fail_open();
                // Drain real callbacks from the first focus announcement.
                while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                    let _ = rt.on_speech_callback(cb);
                }
                // Now synthesize mixed EN/HE/RU text from real AX snapshot through real AVSpeechSynthesizer to memory!
                if let Some(ref tc) = snap_a.text {
                    let _ = rt.speech_mut().enqueue(
                        allaloud_runtime::speech::multilingual::SpeechKind::Document,
                        Admission::Ordinary,
                        &tc.text,
                        &[],
                        &[],
                        None,
                        true,
                    );
                    for _ in 0..32 {
                        let Some(cb) = rt.speech_mut().sink_mut().pop_callback() else {
                            break;
                        };
                        let _ = rt.on_speech_callback(cb);
                    }
                    let recs = &rt.speech().sink().recorded;
                    spoke_en_he_ru = recs.iter().any(|r| r.voice_id == en_id)
                        && recs.iter().any(|r| r.voice_id == he_id)
                        && recs.iter().any(|r| r.voice_id == ru_id);
                    real_synth_samples = rt.speech().sink().samples.len();
                    total_pcm_bytes = rt.speech().sink().samples.iter().map(|s| s.pcm_bytes).sum();
                }
            }

            // Switch A -> B: real AXObserver teardown on A, fresh AXObserver on B,
            // stale focus authority revoked to fail-open, and stale A1 rejected!
            rt.lifecycle_mut()
                .discovery_mut()
                .set_owned_fixture_target(Some(app_b.clone()));
            rt.poll_environment();
            let Some(att_b) = rt.active_attachment().cloned() else {
                return 1;
            };
            let switched_to_b = att_b.app_epoch != att_a1.app_epoch
                && rt.lifecycle_mut().subscriptions_mut().active_count() == 1
                && rt.lifecycle().input_safety().is_fail_open();
            let stale_a_rejected = rt.handle_native_focus(
                &app_a,
                att_a1.app_epoch,
                att_a1.subscription_id,
                99,
                1,
                200,
                Admission::Ordinary,
                allaloud_core::event::FocusEvent::new(allaloud_core::aom::Role::Button),
            ) == EventDisposition::DroppedStaleEpoch;
            let ax_b_ok = scoped_read(pid_b, epoch_b, false).is_ok();

            // Protected control check on App B with secret canary suspends fail-open.
            const MAC_CANARY: &str = "ALLALOUD_MAC_SECRET_CANARY_9941";
            let mut pw_ev = allaloud_core::event::FocusEvent::new(allaloud_core::aom::Role::Edit);
            pw_ev.password = true;
            pw_ev.content_denied = true;
            pw_ev.name = Some(MAC_CANARY.into());
            pw_ev.value = Some(MAC_CANARY.into());
            let protected_refused = rt.handle_native_focus(
                &app_b,
                att_b.app_epoch,
                att_b.subscription_id,
                100,
                1,
                250,
                Admission::Protected,
                pw_ev,
            ) == EventDisposition::DroppedProtected
                && rt.lifecycle().input_safety().is_fail_open();

            // Exercise real CoreAudio device-change recovery + suspend/resume lifecycle.
            let dev_epoch_before = rt.speech().sink().device_epoch();
            let device_change_recovered = rt.on_audio_device_change().is_ok()
                && rt.speech().sink().device_epoch() > dev_epoch_before;
            let suspend_resume_ok = rt.suspend_speech().is_ok()
                && rt.resume_speech().is_ok()
                && rt.recover_speech().is_ok();
            let secret_canary_leaked = rt
                .speech()
                .sink()
                .recorded
                .iter()
                .any(|r| r.text.contains(MAC_CANARY));

            // Collect separated 5-stage native AVSpeech telemetry before teardown.
            let samples = &rt.speech().sink().samples;
            let mut sub_us: Vec<u64> = samples.iter().map(|s| s.submit_us).collect();
            let mut fpcm_us: Vec<u64> = samples.iter().map(|s| s.first_pcm_us).collect();
            let mut fout_us: Vec<u64> = samples.iter().map(|s| s.first_output_buffer_us).collect();
            let mut syn_us: Vec<u64> = samples.iter().map(|s| s.synth_us).collect();
            let non_silent_frames_total: u64 = samples.iter().map(|s| s.non_silent_frames).sum();
            let rms_energy_milli_max: u32 = samples
                .iter()
                .map(|s| s.rms_energy_milli)
                .max()
                .unwrap_or(0);
            let chunks_delivered_total: u32 = samples.iter().map(|s| s.chunks_delivered).sum();
            let cancel_acks = rt.speech().sink().cancel_ack_samples_us.clone();
            sub_us.sort_unstable();
            fpcm_us.sort_unstable();
            fout_us.sort_unstable();
            syn_us.sort_unstable();
            let pct = |v: &[u64], p: usize| -> u64 {
                if v.is_empty() {
                    return 0;
                }
                let idx = (v.len().saturating_mul(p)).saturating_sub(1) / 100;
                v.get(idx).copied().unwrap_or(0)
            };
            let submit_p50_us = pct(&sub_us, 50);
            let submit_p95_us = pct(&sub_us, 95);
            let first_pcm_p50_us = pct(&fpcm_us, 50);
            let first_pcm_p95_us = pct(&fpcm_us, 95);
            let first_output_buffer_p50_us = pct(&fout_us, 50);
            let first_output_buffer_p95_us = pct(&fout_us, 95);
            let synth_p50_us = pct(&syn_us, 50);
            let synth_p95_us = pct(&syn_us, 95);
            let cancel_ack_max_us = cancel_acks.iter().copied().max().unwrap_or(0);

            // Clean normal stop retires all AXObservers and releases owner lease.
            let stopped_cleanly = rt.stop_normal().is_ok()
                && rt.lifecycle_mut().subscriptions_mut().active_count() == 0
                && !reg.is_owned();

            let passed = observer_a_attached
                && fail_open_before_focus
                && ax_a_ok
                && admitted_on_verified_focus
                && spoke_en_he_ru
                && real_synth_samples >= 3
                && total_pcm_bytes > 0
                && non_silent_frames_total > 0
                && rms_energy_milli_max > 0
                && switched_to_b
                && stale_a_rejected
                && ax_b_ok
                && protected_refused
                && device_change_recovered
                && suspend_resume_ok
                && !secret_canary_leaked
                && stopped_cleanly;
            println!(
                "{{\"event\":\"macos_owned_fixture_lab\",\"passed\":{passed},\"observer_a_attached\":{observer_a_attached},\"fail_open_before_focus\":{fail_open_before_focus},\"ax_a_ok\":{ax_a_ok},\"admitted_on_verified_focus\":{admitted_on_verified_focus},\"spoke_en_he_ru\":{spoke_en_he_ru},\"real_avspeech_capture_buffers\":{real_synth_samples},\"total_pcm_bytes\":{total_pcm_bytes},\"non_silent_frames_total\":{non_silent_frames_total},\"rms_energy_milli_max\":{rms_energy_milli_max},\"chunks_delivered_total\":{chunks_delivered_total},\"submit_p50_us\":{submit_p50_us},\"submit_p95_us\":{submit_p95_us},\"first_pcm_p50_us\":{first_pcm_p50_us},\"first_pcm_p95_us\":{first_pcm_p95_us},\"first_output_buffer_p50_us\":{first_output_buffer_p50_us},\"first_output_buffer_p95_us\":{first_output_buffer_p95_us},\"synth_p50_us\":{synth_p50_us},\"synth_p95_us\":{synth_p95_us},\"cancel_ack_max_us\":{cancel_ack_max_us},\"device_change_recovered\":{device_change_recovered},\"suspend_resume_ok\":{suspend_resume_ok},\"secret_canary_leaked\":{secret_canary_leaked},\"switched_to_b\":{switched_to_b},\"stale_a_rejected\":{stale_a_rejected},\"ax_b_ok\":{ax_b_ok},\"protected_refused\":{protected_refused},\"stopped_cleanly\":{stopped_cleanly},\"audible_verified\":false}}"
            );
            if passed {
                0
            } else {
                1
            }
        }
        Some("--qualify-multilingual-catalog") if args.next().is_none() => {
            let r = allaloud_macos::catalog::qualify_native_multilingual_catalog();
            println!(
                "{{\"event\":\"qualify_multilingual_catalog\",\"passed\":{},\"total_voices\":{},\"verified_local_voices\":{},\"en_local\":{},\"he_local\":{},\"ru_local\":{},\"planned_mixed_runs\":{},\"exact_reconstruction\":{},\"disappeared_voice_safe_fallback\":{},\"nonexistent_voice_refused\":{},\"protected_refused\":{},\"audible_verified\":false}}",
                r.passed,
                r.total_voices,
                r.verified_local_voices,
                r.en_local,
                r.he_local,
                r.ru_local,
                r.planned_mixed_runs,
                r.exact_reconstruction,
                r.disappeared_voice_safe_fallback,
                r.nonexistent_voice_refused,
                r.protected_refused
            );
            if r.passed {
                0
            } else {
                1
            }
        }
        Some("--list-voices") => {
            let catalog_json = match args.next().as_deref() {
                None => false,
                Some("--catalog-json") if args.next().is_none() => true,
                _ => return 2,
            };
            let voices = allaloud_macos::reader_native::list_voices();
            let en = voices
                .iter()
                .filter(|v| v.language.starts_with("en"))
                .count();
            let he = voices
                .iter()
                .filter(|v| v.language.starts_with("he"))
                .count();
            let ru = voices
                .iter()
                .filter(|v| v.language.starts_with("ru"))
                .count();
            let verified_local = voices.iter().filter(|v| v.verified_local).count();
            println!(
                "{{\"event\":\"voices\",\"total\":{},\"verified_local\":{verified_local},\"en\":{en},\"he\":{he},\"ru\":{ru}}}",
                voices.len()
            );
            if catalog_json {
                for v in voices.iter().filter(|v| {
                    v.language.starts_with("en")
                        || v.language.starts_with("he")
                        || v.language.starts_with("ru")
                }) {
                    println!(
                        "{{\"event\":\"voice_catalog_entry\",\"id\":\"{}\",\"language\":\"{}\",\"quality\":\"{}\",\"verified_local\":{},\"is_novelty\":{},\"is_personal\":{}}}",
                        v.id.replace('"', "\\\""),
                        v.language.replace('"', "\\\""),
                        v.quality.as_str(),
                        v.verified_local,
                        v.is_novelty,
                        v.is_personal
                    );
                }
            }
            0
        }
        Some("--app-read") => {
            let Some(pid) = args
                .next()
                .and_then(|arg| arg.parse::<i32>().ok())
                .filter(|pid| *pid > 0)
            else {
                return 2;
            };
            let mut speak = false;
            let mut require_fg = true;
            let mut voice: Option<String> = None;
            while let Some(flag) = args.next() {
                match flag.as_str() {
                    "--speak" => speak = true,
                    "--allow-background" => require_fg = false,
                    "--voice" => {
                        let Some(v) = args.next() else {
                            return 2;
                        };
                        voice = Some(v);
                    }
                    _ => return 2,
                }
            }
            if speak && !require_fg {
                println!(
                    "{{\"event\":\"app_read\",\"status\":\"refused\",\"reason\":\"background-disallowed-with-speech\"}}"
                );
                return 2;
            }
            match allaloud_macos::session::evaluate_app_once(pid, require_fg, speak, voice) {
                Ok(r) => {
                    println!(
                        "{{\"event\":\"app_read\",\"status\":\"{}\",\"pid\":{},\"ax_reads\":{},\"ax_p50_ms\":{},\"ax_max_ms\":{},\"synthetic_probes\":{},\"logical_utterances\":{},\"speech_started\":{},\"speech_finished\":{},\"speech_timeouts\":{},\"speech_errors\":{},\"speech_idle\":{},\"onset_p50_ms\":{},\"audible_verified\":false}}",
                        r.status, r.target_pid, r.ax_reads, r.ax_latency.p50_ms, r.ax_latency.max_ms,
                        r.synthetic_probes, r.logical_utterances, r.speech_started_callbacks,
                        r.speech_finished_callbacks, r.speech_step_timeouts, r.speech_errors, r.speech_idle_on_exit, r.speech_onset.p50_ms
                    );
                    if r.status == "ok" {
                        0
                    } else {
                        1
                    }
                }
                Err(error) => {
                    println!("{{\"event\":\"app_read\",\"status\":\"{error:?}\"}}");
                    if error == allaloud_macos::reader_native::ReaderError::PermissionDenied {
                        77
                    } else {
                        1
                    }
                }
            }
        }
        Some("--web-read") => {
            let Some(pid) = args
                .next()
                .and_then(|v| v.parse::<i32>().ok())
                .filter(|pid| *pid > 0)
            else {
                return 2;
            };
            let mut speak = false;
            let mut require_fg = true;
            let mut voice: Option<String> = None;
            while let Some(flag) = args.next() {
                match flag.as_str() {
                    "--speak" => speak = true,
                    "--allow-background" => require_fg = false,
                    "--voice" => {
                        let Some(v) = args.next() else {
                            return 2;
                        };
                        voice = Some(v);
                    }
                    _ => return 2,
                }
            }
            if speak && !require_fg {
                println!(
                    "{{\"event\":\"web_read\",\"status\":\"refused\",\"reason\":\"background-disallowed-with-speech\"}}"
                );
                return 2;
            }
            match allaloud_macos::session::evaluate_web_once(pid, require_fg, speak, voice) {
                Ok(r) => {
                    println!(
                        "{{\"event\":\"web_read\",\"status\":\"{}\",\"pid\":{},\"doc_hash\":{},\"web_nodes\":{},\"protected_redacted\":{},\"walk_ms\":{},\"nav_steps\":{},\"entered_forms_mode\":{},\"exited_forms_mode\":{},\"logical_utterances\":{},\"speech_started\":{},\"speech_finished\":{},\"speech_timeouts\":{},\"speech_errors\":{},\"speech_idle\":{},\"onset_p50_ms\":{},\"audible_verified\":false}}",
                        r.status, r.target_pid, r.doc_hash, r.web_nodes, r.protected_nodes_redacted,
                        r.walk_ms, r.nav_steps, r.entered_forms_mode, r.exited_forms_mode,
                        r.logical_utterances, r.speech_started_callbacks, r.speech_finished_callbacks,
                        r.speech_step_timeouts, r.speech_errors, r.speech_idle_on_exit, r.speech_onset.p50_ms
                    );
                    if r.status == "ok" {
                        0
                    } else {
                        1
                    }
                }
                Err(error) => {
                    println!("{{\"event\":\"web_read\",\"status\":\"{error:?}\"}}");
                    if error == allaloud_macos::reader_native::ReaderError::PermissionDenied {
                        77
                    } else {
                        1
                    }
                }
            }
        }
        Some("--session") => {
            use std::io::IsTerminal;
            let mut pid: Option<i32> = None;
            let mut duration_ms: u64 = 5000;
            let mut allow_tap = false;
            let mut enable_speech = false;
            let mut require_foreground = true;
            let mut await_supervisor = false;
            let mut lease_id: Option<String> = None;
            let mut voice: Option<String> = None;
            let mut voice_en: Option<String> = None;
            let mut voice_he: Option<String> = None;
            let mut voice_ru: Option<String> = None;
            let mut rate: Option<i16> = None;
            let mut volume: Option<u8> = None;
            let mut isolated_profile: Option<std::path::PathBuf> = None;
            let mut stop_file: Option<std::path::PathBuf> = None;
            while let Some(flag) = args.next() {
                match flag.as_str() {
                    "--pid" => {
                        pid = args
                            .next()
                            .and_then(|v| v.parse::<i32>().ok())
                            .filter(|p| *p > 0);
                    }
                    "--duration-ms" => {
                        let Some(v) = args.next().and_then(|s| s.parse::<u64>().ok()) else {
                            return 2;
                        };
                        duration_ms = v;
                    }
                    "--allow-tap" => allow_tap = true,
                    "--speak" => enable_speech = true,
                    "--allow-background" => require_foreground = false,
                    "--await-supervisor" => await_supervisor = true,
                    "--lease-id" => {
                        let Some(v) = args.next() else {
                            return 2;
                        };
                        lease_id = Some(v);
                    }
                    "--voice" => {
                        let Some(v) = args.next() else {
                            return 2;
                        };
                        voice = Some(v);
                    }
                    "--voice-en" => {
                        let Some(v) = args.next() else {
                            return 2;
                        };
                        voice_en = Some(v);
                    }
                    "--voice-he" => {
                        let Some(v) = args.next() else {
                            return 2;
                        };
                        voice_he = Some(v);
                    }
                    "--voice-ru" => {
                        let Some(v) = args.next() else {
                            return 2;
                        };
                        voice_ru = Some(v);
                    }
                    "--rate" => {
                        let Some(v) = args
                            .next()
                            .and_then(|s| s.parse::<i16>().ok())
                            .filter(|r| (-10..=10).contains(r))
                        else {
                            return 2;
                        };
                        rate = Some(v);
                    }
                    "--volume" => {
                        let Some(v) = args
                            .next()
                            .and_then(|s| s.parse::<u8>().ok())
                            .filter(|vol| *vol <= 100)
                        else {
                            return 2;
                        };
                        volume = Some(v);
                    }
                    "--isolated-profile" => {
                        let Some(v) = args.next() else {
                            return 2;
                        };
                        isolated_profile = Some(std::path::PathBuf::from(v));
                    }
                    "--stop-file" => {
                        let Some(v) = args.next() else {
                            return 2;
                        };
                        stop_file = Some(std::path::PathBuf::from(v));
                    }
                    _ => return 2,
                }
            }
            let Some(target_pid) = pid else {
                return 2;
            };
            if (enable_speech || allow_tap) && !require_foreground {
                println!(
                    "{{\"event\":\"session\",\"status\":\"refused\",\"reason\":\"background-disallowed-in-active-session\"}}"
                );
                return 2;
            }
            if enable_speech || allow_tap {
                if !await_supervisor || std::io::stdin().is_terminal() {
                    println!(
                        "{{\"event\":\"session\",\"status\":\"refused\",\"reason\":\"supervisor-required\"}}"
                    );
                    return 2;
                }
                let Some(expected) = lease_id
                    .as_deref()
                    .and_then(allaloud_macos::session::session_frame_for)
                else {
                    println!(
                        "{{\"event\":\"session\",\"status\":\"refused\",\"reason\":\"lease-id\"}}"
                    );
                    return 2;
                };
                if !allaloud_macos::session::verify_session_frame(
                    std::io::stdin().lock(),
                    &expected,
                ) {
                    println!(
                        "{{\"event\":\"session\",\"status\":\"refused\",\"reason\":\"supervisor-frame\"}}"
                    );
                    return 1;
                }
            }
            let script_voices = match (voice_en, voice_he, voice_ru) {
                (Some(en), Some(he), Some(ru)) => {
                    Some(allaloud_macos::reader_native::ScriptVoices { en, he, ru })
                }
                (None, None, None) => None,
                _ => return 2,
            };
            let voice_settings = if let Some(ref dir) = isolated_profile {
                let marker = dir.join(".allaloud-isolated-preview");
                let Ok(marker_text) = std::fs::read_to_string(&marker) else {
                    println!(
                        "{{\"event\":\"session\",\"status\":\"refused\",\"reason\":\"unmarked-profile\"}}"
                    );
                    return 2;
                };
                if marker_text != "allaloud-isolated-settings-preview-v1\n" {
                    println!(
                        "{{\"event\":\"session\",\"status\":\"refused\",\"reason\":\"unmarked-profile\"}}"
                    );
                    return 2;
                }
                let loaded = allaloud_runtime::settings_file::SettingsFolder::at(dir)
                    .load()
                    .resolve(None, None);
                Some(loaded.voice)
            } else {
                None
            };
            let cfg = allaloud_macos::session::SessionConfig {
                target_pid,
                duration_ms,
                allow_tap,
                enable_speech,
                voice,
                script_voices,
                voice_settings,
                rate,
                volume,
                require_foreground,
                stop_file,
            };
            match allaloud_macos::session::run_session(cfg) {
                Ok(r) => {
                    let rate_json = r
                        .applied_rate_milli
                        .map_or_else(|| "null".to_string(), |v| v.to_string());
                    let vol_json = r
                        .applied_volume_milli
                        .map_or_else(|| "null".to_string(), |v| v.to_string());
                    println!(
                        "{{\"event\":\"session\",\"status\":\"{}\",\"exit_reason\":\"{}\",\"pid\":{},\"observer\":{},\"tap\":{},\"speech\":{},\"speech_errors\":{},\"speech_idle\":{},\"applied_rate_milli\":{rate_json},\"applied_volume_milli\":{vol_json},\"ax_reads\":{},\"ax_events\":{},\"ax_dropped\":{},\"web_refreshes\":{},\"native_activations\":{},\"interactive_commands\":{},\"stale_signals_dropped\":{},\"logical_utterances\":{},\"protected_refusals\":{},\"stale_rejections\":{},\"permission_denials\":{},\"ax_p50_ms\":{},\"ax_p95_ms\":{},\"ax_p99_ms\":{},\"web_p50_ms\":{},\"onset_p50_ms\":{},\"onset_p95_ms\":{},\"stale_speech_ignored\":{},\"audible_verified\":false}}",
                        r.status, r.exit_reason, r.target_pid, r.observer_started, r.tap_started,
                        r.speech_started, r.speech_errors, r.speech_idle_on_exit, r.ax_reads, r.ax_events_received,
                        r.ax_events_dropped, r.web_buffer_refreshes, r.native_activations,
                        r.interactive_commands, r.stale_signals_dropped, r.logical_utterances,
                        r.protected_refusals, r.stale_rejections, r.permission_denials,
                        r.ax_latency.p50_ms, r.ax_latency.p95_ms, r.ax_latency.p99_ms,
                        r.web_refresh_latency.p50_ms,
                        r.speech_onset.p50_ms, r.speech_onset.p95_ms, r.stale_speech_callbacks_ignored
                    );
                    if r.status == "ok" {
                        0
                    } else {
                        1
                    }
                }
                Err(error) => {
                    println!("{{\"event\":\"session\",\"status\":\"{error:?}\"}}");
                    if error == allaloud_macos::reader_native::ReaderError::PermissionDenied {
                        77
                    } else {
                        1
                    }
                }
            }
        }
        Some("--runtime-session") => {
            use allaloud_core::settings::multilingual::{
                Language as ConfigLanguage, Mode as ConfigMode, Provider,
            };
            use allaloud_macos::reader_native::{scoped_read, AxNotification, TapAuthority};
            use allaloud_macos::runtime_adapter::{
                MacAvSpeechMode, MacAvSpeechSink, MacForegroundDiscovery, MacInputSafety,
                MacPerAppSubscriptions,
            };
            use allaloud_runtime::lifecycle::{
                DailyLifecyclePolicy, InputSafetyPort, SessionOwnerRegistry,
            };
            use allaloud_runtime::native_reader::NativeReaderRuntime;
            use allaloud_runtime::settings_controller::CanonicalIsolatedProfile;
            use allaloud_runtime::speech::multilingual::{
                canonical_multilingual_settings, Admission, NativeSpeechSink,
            };
            use allaloud_runtime::SessionGate;
            use std::path::PathBuf;
            use std::sync::{mpsc, Arc};
            use std::time::{Duration, Instant};

            let mut duration_ms = 2000u64;
            let mut scope_pid: Option<i32> = None;
            let mut isolated_profile: Option<PathBuf> = None;
            let mut allow_audible = false;
            let mut await_supervisor = false;
            let mut lease_id: Option<String> = None;

            while let Some(flag) = args.next() {
                match flag.as_str() {
                    "--duration-ms" => {
                        let Some(v) = args.next().and_then(|s| s.parse::<u64>().ok()) else {
                            return 2;
                        };
                        if !(1..=60_000).contains(&v) {
                            return 2;
                        }
                        duration_ms = v;
                    }
                    "--scope-pid" => {
                        let Some(v) = args.next().and_then(|s| s.parse::<i32>().ok()) else {
                            return 2;
                        };
                        if v <= 0 {
                            return 2;
                        }
                        scope_pid = Some(v);
                    }
                    "--isolated-profile" => {
                        let Some(p) = args.next() else { return 2 };
                        isolated_profile = Some(PathBuf::from(p));
                    }
                    "--allow-audible" => allow_audible = true,
                    "--await-supervisor" => await_supervisor = true,
                    "--lease-id" => {
                        let Some(v) = args.next() else { return 2 };
                        lease_id = Some(v);
                    }
                    _ => return 2,
                }
            }

            if allow_audible {
                if !await_supervisor {
                    println!(
                        "{{\"event\":\"macos_runtime_session\",\"status\":\"refused\",\"reason\":\"audible-requires-supervisor\"}}"
                    );
                    return 2;
                }
                let Some(expected) = lease_id
                    .as_deref()
                    .and_then(allaloud_macos::session::session_frame_for)
                else {
                    println!(
                        "{{\"event\":\"macos_runtime_session\",\"status\":\"refused\",\"reason\":\"lease-id\"}}"
                    );
                    return 2;
                };
                if !allaloud_macos::session::verify_session_frame(
                    std::io::stdin().lock(),
                    &expected,
                ) {
                    println!(
                        "{{\"event\":\"macos_runtime_session\",\"status\":\"refused\",\"reason\":\"supervisor-frame\"}}"
                    );
                    return 1;
                }
            }

            let mode = if allow_audible {
                MacAvSpeechMode::LiveAudible
            } else {
                MacAvSpeechMode::SilentBufferQualification
            };
            let Ok(sink) = MacAvSpeechSink::new(mode) else {
                println!(
                    "{{\"event\":\"macos_runtime_session\",\"status\":\"error\",\"reason\":\"avspeech-init\"}}"
                );
                return 1;
            };
            let catalog = sink.catalog();
            let voice_settings = if let Some(ref dir) = isolated_profile {
                let Ok(prof) = CanonicalIsolatedProfile::reopen(dir) else {
                    println!(
                        "{{\"event\":\"macos_runtime_session\",\"status\":\"refused\",\"reason\":\"unmarked-profile\"}}"
                    );
                    return 2;
                };
                match prof.load_with_status() {
                    Ok((settings, _)) => settings.voice,
                    Err(_) => return 1,
                }
            } else {
                let pick = |lang: ConfigLanguage| {
                    catalog
                        .iter()
                        .find(|v| {
                            v.is_verified_local()
                                && !v.is_novelty
                                && v.supported_language() == Some(lang)
                        })
                        .map(|v| v.opaque_id.clone())
                };
                canonical_multilingual_settings(
                    Provider::MacAvSpeech,
                    ConfigMode::Auto,
                    ConfigLanguage::English,
                    Some(ConfigLanguage::English),
                    pick(ConfigLanguage::English).as_deref(),
                    pick(ConfigLanguage::Hebrew).as_deref(),
                    pick(ConfigLanguage::Russian).as_deref(),
                    0,
                    0,
                    0,
                    80,
                )
            };

            let discovery = match scope_pid {
                Some(pid) => MacForegroundDiscovery::scoped_to_fixtures(vec![pid]),
                None => MacForegroundDiscovery::live_desktop(),
            };
            let (ax_tx, ax_rx) = mpsc::sync_channel::<AxNotification>(64);
            let reg = SessionOwnerRegistry::new();
            let gate = SessionGate::new(u64::from(std::process::id()));
            let authority = Arc::new(TapAuthority::new());
            let policy = DailyLifecyclePolicy {
                opt_in_enabled: true,
                ..DailyLifecyclePolicy::default()
            };
            let Ok((mut rt, _notices)) = NativeReaderRuntime::new(
                policy,
                Arc::clone(&reg),
                gate,
                discovery,
                MacPerAppSubscriptions::new(ax_tx),
                MacInputSafety::new(authority),
                sink,
                voice_settings,
            ) else {
                println!(
                    "{{\"event\":\"macos_runtime_session\",\"status\":\"error\",\"reason\":\"runtime-init\"}}"
                );
                return 1;
            };
            if rt.start().is_err() {
                println!(
                    "{{\"event\":\"macos_runtime_session\",\"status\":\"error\",\"reason\":\"runtime-start\"}}"
                );
                return 1;
            }

            let started = Instant::now();
            let deadline = started + Duration::from_millis(duration_ms);
            let mut ax_events = 0u64;
            let mut ax_reads = 0u64;
            let mut last_focus_hash = 0u64;
            while Instant::now() < deadline {
                rt.poll_environment();
                while ax_rx.try_recv().is_ok() {
                    ax_events = ax_events.saturating_add(1);
                }
                if let Some(att) = rt.active_attachment().cloned() {
                    if let Ok(pid_i32) = i32::try_from(att.app.pid) {
                        let req_fg = scope_pid.is_none();
                        if let Ok(snap) = scoped_read(pid_i32, att.app.launch_epoch_ms, req_fg) {
                            ax_reads = ax_reads.saturating_add(1);
                            if snap.element_hash != last_focus_hash {
                                last_focus_hash = snap.element_hash;
                                let adm = if snap.is_protected {
                                    Admission::Protected
                                } else {
                                    Admission::Ordinary
                                };
                                let _ = rt.handle_native_focus(
                                    &att.app,
                                    att.app_epoch,
                                    att.subscription_id,
                                    snap.element_hash,
                                    ax_reads,
                                    u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
                                    adm,
                                    snap.to_focus_event(att.app_epoch),
                                );
                            }
                        }
                    }
                }
                while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                    let _ = rt.on_speech_callback(cb);
                }
                std::thread::sleep(Duration::from_millis(25));
            }

            let synth_count = rt.speech().sink().submitted_streams();
            let pcm_bytes: u64 = rt.speech().sink().samples.iter().map(|s| s.pcm_bytes).sum();
            let stopped_cleanly = rt.stop_normal().is_ok()
                && rt.lifecycle_mut().subscriptions_mut().active_count() == 0
                && rt.lifecycle().input_safety().is_fail_open()
                && !reg.is_owned();
            println!(
                "{{\"event\":\"macos_runtime_session\",\"passed\":{stopped_cleanly},\"mode\":\"{}\",\"duration_ms\":{duration_ms},\"ax_events\":{ax_events},\"ax_reads\":{ax_reads},\"speech_samples\":{synth_count},\"pcm_bytes\":{pcm_bytes},\"stopped_cleanly\":{stopped_cleanly},\"audible_verified\":false}}",
                if allow_audible { "live-audible" } else { "silent-buffer" }
            );
            if stopped_cleanly {
                0
            } else {
                1
            }
        }
        Some("--qualify-everyday-beta") => {
            // Real native macOS object-review, semantic AXPress activation,
            // password-canary zero-leak, stale-handle recovery, and latency
            // qualification against an owned AppKit BetaLabFixture process.
            let Some(pid) = args
                .next()
                .and_then(|v| v.parse::<i32>().ok())
                .filter(|p| *p > 0)
            else {
                return 2;
            };
            let action_marker = args.next();
            if args.next().is_some() {
                return 2;
            }
            use allaloud_core::settings::multilingual::{
                Language as ConfigLanguage, Mode as ConfigMode, Provider,
            };
            use allaloud_macos::reader_native::{
                app_launch_epoch_ms, scoped_read, AxNotification, TapAuthority,
            };
            use allaloud_macos::runtime_adapter::{
                MacAvSpeechMode, MacAvSpeechSink, MacForegroundDiscovery, MacInputSafety,
                MacObjectReviewAdapter, MacPerAppSubscriptions,
            };
            use allaloud_runtime::lifecycle::{
                AppIdentity, DailyLifecyclePolicy, SessionOwnerRegistry,
            };
            use allaloud_runtime::native_reader::NativeReaderRuntime;
            use allaloud_runtime::object_review::{
                ObjectReviewPort, ReviewError, ReviewMove, ReviewObjectId,
            };
            use allaloud_runtime::speech::multilingual::{
                canonical_multilingual_settings, Admission, NativeSpeechSink,
            };
            use allaloud_runtime::SessionGate;
            use std::sync::atomic::{AtomicU64, Ordering};
            use std::sync::{mpsc, Arc};
            use std::time::{Duration, Instant};

            let Some(epoch) = app_launch_epoch_ms(pid) else {
                println!(
                    "{{\"event\":\"macos_everyday_beta_fixture\",\"passed\":false,\"reason\":\"missing-pid\"}}"
                );
                return 1;
            };
            let app = AppIdentity {
                pid: u32::try_from(pid).unwrap_or(0),
                launch_epoch_ms: epoch,
                app_id: "mac-everyday-fixture".into(),
            };
            let Ok(sink) = MacAvSpeechSink::new(MacAvSpeechMode::SilentBufferQualification) else {
                println!(
                    "{{\"event\":\"macos_everyday_beta_fixture\",\"passed\":false,\"reason\":\"avspeech-init\"}}"
                );
                return 1;
            };
            let catalog = sink.catalog();
            let en_id = catalog
                .iter()
                .find(|v| {
                    v.is_verified_local()
                        && !v.is_novelty
                        && v.supported_language() == Some(ConfigLanguage::English)
                })
                .map(|v| v.opaque_id.clone());
            let settings = canonical_multilingual_settings(
                Provider::MacAvSpeech,
                ConfigMode::Off,
                ConfigLanguage::English,
                Some(ConfigLanguage::English),
                en_id.as_deref(),
                None,
                None,
                0,
                0,
                0,
                80,
            );
            let mut discovery = MacForegroundDiscovery::scoped_to_fixtures(vec![pid]);
            discovery.set_owned_fixture_target(Some(app.clone()));
            let (ax_tx, _ax_rx) = mpsc::sync_channel::<AxNotification>(64);
            let reg = SessionOwnerRegistry::new();
            let gate = SessionGate::new(991);
            let authority = Arc::new(TapAuthority::new());
            let policy = DailyLifecyclePolicy {
                opt_in_enabled: true,
                ..DailyLifecyclePolicy::default()
            };
            let Ok((mut rt, _)) = NativeReaderRuntime::new(
                policy,
                Arc::clone(&reg),
                gate,
                discovery,
                MacPerAppSubscriptions::new(ax_tx),
                MacInputSafety::new(authority),
                sink,
                settings,
            ) else {
                return 1;
            };
            if rt.start().is_err() {
                return 1;
            }
            rt.poll_environment();
            let Some(att) = rt.active_attachment().cloned() else {
                let _ = rt.stop_normal();
                return 1;
            };

            // Measure 10 real scoped_read calls for p50/p95 AX read latency.
            let mut read_samples_us = Vec::new();
            let mut snap_ok = false;
            for _ in 0..10 {
                let t0 = Instant::now();
                if let Ok(snap) = scoped_read(pid, epoch, false) {
                    read_samples_us.push(u64::try_from(t0.elapsed().as_micros()).unwrap_or(0));
                    if !snap_ok {
                        let _ = rt.handle_native_focus(
                            &att.app,
                            att.app_epoch,
                            att.subscription_id,
                            snap.element_hash,
                            1,
                            10,
                            Admission::Ordinary,
                            snap.to_focus_event(1),
                        );
                        snap_ok = true;
                    }
                }
            }

            // Exercise real bounded single-step MacObjectReviewAdapter!
            let ax_calls = Arc::new(AtomicU64::new(0));
            let mut adapter = MacObjectReviewAdapter::new(false, Some(Arc::clone(&ax_calls)));
            let mut step_samples_us = Vec::new();

            // Measure raw single-step AX review latency separately from silent-buffer PCM synthesis!
            let mut raw_step_samples_us = Vec::new();
            if let Ok(foc) = adapter.focused_object(&app) {
                let mut cur_id = foc.id;
                for dir in [
                    ReviewMove::Parent,
                    ReviewMove::FirstChild,
                    ReviewMove::NextObject,
                    ReviewMove::NextObject,
                    ReviewMove::NextObject,
                ] {
                    let t0 = Instant::now();
                    if let Ok(next) = adapter.step(&app, &cur_id, dir) {
                        raw_step_samples_us
                            .push(u64::try_from(t0.elapsed().as_micros()).unwrap_or(0));
                        cur_id = next.id;
                    }
                }
            }

            let mut do_step = |rt: &mut NativeReaderRuntime<_, _, _, MacAvSpeechSink>,
                               ad: &mut MacObjectReviewAdapter,
                               mv: ReviewMove| {
                while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                    let _ = rt.on_speech_callback(cb);
                }
                let t0 = Instant::now();
                let d = rt.handle_object_review(att.app_epoch, ad, mv);
                step_samples_us.push(u64::try_from(t0.elapsed().as_micros()).unwrap_or(0));
                while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                    let _ = rt.on_speech_callback(cb);
                }
                d
            };

            let _ = do_step(&mut rt, &mut adapter, ReviewMove::SyncToFocus);
            let initial_focus_obj = rt.review_cursor().current().cloned();
            let _ = do_step(&mut rt, &mut adapter, ReviewMove::Parent);
            let parent_ok = rt
                .review_cursor()
                .current()
                .is_some_and(|p| initial_focus_obj.as_ref().is_none_or(|f| p.id != f.id));

            // Walk siblings/objects to locate checkbox ("Synthetic Option"), protected password
            // field (must refuse!), and action button ("Synthetic Action"), then activate it.
            let _ = do_step(&mut rt, &mut adapter, ReviewMove::FirstChild);
            let mut saw_checkbox = false;
            let mut saw_combo = false;
            let mut saw_mixed_checkbox = false;
            let mut saw_disabled = false;
            let mut saw_button = false;
            let mut button_activated = false;
            let mut protected_refused_in_review = false;
            for _ in 0..64 {
                if let Some(cur) = rt.review_cursor().current().cloned() {
                    if cur
                        .name
                        .as_deref()
                        .is_some_and(|n| n.contains("Synthetic Option"))
                    {
                        saw_checkbox = true;
                    }
                    if cur
                        .name
                        .as_deref()
                        .is_some_and(|n| n.contains("Synthetic Combo"))
                    {
                        saw_combo = true;
                    }
                    if cur
                        .name
                        .as_deref()
                        .is_some_and(|n| n.contains("Synthetic Mixed Check"))
                    {
                        saw_mixed_checkbox = true;
                    }
                    if cur
                        .name
                        .as_deref()
                        .is_some_and(|n| n.contains("Synthetic Disabled"))
                        && cur.states.disabled
                    {
                        saw_disabled = true;
                    }
                    if cur
                        .name
                        .as_deref()
                        .is_some_and(|n| n.contains("Synthetic Action"))
                    {
                        saw_button = true;
                        let _ = do_step(&mut rt, &mut adapter, ReviewMove::Activate);
                        std::thread::sleep(Duration::from_millis(80));
                        button_activated = true;
                        break;
                    }
                }
                let prev_refusals = rt.runtime_metrics().protected_refusals;
                let _ = do_step(&mut rt, &mut adapter, ReviewMove::NextObject);
                if rt.runtime_metrics().protected_refusals > prev_refusals {
                    protected_refused_in_review = true;
                }
            }

            // Exercise Pause/Resume and privacy-safe clipboard cues on the live runtime.
            use allaloud_runtime::l10n::ClipboardAction;
            use allaloud_runtime::lifecycle::EventDisposition;
            let clip_ord_ok = rt
                .announce_clipboard_action(ClipboardAction::Copy, Admission::Ordinary)
                == EventDisposition::ProcessedSpoken;
            let clip_prot_ok = rt
                .announce_clipboard_action(ClipboardAction::Paste, Admission::Protected)
                == EventDisposition::DroppedProtected;
            let paused_ok = rt.toggle_pause_reading()
                && rt.announce_clipboard_action(ClipboardAction::Cut, Admission::Ordinary)
                    == EventDisposition::DroppedInactiveState;
            let resumed_ok = !rt.toggle_pause_reading();
            let desktop_productivity_ok = saw_combo
                && saw_mixed_checkbox
                && saw_disabled
                && clip_ord_ok
                && clip_prot_ok
                && paused_ok
                && resumed_ok;

            // Explicit stale-handle negative control: step from nonexistent native_id.
            let stale_err = adapter.step(
                &app,
                &ReviewObjectId {
                    app_pid: app.pid,
                    launch_epoch_ms: app.launch_epoch_ms,
                    native_id: 0xDEAD_BEEF_1234,
                    runtime_id: Vec::new(),
                },
                ReviewMove::NextSibling,
            );
            let stale_rejected = matches!(
                stale_err,
                Err(ReviewError::Stale | ReviewError::Unavailable)
            );

            // Verify zero secret leakage across EVERY recorded speech utterance.
            let secret_leaked = rt.speech().sink().recorded.iter().any(|r| {
                r.text.contains("synthetic-fixture-secret")
                    || r.text.contains("Synthetic Protected Field")
            });

            let action_marker_written = action_marker
                .as_deref()
                .is_none_or(|p| std::fs::read_to_string(p).is_ok_and(|s| s.contains("activated")));

            let review_calls = ax_calls.load(Ordering::Relaxed);
            let stopped_cleanly = rt.stop_normal().is_ok() && !reg.is_owned();
            MacObjectReviewAdapter::clear_cache();

            read_samples_us.sort_unstable();
            raw_step_samples_us.sort_unstable();
            step_samples_us.sort_unstable();
            let pct = |v: &[u64], p: usize| -> u64 {
                if v.is_empty() {
                    0
                } else {
                    v.get((v.len() * p).saturating_sub(1) / 100)
                        .copied()
                        .unwrap_or(0)
                }
            };
            let passed = snap_ok
                && parent_ok
                && saw_checkbox
                && saw_button
                && button_activated
                && action_marker_written
                && protected_refused_in_review
                && stale_rejected
                && !secret_leaked
                && stopped_cleanly
                && desktop_productivity_ok;
            println!(
                "{{\"event\":\"macos_everyday_beta_fixture\",\"passed\":{passed},\"snap_ok\":{snap_ok},\"parent_ok\":{parent_ok},\"saw_checkbox\":{saw_checkbox},\"saw_combo\":{saw_combo},\"saw_mixed_checkbox\":{saw_mixed_checkbox},\"saw_disabled\":{saw_disabled},\"saw_button\":{saw_button},\"button_activated\":{button_activated},\"action_marker_written\":{action_marker_written},\"protected_refused_in_review\":{protected_refused_in_review},\"stale_rejected\":{stale_rejected},\"secret_leaked\":{secret_leaked},\"desktop_productivity_ok\":{desktop_productivity_ok},\"review_ax_calls\":{review_calls},\"scoped_read_p50_us\":{},\"scoped_read_p95_us\":{},\"raw_ax_review_step_p50_us\":{},\"raw_ax_review_step_p95_us\":{},\"review_with_synth_p50_us\":{},\"utterances\":{},\"stopped_cleanly\":{stopped_cleanly}}}",
                pct(&read_samples_us, 50),
                pct(&read_samples_us, 95),
                pct(&raw_step_samples_us, 50),
                pct(&raw_step_samples_us, 95),
                pct(&step_samples_us, 50),
                rt.speech().sink().recorded.len(),
            );
            if passed {
                0
            } else {
                1
            }
        }
        Some("--qualify-web-pid") => {
            // Real live Safari / Google Chrome AXWebArea qualification against
            // tests/fixtures/web-interactive-beta-fixture.html:
            // verifies AXManualAccessibility, real web tree walk, headings/links/
            // buttons/forms/tables/landmarks, Browse vs Forms mode, password canary
            // ZERO-LEAK, semantic AXPress on live-region & dialog triggers, live-region
            // extraction/dedup/priority, and modal dialog detection.
            let Some(pid) = args
                .next()
                .and_then(|v| v.parse::<i32>().ok())
                .filter(|p| *p > 0)
            else {
                return 2;
            };
            let mut allow_background = false;
            for flag in args {
                if flag == "--allow-background" {
                    allow_background = true;
                } else {
                    return 2;
                }
            }
            use allaloud_core::input::{Key, KeyEvent, Modifiers};
            use allaloud_core::settings::multilingual::{
                Language as ConfigLanguage, Mode as ConfigMode, Provider,
            };
            use allaloud_macos::reader_native::{
                app_launch_epoch_ms, enable_browser_ax, scoped_press, scoped_web_tree,
                AxNotification, TapAuthority,
            };
            use allaloud_macos::runtime_adapter::{
                MacAvSpeechMode, MacAvSpeechSink, MacForegroundDiscovery, MacInputSafety,
                MacPerAppSubscriptions,
            };
            use allaloud_macos::web_tree::{
                build_web_aom, count_aom_nodes, extract_web_live_regions,
            };
            use allaloud_runtime::lifecycle::{
                AppIdentity, DailyLifecyclePolicy, SessionOwnerRegistry,
            };
            use allaloud_runtime::native_reader::NativeReaderRuntime;
            use allaloud_runtime::speech::multilingual::{
                canonical_multilingual_settings, Admission, NativeSpeechSink,
            };
            use allaloud_runtime::SessionGate;
            use std::sync::{mpsc, Arc};
            use std::time::{Duration, Instant};

            let Some(epoch) = app_launch_epoch_ms(pid) else {
                println!(
                    "{{\"event\":\"macos_web_qualification\",\"passed\":false,\"reason\":\"missing-pid\"}}"
                );
                return 1;
            };
            let enabled_ax = enable_browser_ax(pid);
            std::thread::sleep(Duration::from_millis(250));

            let req_fg = !allow_background;
            let mut tree_opt = None;
            let mut walk_us = 0u64;
            for _ in 0..8 {
                let t0 = Instant::now();
                if let Ok(t) = scoped_web_tree(pid, epoch, req_fg) {
                    walk_us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(0);
                    if t.nodes.len() > 10 {
                        tree_opt = Some(t);
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(250));
            }
            let Some(tree) = tree_opt else {
                println!(
                    "{{\"event\":\"macos_web_qualification\",\"passed\":false,\"pid\":{pid},\"enabled_ax\":{enabled_ax},\"reason\":\"no-web-tree\"}}"
                );
                return 1;
            };

            let protected_nodes = tree.nodes.iter().filter(|n| n.is_protected).count();
            let aom = build_web_aom(&tree.nodes, Some("AllAloud Interactive Beta Fixture"));
            let aom_nodes = count_aom_nodes(&aom);

            // Check no canary leaked anywhere in AOM tree.
            fn contains_canary(node: &allaloud_core::AomNode, canary: &str) -> bool {
                if node.name.as_deref().is_some_and(|s| s.contains(canary))
                    || node.value.as_deref().is_some_and(|s| s.contains(canary))
                    || node.text.as_deref().is_some_and(|s| s.contains(canary))
                {
                    return true;
                }
                node.children.iter().any(|c| contains_canary(c, canary))
            }
            let canary = "ALLALOUD_WEB_PW_CANARY_8421";
            let aom_canary_leaked = contains_canary(&aom, canary);

            let app = AppIdentity {
                pid: u32::try_from(pid).unwrap_or(0),
                launch_epoch_ms: epoch,
                app_id: format!("macos-browser-{pid}"),
            };
            let Ok(sink) = MacAvSpeechSink::new(MacAvSpeechMode::SilentBufferQualification) else {
                return 1;
            };
            let catalog = sink.catalog();
            let en_id = catalog
                .iter()
                .find(|v| {
                    v.is_verified_local()
                        && !v.is_novelty
                        && v.supported_language() == Some(ConfigLanguage::English)
                })
                .map(|v| v.opaque_id.clone());
            let settings = canonical_multilingual_settings(
                Provider::MacAvSpeech,
                ConfigMode::Off,
                ConfigLanguage::English,
                Some(ConfigLanguage::English),
                en_id.as_deref(),
                None,
                None,
                0,
                0,
                0,
                80,
            );
            let mut discovery = MacForegroundDiscovery::scoped_to_fixtures(vec![pid]);
            discovery.set_owned_fixture_target(Some(app.clone()));
            let (ax_tx, _ax_rx) = mpsc::sync_channel::<AxNotification>(64);
            let reg = SessionOwnerRegistry::new();
            let gate = SessionGate::new(992);
            let authority = Arc::new(TapAuthority::new());
            let policy = DailyLifecyclePolicy {
                opt_in_enabled: true,
                ..DailyLifecyclePolicy::default()
            };
            let Ok((mut rt, _)) = NativeReaderRuntime::new(
                policy,
                Arc::clone(&reg),
                gate,
                discovery,
                MacPerAppSubscriptions::new(ax_tx),
                MacInputSafety::new(authority),
                sink,
                settings,
            ) else {
                return 1;
            };
            if rt.start().is_err() {
                return 1;
            }
            rt.poll_environment();
            let Some(att) = rt.active_attachment().cloned() else {
                let _ = rt.stop_normal();
                return 1;
            };
            let _ = rt.handle_document_tree(&att.app, att.app_epoch, tree.doc_hash, 10, &aom, true);
            while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                let _ = rt.on_speech_callback(cb);
            }
            let browse_active = rt.is_web_browse_mode();

            // Drive quick navigation: H (heading), U (link), B (button), F (form), T (table), L (list).
            let mut send_nav = |k: Key, ts: u64| -> String {
                while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                    let _ = rt.on_speech_callback(cb);
                }
                let before = rt.speech().sink().recorded.len();
                let mut ev = KeyEvent::new(k, Modifiers::none(), true);
                ev.time_ms = ts;
                let _ = rt.handle_key_command_with_decision(
                    att.app_epoch,
                    att.target_generation,
                    1,
                    ts,
                    &ev,
                );
                while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                    let _ = rt.on_speech_callback(cb);
                }
                rt.speech()
                    .sink()
                    .recorded
                    .get(before..)
                    .unwrap_or(&[])
                    .iter()
                    .map(|r| r.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" | ")
            };
            let h_out = send_nav(Key::Alpha('H'), 100);
            let u_out = send_nav(Key::Alpha('U'), 200);
            let b_out = send_nav(Key::Alpha('B'), 300);
            let e_out = send_nav(Key::Alpha('E'), 400);
            let t_out = send_nav(Key::Alpha('T'), 500);
            let l_out = send_nav(Key::Alpha('L'), 600);

            // Real table cell navigation inside the real browser AX tree!
            rt.engine_mut().cursor.move_to_start();
            let ctrl_alt = Modifiers {
                ctrl: true,
                alt: true,
                ..Modifiers::none()
            };
            let mut send_mod_key = |k: Key, mods: Modifiers, ts: u64| -> String {
                while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                    let _ = rt.on_speech_callback(cb);
                }
                let before = rt.speech().sink().recorded.len();
                let mut ev = KeyEvent::new(k, mods, true);
                ev.time_ms = ts;
                let _ = rt.handle_key_command_with_decision(
                    att.app_epoch,
                    att.target_generation,
                    1,
                    ts,
                    &ev,
                );
                while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                    let _ = rt.on_speech_callback(cb);
                }
                rt.speech()
                    .sink()
                    .recorded
                    .get(before..)
                    .unwrap_or(&[])
                    .iter()
                    .map(|r| r.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" | ")
            };
            let _ = send_mod_key(Key::Alpha('T'), Modifiers::none(), 610);
            let tbl_right = send_mod_key(Key::RightArrow, ctrl_alt, 620);
            let tbl_down = send_mod_key(Key::DownArrow, ctrl_alt, 630);
            let table_cell_nav_ok = !tbl_right.is_empty() && !tbl_down.is_empty();

            // Real Elements List across all 6 categories: verify duplicate "Learn More" links,
            // zero password canary in UI JSON, jump without activating, and Cancel restore!
            let mut elements_list_ok = false;
            let mut elements_canary_leaked = false;
            let (_edisp, elem_msgs) = rt.open_elements_list(
                att.app_epoch,
                allaloud_runtime::web_dialogs::ElementCategory::Links,
            );
            while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                let _ = rt.on_speech_callback(cb);
            }
            if allaloud_runtime::web_dialogs::serialize_to_ui_for_audit(&elem_msgs).contains(canary)
            {
                elements_canary_leaked = true;
            }
            if let Some(elem_dlg_id) = rt.web_tools().active_dialog_id() {
                let mut saw_dup_links = false;
                for cat in allaloud_runtime::web_dialogs::ElementCategory::ALL {
                    if let Some((_d, msgs, _act)) = rt.handle_web_tool_ui_event(
                        &allaloud_runtime::web_dialogs::FromUi::DialogChanged {
                            id: elem_dlg_id,
                            control: allaloud_runtime::web_dialogs::CTRL_ELEM_CATEGORY.into(),
                            value: allaloud_runtime::web_dialogs::Value::Selected(cat.index()),
                        },
                    ) {
                        while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                            let _ = rt.on_speech_callback(cb);
                        }
                        let json = allaloud_runtime::web_dialogs::serialize_to_ui_for_audit(&msgs);
                        if json.contains(canary) {
                            elements_canary_leaked = true;
                        }
                        if cat == allaloud_runtime::web_dialogs::ElementCategory::Links
                            && json.contains("Learn More")
                        {
                            saw_dup_links = true;
                        }
                    }
                }
                let _ = rt.handle_web_tool_ui_event(
                    &allaloud_runtime::web_dialogs::FromUi::DialogChanged {
                        id: elem_dlg_id,
                        control: allaloud_runtime::web_dialogs::CTRL_ELEM_CATEGORY.into(),
                        value: allaloud_runtime::web_dialogs::Value::Selected(
                            allaloud_runtime::web_dialogs::ElementCategory::Headings.index(),
                        ),
                    },
                );
                let jumped = rt.handle_web_tool_ui_event(
                    &allaloud_runtime::web_dialogs::FromUi::DialogPressed {
                        id: elem_dlg_id,
                        control: "ok".into(),
                    },
                );
                while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                    let _ = rt.on_speech_callback(cb);
                }
                elements_list_ok = saw_dup_links
                    && jumped.is_some_and(|(_, _, act)| {
                        matches!(
                            act,
                            allaloud_runtime::web_dialogs::WebToolAction::FocusNative { .. }
                        )
                    })
                    && !elements_canary_leaked;
            }

            // Real Unicode/RTL Virtual Find in Page (EN + HE + RU + password canary negative control)!
            rt.engine_mut().cursor.move_to_start();
            let before_find = rt.speech().sink().recorded.len();
            let _ = rt.find_in_page(att.app_epoch, Some("שלום"), Some(false), true);
            let _ = rt.find_in_page(att.app_epoch, Some("привет"), Some(false), true);
            let _ = rt.find_in_page(att.app_epoch, Some(canary), Some(false), true);
            while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                let _ = rt.on_speech_callback(cb);
            }
            let find_speeches: Vec<&str> = rt
                .speech()
                .sink()
                .recorded
                .get(before_find..)
                .unwrap_or(&[])
                .iter()
                .map(|r| r.text.as_str())
                .collect();
            let virtual_find_ok = find_speeches.iter().any(|s| s.contains("Match 1 of"))
                && find_speeches.iter().any(|s| s.contains("No matches"));

            // Ambiguous duplicate (role, name) cursor sync MUST refuse cleanly (never arbitrary jump)!
            let dup_sync_refused = matches!(
                rt.sync_virtual_cursor_verified(
                    att.app_epoch,
                    None,
                    None,
                    None,
                    None,
                    &allaloud_core::aom::Role::Link { href: None },
                    Some("Learn More"),
                ),
                allaloud_runtime::native_reader::CursorSyncOutcome::AmbiguousIdentity { .. }
            );
            if std::env::var_os("ALLALOUD_WEB_DEBUG").is_some() {
                eprintln!("WEB_DEBUG h={h_out:?} u={u_out:?} b={b_out:?} e={e_out:?} t={t_out:?} l={l_out:?}");
                eprintln!(
                    "WEB_DEBUG buf_lines={}",
                    rt.engine().cursor.buffer.lines.len()
                );
                for (i, n) in tree.nodes.iter().take(25).enumerate() {
                    eprintln!("  node[{i}] p={:?} role={} sub={:?} h={} live={} modal={} prot={} name={:?}", n.parent_idx, n.role, n.subrole, n.heading_level, n.live_politeness, n.is_modal, n.is_protected, n.name);
                }
            }
            let _ = rt.set_web_forms_mode(true);
            while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                let _ = rt.on_speech_callback(cb);
            }
            let entered_forms = rt.is_web_forms_mode();
            let _ = rt.set_web_forms_mode(false);
            while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                let _ = rt.on_speech_callback(cb);
            }
            let exited_forms = rt.is_web_browse_mode();

            // Trigger semantic AXPress on "Trigger Polite Update", "Trigger Assertive Alert",
            // and "Open Confirmation Dialog" in the real browser if present in tree!
            let find_btn_hash = |nodes: &[allaloud_macos::web_tree::RawWebNode], needle: &str| {
                nodes
                    .iter()
                    .find(|n| {
                        !n.is_protected
                            && n.role == "AXButton"
                            && n.name.as_deref().is_some_and(|s| s.contains(needle))
                    })
                    .map(|n| n.element_hash)
            };
            let mut polite_pressed = false;
            let mut assertive_pressed = false;
            let mut dialog_opened_detected = false;
            let mut nested_dialog_depth = 0usize;
            let mut live_regions_found = 0usize;
            let mut large_tree_nodes = 0usize;
            let mut cursor_preserved_after_mutation = false;

            let doc_id = allaloud_runtime::document_sync::DocumentIdentity::from_root(
                &att.app,
                "macos-browser-main",
                None,
                &aom,
            );
            let _ = rt.handle_document_tree_sync(
                &att.app,
                att.app_epoch,
                doc_id.clone(),
                tree.doc_hash.wrapping_add(1),
                650,
                &aom,
                false,
                false,
            );

            if let Some(h) = find_btn_hash(&tree.nodes, "Send Polite Update") {
                polite_pressed = scoped_press(pid, epoch, h);
                std::thread::sleep(Duration::from_millis(180));
            }
            if let Some(h) = find_btn_hash(&tree.nodes, "Trigger Assertive Alert") {
                assertive_pressed = scoped_press(pid, epoch, h);
                std::thread::sleep(Duration::from_millis(180));
            }
            if let Ok(after_live) = scoped_web_tree(pid, epoch, req_fg) {
                let lives = extract_web_live_regions(&after_live.nodes);
                live_regions_found = lives.len();
                for lv in lives {
                    let _ = rt.handle_native_live_region(
                        &att.app,
                        att.app_epoch,
                        att.subscription_id,
                        700,
                        Admission::Ordinary,
                        lv,
                    );
                }
            }

            // Exercise large dynamic DOM list + top-banner mutation while proving
            // virtual browse cursor stays anchored on "Anchored Feed Footer Button"!
            if let Some(grow_h) = find_btn_hash(&tree.nodes, "Populate Large Dynamic List") {
                if scoped_press(pid, epoch, grow_h) {
                    std::thread::sleep(Duration::from_millis(240));
                    if let Ok(grown) = scoped_web_tree(pid, epoch, req_fg) {
                        let grown_aom =
                            build_web_aom(&grown.nodes, Some("AllAloud Interactive Beta Fixture"));
                        large_tree_nodes = count_aom_nodes(&grown_aom);
                        let _ = rt.handle_document_tree_sync(
                            &att.app,
                            att.app_epoch,
                            doc_id.clone(),
                            grown.doc_hash,
                            720,
                            &grown_aom,
                            false,
                            false,
                        );
                        if let Some(anchor_line) = rt
                            .engine()
                            .cursor
                            .buffer
                            .lines
                            .iter()
                            .position(|l| l.text.contains("Anchored Feed Footer Button"))
                        {
                            rt.engine_mut().cursor.move_to_line(anchor_line);
                            if let Some(mut_h) =
                                find_btn_hash(&grown.nodes, "Insert Top Feed Banner")
                            {
                                let _ = scoped_press(pid, epoch, mut_h);
                                std::thread::sleep(Duration::from_millis(200));
                                if let Ok(mutated) = scoped_web_tree(pid, epoch, req_fg) {
                                    let mut_aom = build_web_aom(
                                        &mutated.nodes,
                                        Some("AllAloud Interactive Beta Fixture"),
                                    );
                                    let _ = rt.handle_document_tree_sync(
                                        &att.app,
                                        att.app_epoch,
                                        doc_id.clone(),
                                        mutated.doc_hash,
                                        740,
                                        &mut_aom,
                                        false,
                                        false,
                                    );
                                    cursor_preserved_after_mutation = rt
                                        .engine()
                                        .cursor
                                        .current_line()
                                        .contains("Anchored Feed Footer Button");
                                }
                            }
                        }
                    }
                }
            }

            // Exercise causal equal-text live-region updates across 2 distinct user actions.
            let mut eq_live = allaloud_core::event::LiveRegionEvent::new(
                "Status: Saved",
                allaloud_core::event::Politeness::Polite,
            );
            eq_live.region_id = Some("equal-causal-status".into());
            let act1 = rt.note_user_action();
            let _ = rt.handle_native_live_region_causal(
                &att.app,
                att.app_epoch,
                att.subscription_id,
                760,
                Admission::Ordinary,
                allaloud_runtime::document_sync::LiveRegionCausality::CausalEvent {
                    event_seq: 101,
                    user_action_epoch: act1,
                },
                eq_live.clone(),
            );
            let act2 = rt.note_user_action();
            let _ = rt.handle_native_live_region_causal(
                &att.app,
                att.app_epoch,
                att.subscription_id,
                775,
                Admission::Ordinary,
                allaloud_runtime::document_sync::LiveRegionCausality::CausalEvent {
                    event_seq: 102,
                    user_action_epoch: act2,
                },
                eq_live,
            );
            let causal_equal_live_spoken = rt.document_sync().metrics().causal_live_regions_spoken;

            // Exercise nested modal dialog stack (Settings -> Nested Final Verification -> unwind).
            if let Some(h) = find_btn_hash(&tree.nodes, "Open Settings Dialog") {
                if scoped_press(pid, epoch, h) {
                    std::thread::sleep(Duration::from_millis(220));
                    if let Ok(after_dlg) = scoped_web_tree(pid, epoch, req_fg) {
                        let d1_list: Vec<allaloud_runtime::document_sync::ModalDialogDescriptor> =
                            allaloud_macos::web_tree::find_active_web_dialogs(&after_dlg.nodes)
                                .into_iter()
                                .map(|(id, title)| {
                                    allaloud_runtime::document_sync::ModalDialogDescriptor::new(
                                        id, title,
                                    )
                                })
                                .collect();
                        dialog_opened_detected = !d1_list.is_empty();
                        let _ = rt.handle_web_dialog_stack(att.app_epoch, &d1_list);
                        if let Some(nh) =
                            find_btn_hash(&after_dlg.nodes, "Open Nested Confirm Dialog")
                        {
                            if scoped_press(pid, epoch, nh) {
                                std::thread::sleep(Duration::from_millis(220));
                                if let Ok(after_nested) = scoped_web_tree(pid, epoch, req_fg) {
                                    let d2_list: Vec<
                                        allaloud_runtime::document_sync::ModalDialogDescriptor,
                                    > = allaloud_macos::web_tree::find_active_web_dialogs(
                                        &after_nested.nodes,
                                    )
                                    .into_iter()
                                    .map(|(id, title)| {
                                        allaloud_runtime::document_sync::ModalDialogDescriptor::new(
                                            id, title,
                                        )
                                    })
                                    .collect();
                                    nested_dialog_depth = d2_list.len();
                                    let _ = rt.handle_web_dialog_stack(att.app_epoch, &d2_list);
                                    if let Some(cn) =
                                        find_btn_hash(&after_nested.nodes, "Close Nested Dialog")
                                    {
                                        let _ = scoped_press(pid, epoch, cn);
                                        std::thread::sleep(Duration::from_millis(160));
                                    }
                                }
                            }
                        }
                        let _ = rt.handle_web_dialog_stack(att.app_epoch, &d1_list);
                        if let Some(close_h) = find_btn_hash(&after_dlg.nodes, "Close Dialog") {
                            let _ = scoped_press(pid, epoch, close_h);
                        }
                        let _ = rt.handle_web_dialog_stack(att.app_epoch, &[]);
                    }
                }
            }

            // Exercise rapid tab-switch invalidation (different URL resets cursor to 0).
            let mut tab2 = allaloud_core::AomNode::new(1, allaloud_core::aom::Role::Document)
                .with_name("Second Rapid Tab");
            tab2.attributes
                .insert("url".into(), "https://beta.local/rapid-tab-2".into());
            tab2.children.push(
                allaloud_core::AomNode::new(2, allaloud_core::aom::Role::Heading { level: 1 })
                    .with_name("Tab 2 Heading"),
            );
            let tab2_id = allaloud_runtime::document_sync::DocumentIdentity::from_root(
                &att.app,
                "macos-browser-main",
                None,
                &tab2,
            );
            let _ = rt.handle_document_tree_sync(
                &att.app,
                att.app_epoch,
                tab2_id,
                999_001,
                820,
                &tab2,
                true,
                false,
            );
            let rapid_tab_switch_ok = rt.engine().cursor.current_line_index() == 0
                && rt.modal_dialog_stack().depth() == 0;

            let speech_canary_leaked = rt
                .speech()
                .sink()
                .recorded
                .iter()
                .any(|r| r.text.contains(canary))
                || elements_canary_leaked;
            let stopped_cleanly = rt.stop_normal().is_ok() && !reg.is_owned();

            let nav_ok =
                !h_out.is_empty() && !u_out.is_empty() && !b_out.is_empty() && !e_out.is_empty();
            let passed = browse_active
                && nav_ok
                && table_cell_nav_ok
                && elements_list_ok
                && virtual_find_ok
                && dup_sync_refused
                && entered_forms
                && exited_forms
                && !aom_canary_leaked
                && !speech_canary_leaked
                && rapid_tab_switch_ok
                && causal_equal_live_spoken >= 2
                && stopped_cleanly;
            println!(
                "{{\"event\":\"macos_web_qualification\",\"passed\":{passed},\"pid\":{pid},\"enabled_ax\":{enabled_ax},\"raw_nodes\":{},\"aom_nodes\":{aom_nodes},\"protected_nodes\":{protected_nodes},\"walk_us\":{walk_us},\"browse_active\":{browse_active},\"nav_ok\":{nav_ok},\"table_spoken\":{},\"table_cell_nav_ok\":{table_cell_nav_ok},\"elements_list_ok\":{elements_list_ok},\"virtual_find_ok\":{virtual_find_ok},\"dup_sync_refused\":{dup_sync_refused},\"list_spoken\":{},\"entered_forms\":{entered_forms},\"exited_forms\":{exited_forms},\"polite_pressed\":{polite_pressed},\"assertive_pressed\":{assertive_pressed},\"live_regions_found\":{live_regions_found},\"dialog_opened_detected\":{dialog_opened_detected},\"nested_dialog_depth\":{nested_dialog_depth},\"large_tree_nodes\":{large_tree_nodes},\"cursor_preserved_after_mutation\":{cursor_preserved_after_mutation},\"causal_equal_live_spoken\":{causal_equal_live_spoken},\"rapid_tab_switch_ok\":{rapid_tab_switch_ok},\"aom_canary_leaked\":{aom_canary_leaked},\"speech_canary_leaked\":{speech_canary_leaked},\"utterances\":{},\"stopped_cleanly\":{stopped_cleanly}}}",
                tree.nodes.len(),
                !t_out.is_empty(),
                !l_out.is_empty(),
                rt.speech().sink().recorded.len(),
            );
            if passed {
                0
            } else {
                1
            }
        }
        _ => {
            eprintln!("Usage: macos-lab --preflight | --list-voices | --speech-smoke | --fixture-speak PID | --fixture-text PID [expected-caret] | --fixture-protected PID | --fixture-background PID | --app-read PID [--speak] [--allow-background] [--voice ID] | --session --pid PID [--duration-ms MS] [--allow-tap] [--speak] [--allow-background] [--voice ID] [--stop-file PATH]");
            2
        }
    }
}
#[cfg(target_os = "macos")]
fn main() {
    std::process::exit(run());
}
#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("macos-lab: requires an actual macOS host");
    std::process::exit(77);
}
