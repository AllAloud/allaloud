//! Explicit synthetic fixture tool, never starts or enables a reader.
#[cfg(target_os = "macos")]
fn run() -> i32 {
    use okur_macos::native::{preflight, read_fixture_text, FixtureError};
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
            let (speech, status) = okur_macos::speech_probe::synthetic_speech();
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
            let sample = match okur_macos::native::read_fixture_sample(pid) {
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
            let plan = match okur_macos::fixture_plan::plan_for_fixture(
                sample.text,
                sample.title_verified,
            ) {
                Ok(plan) => plan,
                Err(error) => {
                    println!("{{\"event\":\"fixture_speak\",\"engine_plan\":\"{error:?}\"}}");
                    return 1;
                }
            };
            let (receipt, status) = okur_macos::speech_probe::speak_fixture_plan(&plan);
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
            use okur_core::settings::multilingual::{
                Language as ConfigLanguage, Mode as ConfigMode, Provider,
            };
            use okur_macos::reader_native::{
                app_launch_epoch_ms, scoped_read, AxNotification, TapAuthority,
            };
            use okur_macos::runtime_adapter::{
                MacForegroundDiscovery, MacInputSafety, MacMetadataSpeechSink,
                MacPerAppSubscriptions,
            };
            use okur_runtime::lifecycle::{
                AppIdentity, DailyLifecyclePolicy, EventDisposition, InputSafetyPort,
                SessionOwnerRegistry,
            };
            use okur_runtime::native_reader::NativeReaderRuntime;
            use okur_runtime::speech::multilingual::{
                canonical_multilingual_settings, Admission, NativeCallback, NativeCallbackKind,
                NativeSpeechSink,
            };
            use okur_runtime::SessionGate;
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

            let sink = MacMetadataSpeechSink::new_from_live_catalog();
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

            // Real scoped AX read of owned App A (non-focus-stealing background read, zero audio/tap).
            let mut ax_a_ok = false;
            let mut spoke_en_he_ru = false;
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
                // Also test mixed EN/HE/RU text from real AX snapshot through the real MacMetadataSpeechSink!
                if let Some(ref tc) = snap_a.text {
                    let _ = rt.speech_mut().enqueue(
                        okur_runtime::speech::multilingual::SpeechKind::Document,
                        Admission::Ordinary,
                        &tc.text,
                        &[],
                        &[],
                        None,
                        true,
                    );
                    for _ in 0..12 {
                        let Some((ep, sid)) = rt.speech().sink().last_stream() else {
                            break;
                        };
                        if !rt.speech().is_busy() {
                            break;
                        }
                        let _ = rt.on_speech_callback(NativeCallback {
                            output_epoch: ep,
                            stream_id: sid,
                            kind: NativeCallbackKind::Started,
                        });
                        let _ = rt.on_speech_callback(NativeCallback {
                            output_epoch: ep,
                            stream_id: sid,
                            kind: NativeCallbackKind::Finished,
                        });
                        rt.speech_mut().sink_mut().mark_idle();
                        let _ = rt.on_speech_callback(NativeCallback {
                            output_epoch: ep,
                            stream_id: sid,
                            kind: NativeCallbackKind::BackingReleased,
                        });
                    }
                    let recs = &rt.speech().sink().recorded;
                    spoke_en_he_ru = recs.iter().any(|r| r.voice_id == en_id)
                        && recs.iter().any(|r| r.voice_id == he_id)
                        && recs.iter().any(|r| r.voice_id == ru_id);
                }
            }

            // Switch A -> B: real AXObserver teardown on A, fresh AXObserver on B, stale A1 rejected!
            rt.lifecycle_mut()
                .discovery_mut()
                .set_owned_fixture_target(Some(app_b.clone()));
            rt.poll_environment();
            let Some(att_b) = rt.active_attachment().cloned() else {
                return 1;
            };
            let switched_to_b = att_b.app_epoch != att_a1.app_epoch
                && rt.lifecycle_mut().subscriptions_mut().active_count() == 1;
            let stale_a_rejected = rt.handle_native_focus(
                &app_a,
                att_a1.app_epoch,
                att_a1.subscription_id,
                99,
                1,
                200,
                Admission::Ordinary,
                okur_core::event::FocusEvent::new(okur_core::aom::Role::Button),
            ) == EventDisposition::DroppedStaleEpoch;
            let ax_b_ok = scoped_read(pid_b, epoch_b, false).is_ok();

            // Protected control check on App B suspends fail-open.
            let mut pw_ev = okur_core::event::FocusEvent::new(okur_core::aom::Role::Edit);
            pw_ev.password = true;
            pw_ev.content_denied = true;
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

            // Clean normal stop retires all AXObservers and releases owner lease.
            let stopped_cleanly = rt.stop_normal().is_ok()
                && rt.lifecycle_mut().subscriptions_mut().active_count() == 0
                && !reg.is_owned();

            let passed = observer_a_attached
                && ax_a_ok
                && spoke_en_he_ru
                && switched_to_b
                && stale_a_rejected
                && ax_b_ok
                && protected_refused
                && stopped_cleanly;
            println!(
                "{{\"event\":\"macos_owned_fixture_lab\",\"passed\":{passed},\"observer_a_attached\":{observer_a_attached},\"ax_a_ok\":{ax_a_ok},\"spoke_en_he_ru\":{spoke_en_he_ru},\"switched_to_b\":{switched_to_b},\"stale_a_rejected\":{stale_a_rejected},\"ax_b_ok\":{ax_b_ok},\"protected_refused\":{protected_refused},\"stopped_cleanly\":{stopped_cleanly},\"audible_verified\":false}}"
            );
            if passed {
                0
            } else {
                1
            }
        }
        Some("--qualify-multilingual-catalog") if args.next().is_none() => {
            let r = okur_macos::catalog::qualify_native_multilingual_catalog();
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
            let voices = okur_macos::reader_native::list_voices();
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
            match okur_macos::session::evaluate_app_once(pid, require_fg, speak, voice) {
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
                    if error == okur_macos::reader_native::ReaderError::PermissionDenied {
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
            match okur_macos::session::evaluate_web_once(pid, require_fg, speak, voice) {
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
                    if error == okur_macos::reader_native::ReaderError::PermissionDenied {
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
                    .and_then(okur_macos::session::session_frame_for)
                else {
                    println!(
                        "{{\"event\":\"session\",\"status\":\"refused\",\"reason\":\"lease-id\"}}"
                    );
                    return 2;
                };
                if !okur_macos::session::verify_session_frame(std::io::stdin().lock(), &expected) {
                    println!(
                        "{{\"event\":\"session\",\"status\":\"refused\",\"reason\":\"supervisor-frame\"}}"
                    );
                    return 1;
                }
            }
            let script_voices = match (voice_en, voice_he, voice_ru) {
                (Some(en), Some(he), Some(ru)) => {
                    Some(okur_macos::reader_native::ScriptVoices { en, he, ru })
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
                let loaded = okur_runtime::settings_file::SettingsFolder::at(dir)
                    .load()
                    .resolve(None, None);
                Some(loaded.voice)
            } else {
                None
            };
            let cfg = okur_macos::session::SessionConfig {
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
            match okur_macos::session::run_session(cfg) {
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
                    if error == okur_macos::reader_native::ReaderError::PermissionDenied {
                        77
                    } else {
                        1
                    }
                }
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
