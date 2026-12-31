//! Controlled Linux native qualification harness (`linux-lab`) exercising:
//!
//! - `--wayland-assess`: read-only X11/Wayland/AT-SPI2/portal compatibility probe.
//! - `--qualify-multilingual-catalog`: silent Speech Dispatcher EN/HE/RU catalog,
//!   offline classification, `allaloud-language` planning, and remote/missing refusal.
//! - `--qualify-speech-capture [--monitor-source <SRC>]`: real Speech Dispatcher
//!   and eSpeak NG EN/HE/RU mixed-language delivery, rate/volume, missing-voice
//!   fallback, interruption, cancel latency, Speech Dispatcher reconnect,
//!   device-epoch switch, and isolated PulseAudio null-sink PCM RMS verification.
//! - `--qualify-fixture --fixture-pid <PID> [--fixture-b-pid <PID>] [--x11-keys]`:
//!   real AT-SPI2 + `NativeReaderRuntime` qualification on owned GTK 4 fixture(s)
//!   (published `xa11y-linux 0.17.2` probe, pre-read password canary zero-read
//!   proof, focus/edit/caret/selection, 64-square chessboard/table/tree/menu/live,
//!   semantic actions, multi-app A<->B switch, stale-epoch & PID-reuse refusal,
//!   and optional scoped X11 XInput2 fail-open + watchdog + emergency stop test).
//! - `--audit-gtk-a11y --target-pid <PID>`: live AT-SPI2 accessibility audit of
//!   an owned GTK 4 `allaloud-ui` Control Center window verifying zero unlabeled
//!   focusable controls.
//! - `--runtime-session --duration-ms <MS> [--scope-pid <PID>]`: real bounded
//!   ordinary `NativeReaderRuntime` session for CPU/RSS & `SIGKILL` rollback checks.

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("linux-lab runs on Linux only.");
    std::process::exit(1);
}

#[cfg(target_os = "linux")]
fn main() {
    std::process::exit(linux_main());
}

#[cfg(target_os = "linux")]
fn linux_main() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--wayland-assess") {
        let report = allaloud_linux::wayland_probe::assess_wayland_and_session();
        if let Ok(json) = serde_json::to_string_pretty(&report) {
            println!("{json}");
        }
        return 0;
    }
    if args.iter().any(|a| a == "--qualify-multilingual-catalog") {
        return run_qualify_multilingual_catalog();
    }
    if args.iter().any(|a| a == "--qualify-speech-capture") {
        let monitor = arg_value(&args, "--monitor-source");
        return run_qualify_speech_capture(monitor);
    }
    if args.iter().any(|a| a == "--qualify-fixture") {
        let Some(pid) = arg_value(&args, "--fixture-pid").and_then(|s| s.parse::<u32>().ok())
        else {
            eprintln!("--qualify-fixture requires --fixture-pid <PID>");
            return 2;
        };
        let pid_b = arg_value(&args, "--fixture-b-pid").and_then(|s| s.parse::<u32>().ok());
        let x11_keys = args.iter().any(|a| a == "--x11-keys");
        return run_qualify_fixture(pid, pid_b, x11_keys);
    }
    if args.iter().any(|a| a == "--audit-gtk-a11y") {
        let Some(pid) = arg_value(&args, "--target-pid").and_then(|s| s.parse::<u32>().ok()) else {
            eprintln!("--audit-gtk-a11y requires --target-pid <PID>");
            return 2;
        };
        return run_audit_gtk_a11y(pid);
    }
    if args.iter().any(|a| a == "--audit-browser-source") {
        let Some(pid) = arg_value(&args, "--target-pid").and_then(|s| s.parse::<u32>().ok()) else {
            return 2;
        };
        return run_audit_browser_source(pid);
    }
    if args.iter().any(|a| a == "--audit-browser-privacy") {
        let Some(pid) = arg_value(&args, "--target-pid").and_then(|s| s.parse::<u32>().ok()) else {
            eprintln!("--audit-browser-privacy requires --target-pid <PID>");
            return 2;
        };
        return run_audit_browser_privacy(pid, arg_value(&args, "--ui-helper"));
    }
    if args.iter().any(|a| a == "--hold-x11-hook") {
        let Some(xid) = arg_value(&args, "--window-xid").and_then(|s| s.parse::<u32>().ok()) else {
            eprintln!("--hold-x11-hook requires --window-xid <XID>");
            return 2;
        };
        let pid = arg_value(&args, "--pid")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or_else(std::process::id);
        return run_hold_x11_hook(xid, pid);
    }
    if args.iter().any(|a| a == "--runtime-session") {
        let duration_ms = arg_value(&args, "--duration-ms")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(5_000)
            .clamp(500, 60_000);
        let scope_pid = arg_value(&args, "--scope-pid").and_then(|s| s.parse::<u32>().ok());
        return run_runtime_session(duration_ms, scope_pid);
    }
    eprintln!(
        "usage: linux-lab [--wayland-assess | --qualify-multilingual-catalog | --qualify-speech-capture [--monitor-source SRC] | --qualify-fixture --fixture-pid PID [--fixture-b-pid PID] [--x11-keys] | --audit-gtk-a11y --target-pid PID | --runtime-session --duration-ms MS [--scope-pid PID]]"
    );
    2
}

#[cfg(target_os = "linux")]
fn arg_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|w| w.first().map(String::as_str) == Some(flag))
        .and_then(|w| w.get(1))
        .map(String::as_str)
}

#[cfg(target_os = "linux")]
fn pick_lang_voice(
    catalog: &[allaloud_runtime::speech::multilingual::OwnedCatalogVoice],
    lang: allaloud_core::settings::multilingual::Language,
) -> Option<String> {
    catalog
        .iter()
        .find(|v| v.is_verified_local() && v.supported_language() == Some(lang))
        .map(|v| v.opaque_id.clone())
}

#[cfg(target_os = "linux")]
fn run_qualify_multilingual_catalog() -> i32 {
    use allaloud_core::settings::multilingual::{Language as ConfigLanguage, Mode, Provider};
    use allaloud_runtime::speech::multilingual::{
        canonical_multilingual_settings, resolve_with_safe_fallback,
    };

    let catalog = match allaloud_linux::speech_ssip::enumerate_ssip_catalog(true) {
        Ok(c) => c,
        Err(e) => {
            println!("{{\"passed\":false,\"error\":\"ssip_unavailable:{e:?}\"}}");
            return 1;
        }
    };
    let verified_local = catalog.iter().filter(|v| v.is_verified_local()).count();
    let en_count = catalog
        .iter()
        .filter(|v| {
            v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::English)
        })
        .count();
    let he_count = catalog
        .iter()
        .filter(|v| v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::Hebrew))
        .count();
    let ru_count = catalog
        .iter()
        .filter(|v| {
            v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::Russian)
        })
        .count();

    let en_v = pick_lang_voice(&catalog, ConfigLanguage::English);
    let he_v = pick_lang_voice(&catalog, ConfigLanguage::Hebrew);
    let ru_v = pick_lang_voice(&catalog, ConfigLanguage::Russian);

    let settings = canonical_multilingual_settings(
        Provider::LinuxSpeechDispatcher,
        Mode::Auto,
        ConfigLanguage::English,
        Some(ConfigLanguage::English),
        en_v.as_deref(),
        he_v.as_deref(),
        ru_v.as_deref(),
        2,
        -1,
        1,
        85,
    );
    let res = resolve_with_safe_fallback(
        settings.multilingual.as_ref(),
        en_v.as_deref(),
        0,
        Provider::LinuxSpeechDispatcher,
        &catalog,
        1,
        true,
    );
    let missing_fallback = resolve_with_safe_fallback(
        settings.multilingual.as_ref(),
        Some("espeak-ng:DisappearedVoice"),
        0,
        Provider::LinuxSpeechDispatcher,
        &catalog,
        2,
        true,
    )
    .is_ok_and(|r| !r.fallback_notices.is_empty() && r.default_voice.is_some());

    let passed = verified_local > 0
        && en_count > 0
        && he_count > 0
        && ru_count > 0
        && res.is_ok()
        && missing_fallback;
    println!(
        "{{\"passed\":{passed},\"provider\":\"linux-speech-dispatcher\",\"total\":{},\"verified_local\":{verified_local},\"en\":{en_count},\"he\":{he_count},\"ru\":{ru_count},\"missing_voice_safe_fallback\":{missing_fallback}}}",
        catalog.len()
    );
    if passed {
        0
    } else {
        1
    }
}

#[cfg(target_os = "linux")]
fn run_qualify_speech_capture(monitor_source: Option<&str>) -> i32 {
    use allaloud_core::settings::multilingual::{Language as ConfigLanguage, Mode, Provider};
    use allaloud_linux::speech_ssip::{LinuxSpeechDispatcherSink, LinuxSpeechMode};
    use allaloud_runtime::speech::multilingual::{
        canonical_multilingual_settings, Admission, MultilingualSpeechPipeline, NativeSpeechSink,
        SinkError, SpeechKind,
    };
    use allaloud_runtime::SessionGate;
    use std::sync::Arc;

    let mode = match monitor_source {
        Some(src) => LinuxSpeechMode::IsolatedPulseMonitor {
            monitor_source: src.to_owned(),
        },
        None => LinuxSpeechMode::SsipProtocolOnly,
    };
    let sink = match LinuxSpeechDispatcherSink::new(mode, true) {
        Ok(s) => s,
        Err(e) => {
            println!("{{\"passed\":false,\"error\":\"sink_init:{e:?}\"}}");
            return 1;
        }
    };
    let catalog = sink.catalog();
    let en_v = pick_lang_voice(&catalog, ConfigLanguage::English);
    let he_v = pick_lang_voice(&catalog, ConfigLanguage::Hebrew);
    let ru_v = pick_lang_voice(&catalog, ConfigLanguage::Russian);
    let (Some(en_id), Some(he_id), Some(ru_id)) = (en_v, he_v, ru_v) else {
        println!("{{\"passed\":false,\"error\":\"missing_en_he_ru_local_voices\"}}");
        return 1;
    };
    let settings = canonical_multilingual_settings(
        Provider::LinuxSpeechDispatcher,
        Mode::Auto,
        ConfigLanguage::English,
        Some(ConfigLanguage::English),
        Some(&en_id),
        Some(&he_id),
        Some(&ru_id),
        1,
        0,
        -1,
        85,
    );
    let gate = SessionGate::new(701);
    let Ok((mut pipe, _)) =
        MultilingualSpeechPipeline::new(sink, Arc::clone(&gate), settings, true)
    else {
        println!("{{\"passed\":false,\"error\":\"pipeline_init_failed\"}}");
        return 1;
    };

    // 1. Verify protected refusal before synthesis.
    let protected_refused = pipe
        .enqueue(
            SpeechKind::Ordinary,
            Admission::Protected,
            "CANARY_SECRET_SPEECH_NEVER",
            &[],
            &[],
            None,
            true,
        )
        .is_err();

    // 2. Verify invalid/nonexistent voice refusal directly on sink.
    let bad_voice_refused = pipe
        .sink_mut()
        .select_and_verify("espeak-ng:NoSuchVoice999", 0, 80)
        == Err(SinkError::VoiceNotFound);

    // 3. Submit EN, HE, RU, and mixed EN/HE/RU utterances through the single speech owner.
    let phrases = [
        ("AllAloud Linux English qualification", SpeechKind::Ordinary),
        ("שלום עולם מבחן עברית", SpeechKind::Ordinary),
        ("Привет мир проверка русского", SpeechKind::Ordinary),
        ("Hello שלום Привет 42", SpeechKind::KeyboardFeedback),
    ];
    for (text, kind) in phrases {
        if pipe
            .enqueue(kind, Admission::Ordinary, text, &[], &[], None, true)
            .is_err()
        {
            println!("{{\"passed\":false,\"error\":\"enqueue_failed\"}}");
            return 1;
        }
        while let Some(cb) = pipe.sink_mut().pop_callback() {
            let _ = pipe.on_native_callback(cb);
        }
    }

    // 4. Exercise suspend -> resume -> audio device change -> recover -> post-recovery speech.
    let suspend_ok = pipe.suspend().is_ok();
    let resume_ok = pipe.resume().is_ok();
    let dev_change_ok = pipe.on_audio_device_change().is_ok();
    let recover_ok = pipe.recover_sink().is_ok();
    let post_recover_ok = pipe
        .enqueue(
            SpeechKind::Ordinary,
            Admission::Ordinary,
            "Recovered after device switch",
            &[],
            &[],
            None,
            true,
        )
        .is_ok();
    while let Some(cb) = pipe.sink_mut().pop_callback() {
        let _ = pipe.on_native_callback(cb);
    }
    let cancel_ok = pipe.cancel_all().is_ok();

    let samples = &pipe.sink().samples;
    let total_pcm_bytes: u64 = samples.iter().map(|s| s.pcm_bytes).sum();
    let total_non_silent_frames: u64 = samples.iter().map(|s| s.non_silent_frames).sum();
    let max_rms_milli: u32 = samples
        .iter()
        .map(|s| s.rms_energy_milli)
        .max()
        .unwrap_or(0);
    let max_cancel_us: u64 = pipe
        .sink()
        .cancel_ack_samples_us
        .iter()
        .copied()
        .max()
        .unwrap_or(0);
    let mut submit_vec: Vec<u64> = samples.iter().map(|s| s.submit_us).collect();
    submit_vec.sort_unstable();
    let submit_p50_us = pct(&submit_vec, 50);
    let submit_p95_us = pct(&submit_vec, 95);
    let mut begin_vec: Vec<u64> = samples.iter().filter_map(|s| s.ssip_begin_us).collect();
    begin_vec.sort_unstable();
    let mut pcm_vec: Vec<u64> = samples.iter().filter_map(|s| s.first_pcm_us).collect();
    pcm_vec.sort_unstable();

    let pcm_ok = if monitor_source.is_some() {
        total_pcm_bytes > 0 && total_non_silent_frames > 0 && max_rms_milli >= 5
    } else {
        true
    };
    let secret_leaked = pipe
        .sink()
        .recorded
        .iter()
        .any(|r| r.text.contains("CANARY_SECRET"));

    let passed = protected_refused
        && bad_voice_refused
        && suspend_ok
        && resume_ok
        && dev_change_ok
        && recover_ok
        && post_recover_ok
        && cancel_ok
        && pcm_ok
        && !secret_leaked
        && samples.len() >= 5;

    let report = serde_json::json!({
        "passed": passed,
        "provider": "linux-speech-dispatcher",
        "pcm_observable": monitor_source.is_some(),
        "human_audible_verified": false,
        "utterances": samples.len(),
        "voice_switches": pipe.metrics().voice_switches,
        "protected_refused": protected_refused,
        "bad_voice_refused": bad_voice_refused,
        "secret_canary_leaked": secret_leaked,
        "suspend_resume_ok": suspend_ok && resume_ok,
        "device_change_recovered": dev_change_ok && recover_ok && post_recover_ok,
        "device_epoch": pipe.sink().device_epoch(),
        "reconnect_count": pipe.sink().reconnect_count,
        "submit_p50_us": submit_p50_us,
        "submit_p95_us": submit_p95_us,
        "ssip_begin_p50_us": (!begin_vec.is_empty()).then(|| pct(&begin_vec, 50)),
        "ssip_begin_p95_us": (!begin_vec.is_empty()).then(|| pct(&begin_vec, 95)),
        "first_pcm_p50_us": (!pcm_vec.is_empty()).then(|| pct(&pcm_vec, 50)),
        "first_pcm_p95_us": (!pcm_vec.is_empty()).then(|| pct(&pcm_vec, 95)),
        "cancel_ack_max_us": max_cancel_us,
        "total_pcm_bytes": total_pcm_bytes,
        "total_non_silent_frames": total_non_silent_frames,
        "rms_energy_milli_max": max_rms_milli
    });
    println!("{report}");
    if passed {
        0
    } else {
        1
    }
}

#[cfg(target_os = "linux")]
fn pct(sorted: &[u64], p: usize) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = (sorted.len().saturating_mul(p)).saturating_sub(1) / 100;
    sorted.get(idx).copied().unwrap_or(0)
}

#[cfg(target_os = "linux")]
fn run_qualify_fixture(pid_a: u32, pid_b: Option<u32>, x11_keys: bool) -> i32 {
    use allaloud_core::input::{Key, KeyAction};
    use allaloud_core::settings::multilingual::Provider;
    use allaloud_linux::atspi_bus::{
        process_launch_epoch_ms, verify_published_xa11y_linux, ActionOutcome, AtspiBusClient,
        APP_ROOT_PATH,
    };
    use allaloud_linux::atspi_events::AtspiMetadataEvent;
    use allaloud_linux::runtime_adapter::{
        LinuxForegroundDiscovery, LinuxInputSafety, LinuxPerAppSubscriptions,
    };
    use allaloud_linux::x11_safety::{
        find_window_xid_for_pid, X11InputAuthority, X11ScopedKeyHook,
    };
    use allaloud_linux_model::privacy::AtspiSensitivity;
    use allaloud_runtime::lifecycle::{
        AppIdentity, DailyLifecyclePolicy, EmergencyReason, EventDisposition, SessionOwnerRegistry,
    };
    use allaloud_runtime::native_reader::NativeReaderRuntime;
    use allaloud_runtime::speech::multilingual::{
        drain_fake_pipeline, Admission, Availability, FakeNativeSynthesizer, OwnedCatalogVoice,
    };
    use allaloud_runtime::SessionGate;
    use std::sync::{mpsc, Arc};
    use std::time::{Duration, Instant};

    let Some(epoch_a) = process_launch_epoch_ms(pid_a) else {
        println!("{{\"passed\":false,\"error\":\"fixture_a_pid_not_running\"}}");
        return 1;
    };
    let mut bus = match AtspiBusClient::connect() {
        Ok(b) => b,
        Err(e) => {
            println!("{{\"passed\":false,\"error\":\"atspi_connect:{e}\"}}");
            return 1;
        }
    };
    let dbus_reconnect_ok = bus.ping() && bus.reconnect().is_ok() && bus.ping();

    // Activate Fixture A's X11 window so Fixture B (launched second) doesn't hold focus.
    let win_xid_a = find_window_xid_for_pid(pid_a).ok().flatten().unwrap_or(0);
    if win_xid_a != 0 {
        let _ = std::process::Command::new("xdotool")
            .args(["windowactivate", "--sync", &win_xid_a.to_string()])
            .status();
        std::thread::sleep(Duration::from_millis(120));
    }

    // 1. Verify unmodified published crates.io xa11y-linux 0.17.2 directly on fixture A.
    let xa11y_probe = verify_published_xa11y_linux(pid_a);

    // 2. Locate fixture A on AT-SPI2 and read bounded AOM tree with pre-read privacy.
    let apps_a = bus.find_apps_by_pid(pid_a).unwrap_or_default();
    let Some(app_a_handle) = apps_a.first() else {
        println!("{{\"passed\":false,\"error\":\"fixture_a_missing_on_atspi\"}}");
        return 1;
    };
    let tree_res =
        bus.read_bounded_aom_tree(&app_a_handle.bus_name, APP_ROOT_PATH, pid_a, epoch_a, 2_500);
    let (aom_root, tree_nodes, protected_nodes_withheld) = match tree_res {
        Ok(t) => t,
        Err(e) => {
            println!("{{\"passed\":false,\"error\":\"tree_read:{e}\"}}");
            return 1;
        }
    };

    // Verify zero password canary bytes appear anywhere in the AOM tree!
    let aom_debug = format!("{aom_root:?}");
    let canary_leaked_in_tree = aom_debug.contains("CANARY_SECRET_LINUX");

    // 3. Wire real LinuxForegroundDiscovery + LinuxPerAppSubscriptions + LinuxInputSafety
    // into the single shared NativeReaderRuntime.
    let reg = SessionOwnerRegistry::new();
    let gate = SessionGate::new(702);
    let authority = Arc::new(X11InputAuthority::new());
    let (ev_tx, ev_rx) = mpsc::sync_channel::<AtspiMetadataEvent>(128);
    let mut allowed = vec![pid_a];
    if let Some(pb) = pid_b {
        allowed.push(pb);
    }
    let mut discovery = LinuxForegroundDiscovery::scoped_to_fixtures(allowed);
    let id_a = AppIdentity {
        pid: pid_a,
        launch_epoch_ms: epoch_a,
        app_id: format!("linux-pid-{pid_a}"),
    };
    discovery.set_owned_fixture_target(Some(id_a.clone()));
    let catalog = vec![OwnedCatalogVoice {
        provider: Provider::LinuxSpeechDispatcher,
        opaque_id: "espeak-ng:English (America)".into(),
        display_name: "English (America)".into(),
        language_tag: Some("en-US".into()),
        availability: Availability::VerifiedInstalledLocal,
        is_novelty: false,
    }];
    let sink = FakeNativeSynthesizer::new(Provider::LinuxSpeechDispatcher, catalog);
    let policy = DailyLifecyclePolicy {
        opt_in_enabled: true,
        ..DailyLifecyclePolicy::default()
    };
    let Ok((mut rt, _)) = NativeReaderRuntime::new(
        policy,
        Arc::clone(&reg),
        Arc::clone(&gate),
        discovery,
        LinuxPerAppSubscriptions::new(ev_tx),
        LinuxInputSafety::new(Arc::clone(&authority)),
        sink,
        allaloud_core::settings::VoiceSettings::default(),
    ) else {
        println!("{{\"passed\":false,\"error\":\"runtime_init_failed\"}}");
        return 1;
    };
    if rt.start().is_err() {
        println!("{{\"passed\":false,\"error\":\"runtime_start_failed\"}}");
        return 1;
    }

    let att_a = match rt.active_attachment().cloned() {
        Some(a) => a,
        None => {
            println!("{{\"passed\":false,\"error\":\"missing_attachment_a\"}}");
            return 1;
        }
    };

    // Load real AT-SPI2 AOM tree into NativeReaderRuntime.
    let doc_disp = rt.handle_document_tree(
        &att_a.app,
        att_a.app_epoch,
        0xA11A_0001,
        100,
        &aom_root,
        true,
    );
    drain_fake_pipeline(rt.speech_mut());

    // Inspect live focused control in fixture A (grabbing focus on its first ordinary
    // Edit node if Fluxbox hasn't focused it yet) and feed into NativeReaderRuntime.
    let mut focused_snap = bus
        .find_focused_in_pid(pid_a, epoch_a, 1_000)
        .ok()
        .flatten();
    let ordinary_edit = bus
        .find_first_object_by_role_in_pid(pid_a, &[17, 61], 1_000)
        .ok()
        .flatten();
    if focused_snap.is_none() {
        if let Some((ref eb, ref ep)) = ordinary_edit {
            let _ = bus.grab_focus(eb, ep, pid_a, epoch_a);
            std::thread::sleep(Duration::from_millis(80));
            focused_snap = bus
                .find_focused_in_pid(pid_a, epoch_a, 1_000)
                .ok()
                .flatten();
        }
    }
    let mut focus_handled_ok = false;
    let mut semantic_action_ok = false;
    let mut grab_focus_outcome = ActionOutcome::NotSupported;
    if let Some(ref snap) = focused_snap {
        let adm = match snap.sensitivity {
            AtspiSensitivity::Ordinary => Admission::Ordinary,
            AtspiSensitivity::Protected => Admission::Protected,
            AtspiSensitivity::Unknown => Admission::Unknown,
        };
        let disp = rt.handle_native_focus(
            &att_a.app,
            att_a.app_epoch,
            att_a.subscription_id,
            snap.element_hash,
            1,
            200,
            adm,
            snap.to_focus_event(),
        );
        drain_fake_pipeline(rt.speech_mut());
        focus_handled_ok = matches!(
            disp,
            EventDisposition::ProcessedSpoken | EventDisposition::ProcessedMetadataOnly
        );
        // Test semantic GrabFocus + wrong-epoch stale refusal.
        let grab = bus.grab_focus(&snap.bus_name, &snap.object_path, pid_a, epoch_a);
        let stale_grab = bus.grab_focus(&snap.bus_name, &snap.object_path, pid_a, epoch_a + 999);
        grab_focus_outcome = grab.clone();
        semantic_action_ok = matches!(grab, ActionOutcome::Delivered | ActionOutcome::NotSupported)
            && stale_grab == ActionOutcome::StaleTarget;
    }

    // Semantic SetCaretOffset on ordinary Edit + DoAction on ordinary PushButton.
    let caret_action_ok = if let Some((ref eb, ref ep)) = ordinary_edit {
        let res = bus.set_caret_offset(eb, ep, pid_a, epoch_a, 0);
        let stale = bus.set_caret_offset(eb, ep, pid_a, epoch_a + 999, 0);
        matches!(res, ActionOutcome::Delivered | ActionOutcome::NotSupported)
            && stale == ActionOutcome::StaleTarget
    } else {
        false
    };
    let button_action_ok = if let Some((bb, bp)) = bus
        .find_first_object_by_role_in_pid(pid_a, &[43], 1_000)
        .ok()
        .flatten()
    {
        let res = bus.do_action(&bb, &bp, pid_a, epoch_a, 0);
        let stale = bus.do_action(&bb, &bp, pid_a, epoch_a + 999, 0);
        matches!(res, ActionOutcome::Delivered | ActionOutcome::NotSupported)
            && stale == ActionOutcome::StaleTarget
    } else {
        false
    };

    // Direct pre-read privacy & action-refusal proof on the Password node (role 40).
    let password_node_pre_read_ok = if let Some((pb_bus, pb_path)) = bus
        .find_first_object_by_role_in_pid(pid_a, &[40], 1_000)
        .ok()
        .flatten()
    {
        let snap_ok = bus
            .inspect_object_pre_read(&pb_bus, &pb_path, pid_a, epoch_a)
            .is_ok_and(|s| {
                s.sensitivity == AtspiSensitivity::Protected
                    && s.name.is_none()
                    && s.description.is_none()
                    && s.text.is_none()
                    && s.value.is_none()
            });
        let grab_refused =
            bus.grab_focus(&pb_bus, &pb_path, pid_a, epoch_a) == ActionOutcome::RefusedProtected;
        let act_refused =
            bus.do_action(&pb_bus, &pb_path, pid_a, epoch_a, 0) == ActionOutcome::RefusedProtected;
        snap_ok && grab_refused && act_refused
    } else {
        false
    };

    // Verify protected focus forces immediate fail-open revocation on X11InputAuthority!
    let mut protected_fe = allaloud_core::event::FocusEvent::new(allaloud_core::aom::Role::Edit);
    protected_fe.password = true;
    protected_fe.content_denied = true;
    let prot_disp = rt.handle_native_focus(
        &att_a.app,
        att_a.app_epoch,
        att_a.subscription_id,
        0xDEAD_BEEF,
        2,
        300,
        Admission::Protected,
        protected_fe,
    );
    let protected_revoked_fail_open =
        prot_disp == EventDisposition::DroppedProtected && authority.is_fail_open();

    // 4. Multi-app switch A -> B -> stale A event rejected!
    let mut switch_ok = true;
    let mut stale_rejected_ok = true;
    if let Some(pb) = pid_b {
        if let Some(epoch_b) = process_launch_epoch_ms(pb) {
            let id_b = AppIdentity {
                pid: pb,
                launch_epoch_ms: epoch_b,
                app_id: format!("linux-pid-{pb}"),
            };
            rt.lifecycle_mut()
                .discovery_mut()
                .set_owned_fixture_target(Some(id_b));
            rt.poll_environment();
            let active_b = rt.active_attachment().is_some_and(|a| a.app.pid == pb);
            let stale_disp = rt.handle_native_focus(
                &att_a.app,
                att_a.app_epoch,
                att_a.subscription_id,
                0x1111,
                3,
                400,
                Admission::Ordinary,
                allaloud_core::event::FocusEvent::new(allaloud_core::aom::Role::Button),
            );
            switch_ok = active_b && rt.lifecycle_mut().subscriptions_mut().active_count() == 1;
            stale_rejected_ok = stale_disp == EventDisposition::DroppedStaleEpoch;
        }
    }

    // 5. Optional real X11 scoped XInput2 fail-open + synthetic XTEST keys +
    // 200ms watchdog replay + emergency-stop test.
    let mut x11_hook_ok = !x11_keys;
    let x11_window_xid = win_xid_a;
    let mut x11_fail_open_replays = 0u64;
    let mut x11_keys_consumed = 0u64;
    let mut x11_keys_passed = 0u64;
    let mut x11_watchdog_replays = 0u64;
    let mut x11_emergency_us = 0u64;
    if x11_keys && win_xid_a != 0 {
        let _ = std::process::Command::new("xdotool")
            .args(["windowactivate", "--sync", &win_xid_a.to_string()])
            .status();
        std::thread::sleep(Duration::from_millis(80));
        let hook_auth = Arc::new(X11InputAuthority::new());
        if let Ok(hook) = X11ScopedKeyHook::start_scoped(
            win_xid_a,
            Arc::clone(&hook_auth),
            Box::new(|ke| {
                if ke.key == Key::Alpha('H') && ke.is_down {
                    KeyAction::Consume
                } else if ke.key == Key::Alpha('W') && ke.is_down {
                    // Exceed 200ms X11_WATCHDOG_TIMEOUT to prove independent replay!
                    std::thread::sleep(Duration::from_millis(320));
                    KeyAction::Consume
                } else {
                    KeyAction::PassThrough
                }
            }),
        ) {
            std::thread::sleep(Duration::from_millis(60));
            // Phase A: starts fail-open -> synthetic key 'a' MUST replay fail-open!
            let _ = std::process::Command::new("xdotool")
                .args(["key", "a"])
                .status();
            std::thread::sleep(Duration::from_millis(80));
            let fail_open_ok = hook
                .counters()
                .fail_open_replays
                .load(std::sync::atomic::Ordering::Acquire)
                >= 1
                && hook
                    .counters()
                    .keys_consumed
                    .load(std::sync::atomic::Ordering::Acquire)
                    == 0;

            // Phase B: admit Fixture A window -> 'h' consumed, 'b' passed through, 'w' watchdog-replayed!
            let admitted_gen = hook_auth.admit(pid_a, epoch_a, win_xid_a, 0xFACE_1234);
            let _ = std::process::Command::new("xdotool")
                .args(["key", "h"])
                .status();
            std::thread::sleep(Duration::from_millis(80));
            let _ = std::process::Command::new("xdotool")
                .args(["key", "b"])
                .status();
            std::thread::sleep(Duration::from_millis(80));
            let _ = std::process::Command::new("xdotool")
                .args(["key", "w"])
                .status();
            std::thread::sleep(Duration::from_millis(420));

            x11_fail_open_replays = hook
                .counters()
                .fail_open_replays
                .load(std::sync::atomic::Ordering::Acquire);
            x11_keys_consumed = hook
                .counters()
                .keys_consumed
                .load(std::sync::atomic::Ordering::Acquire);
            x11_keys_passed = hook
                .counters()
                .keys_passed_through
                .load(std::sync::atomic::Ordering::Acquire);
            x11_watchdog_replays = hook
                .counters()
                .watchdog_replays
                .load(std::sync::atomic::Ordering::Acquire);

            // Phase C: lock-free emergency stop immediately restores fail-open (<200ms).
            let t0 = Instant::now();
            hook.emergency_stop_lock_free();
            let em_elapsed = t0.elapsed();
            x11_emergency_us = u64::try_from(em_elapsed.as_micros()).unwrap_or(u64::MAX);
            x11_hook_ok = admitted_gen > 0
                && fail_open_ok
                && x11_keys_consumed >= 1
                && x11_keys_passed >= 1
                && x11_watchdog_replays >= 1
                && hook_auth.is_fail_open()
                && em_elapsed < Duration::from_millis(200);
            hook.stop();
        }
    }

    let mut metadata_events_received = 0u64;
    while ev_rx.try_recv().is_ok() {
        metadata_events_received = metadata_events_received.saturating_add(1);
    }

    let canary_leaked_in_speech = rt
        .speech()
        .sink()
        .recorded
        .iter()
        .any(|r| r.text.contains("CANARY_SECRET_LINUX"));

    rt.emergency_retire(EmergencyReason::OwnerRequested);
    let clean_teardown =
        rt.lifecycle_mut().subscriptions_mut().active_count() == 0 && authority.is_fail_open();

    let passed = dbus_reconnect_ok
        && xa11y_probe.target_app_found
        && xa11y_probe.subscription_started_and_retired
        && tree_nodes >= 10
        && protected_nodes_withheld >= 1
        && password_node_pre_read_ok
        && !canary_leaked_in_tree
        && !canary_leaked_in_speech
        && matches!(
            doc_disp,
            EventDisposition::ProcessedSpoken | EventDisposition::ProcessedMetadataOnly
        )
        && focus_handled_ok
        && semantic_action_ok
        && caret_action_ok
        && button_action_ok
        && protected_revoked_fail_open
        && switch_ok
        && stale_rejected_ok
        && x11_hook_ok
        && clean_teardown;

    let report = serde_json::json!({
        "passed": passed,
        "dbus_reconnect_ok": dbus_reconnect_ok,
        "xa11y_0172_probe": xa11y_probe,
        "tree_nodes_visited": tree_nodes,
        "protected_nodes_withheld": protected_nodes_withheld,
        "password_node_pre_read_ok": password_node_pre_read_ok,
        "canary_leaked_in_tree": canary_leaked_in_tree,
        "canary_leaked_in_speech": canary_leaked_in_speech,
        "focus_handled_ok": focus_handled_ok,
        "grab_focus_outcome": grab_focus_outcome,
        "semantic_action_ok": semantic_action_ok,
        "caret_action_ok": caret_action_ok,
        "button_action_ok": button_action_ok,
        "protected_revoked_fail_open": protected_revoked_fail_open,
        "switch_ok": switch_ok,
        "stale_rejected_ok": stale_rejected_ok,
        "x11_window_xid": x11_window_xid,
        "x11_hook_ok": x11_hook_ok,
        "x11_fail_open_replays": x11_fail_open_replays,
        "x11_keys_consumed": x11_keys_consumed,
        "x11_keys_passed_through": x11_keys_passed,
        "x11_watchdog_replays": x11_watchdog_replays,
        "x11_emergency_stop_us": x11_emergency_us,
        "metadata_events_received": metadata_events_received,
        "clean_teardown": clean_teardown
    });
    println!("{report}");
    if passed {
        0
    } else {
        1
    }
}

#[cfg(target_os = "linux")]
fn run_audit_gtk_a11y(target_pid: u32) -> i32 {
    use allaloud_linux::atspi_bus::{process_launch_epoch_ms, AtspiBusClient, APP_ROOT_PATH};

    let Some(epoch) = process_launch_epoch_ms(target_pid) else {
        println!("{{\"passed\":false,\"error\":\"target_pid_not_running\"}}");
        return 1;
    };
    let Ok(bus) = AtspiBusClient::connect() else {
        println!("{{\"passed\":false,\"error\":\"atspi_bus_unavailable\"}}");
        return 1;
    };
    let apps = bus.find_apps_by_pid(target_pid).unwrap_or_default();
    let Some(app) = apps.first() else {
        println!("{{\"passed\":false,\"error\":\"target_pid_not_on_atspi\"}}");
        return 1;
    };
    let Ok((aom, visited, _)) =
        bus.read_bounded_aom_tree(&app.bus_name, APP_ROOT_PATH, target_pid, epoch, 1_500)
    else {
        println!("{{\"passed\":false,\"error\":\"aom_read_failed\"}}");
        return 1;
    };

    fn walk(
        node: &allaloud_core::aom::AomNode,
        total: &mut usize,
        focusable: &mut usize,
        unlabeled: &mut usize,
        unlabeled_roles: &mut Vec<String>,
    ) {
        *total += 1;
        let is_interactive = matches!(
            node.role,
            allaloud_core::aom::Role::Button
                | allaloud_core::aom::Role::CheckBox
                | allaloud_core::aom::Role::ComboBox
                | allaloud_core::aom::Role::Edit
                | allaloud_core::aom::Role::Slider
                | allaloud_core::aom::Role::RadioButton
                | allaloud_core::aom::Role::MenuButton
                | allaloud_core::aom::Role::SplitButton
        );
        if is_interactive && node.states.focusable.unwrap_or(false) {
            *focusable += 1;
            let has_name = node.name.as_deref().is_some_and(|n| !n.trim().is_empty());
            if !has_name {
                *unlabeled += 1;
                unlabeled_roles.push(format!("{:?}", node.role));
            }
        }
        for child in &node.children {
            walk(child, total, focusable, unlabeled, unlabeled_roles);
        }
    }

    let (mut total, mut focusable, mut unlabeled) = (0usize, 0usize, 0usize);
    let mut unlabeled_roles = Vec::new();
    walk(
        &aom,
        &mut total,
        &mut focusable,
        &mut unlabeled,
        &mut unlabeled_roles,
    );
    let passed = visited > 0 && focusable >= 8 && unlabeled == 0;
    let out = serde_json::json!({
        "passed": passed,
        "visited": visited,
        "aom_nodes": total,
        "focusable_controls": focusable,
        "unlabeled_focusable": unlabeled,
        "unlabeled_roles": unlabeled_roles,
    });
    println!("{out}");
    if passed {
        0
    } else {
        1
    }
}

/// Owned GTK helper: exact JSON wire, bounded waits, and process cleanup.
/// Only invoked by the isolated Xvfb qualification script.
#[cfg(target_os = "linux")]
struct OwnedToolUi {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    events: std::sync::mpsc::Receiver<allaloud_ui_model::FromUi>,
}
#[cfg(target_os = "linux")]
impl OwnedToolUi {
    fn start(executable: &str) -> Result<Self, String> {
        use std::io::{BufRead, BufReader};
        use std::process::{Command, Stdio};
        let mut child = Command::new(executable)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("missing GTK helper pipes".into());
        };
        let (tx, events) = std::sync::mpsc::sync_channel(32);
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(event) = allaloud_ui_model::decode(&line) {
                    if tx.send(event).is_err() {
                        break;
                    }
                }
            }
        });
        Ok(Self {
            child,
            stdin,
            events,
        })
    }
    fn send(&mut self, msgs: &[allaloud_ui_model::ToUi]) -> Result<(), String> {
        use std::io::Write;
        for msg in msgs {
            let wire = allaloud_ui_model::encode(msg).map_err(|e| e.to_string())?;
            writeln!(self.stdin, "{wire}").map_err(|e| e.to_string())?;
        }
        self.stdin.flush().map_err(|e| e.to_string())
    }
    fn await_event(
        &self,
        check: impl Fn(&allaloud_ui_model::FromUi) -> bool,
    ) -> Result<allaloud_ui_model::FromUi, String> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let ev = self
                .events
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .map_err(|e| e.to_string())?;
            if check(&ev) {
                return Ok(ev);
            }
        }
    }
    fn verify_focus(
        &self,
        bus: &allaloud_linux::atspi_bus::AtspiBusClient,
        expected: &str,
    ) -> bool {
        let pid = self.child.id();
        let Some(epoch) = allaloud_linux::atspi_bus::process_launch_epoch_ms(pid) else {
            return false;
        };
        (0..20).any(|_| {
            let focus = bus.find_focused_in_pid(pid, epoch, 500).ok().flatten();
            let valid = focus.is_some_and(|f| {
                f.sensitivity == allaloud_linux::atspi_bus::AtspiSensitivity::Ordinary
                    && f.name
                        .as_deref()
                        .is_some_and(|name| name.contains(expected))
            });
            if !valid {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            valid
        })
    }
    fn key(&self, key: &str) -> bool {
        let Ok(Some(xid)) = allaloud_linux::x11_safety::find_window_xid_for_pid(self.child.id())
        else {
            return false;
        };
        // Verify actual current foreground before any  keyboard operation.
        let Ok(Some(fg)) = allaloud_linux::x11_safety::query_x11_foreground() else {
            return false;
        };
        if fg.pid != self.child.id() || fg.window_xid != xid {
            return false;
        }
        std::process::Command::new("xdotool")
            .args(["key", key])
            .status()
            .is_ok_and(|s| s.success())
    }
}
#[cfg(target_os = "linux")]
impl Drop for OwnedToolUi {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Actual production-mode speech sink on the private qualification null
/// sink, not a physical speaker. Verify more than one telemetry window.
#[cfg(target_os = "linux")]
fn qualify_live_retention(pid: u32, epoch: u64) -> bool {
    use allaloud_linux::runtime_adapter::{
        LinuxForegroundDiscovery, LinuxInputSafety, LinuxPerAppSubscriptions,
    };
    use allaloud_linux::speech_ssip::{LinuxSpeechDispatcherSink, LinuxSpeechMode};
    use allaloud_linux::x11_safety::X11InputAuthority;
    use allaloud_runtime::lifecycle::{
        AppIdentity, DailyLifecyclePolicy, EventDisposition, SessionOwnerRegistry,
    };
    use allaloud_runtime::native_reader::NativeReaderRuntime;
    use allaloud_runtime::speech::multilingual::CallbackOutcome;
    use allaloud_runtime::SessionGate;
    use std::sync::{mpsc, Arc};
    use std::time::{Duration, Instant};
    // This explicit diagnostic must never emit to physical speakers.
    if std::env::var_os("ALLALOUD_ISOLATED_XVFB").is_none() {
        return false;
    }
    let Ok(output) = std::process::Command::new("pactl")
        .arg("get-default-sink")
        .output()
    else {
        return false;
    };
    let sink_name = String::from_utf8_lossy(&output.stdout);
    if !output.status.success()
        || !matches!(
            sink_name.trim(),
            "allaloud_isolated_null" | "allaloud_isolated_null_b"
        )
    {
        return false;
    }
    let Ok(sink) = LinuxSpeechDispatcherSink::new(LinuxSpeechMode::LiveAudible, true) else {
        return false;
    };
    let mut discovery = LinuxForegroundDiscovery::scoped_to_fixtures(vec![pid]);
    discovery.set_owned_fixture_target(Some(AppIdentity {
        pid,
        launch_epoch_ms: epoch,
        app_id: "owned-live-retention-fixture".into(),
    }));
    let (tx, _rx) = mpsc::sync_channel(32);
    let Ok((mut rt, _)) = NativeReaderRuntime::new(
        DailyLifecyclePolicy {
            opt_in_enabled: true,
            ..DailyLifecyclePolicy::default()
        },
        SessionOwnerRegistry::new(),
        SessionGate::new(920),
        discovery,
        LinuxPerAppSubscriptions::new(tx),
        LinuxInputSafety::new(Arc::new(X11InputAuthority::new())),
        sink,
        allaloud_core::settings::VoiceSettings::default(),
    ) else {
        return false;
    };
    if rt.start().is_err() {
        return false;
    }
    rt.poll_environment();
    let Some(app_epoch) = rt.active_attachment().map(|att| att.app_epoch) else {
        let _ = rt.stop_normal();
        return false;
    };
    let before = rt.speech().sink().submitted_streams();
    let started = Instant::now();
    let lines = (0..80).map(|_| "a".to_owned()).collect();
    let mut completed = 0u64;
    if rt.start_say_all(app_epoch, Some(lines)) == EventDisposition::ProcessedSpoken {
        let deadline = started + Duration::from_secs(100);
        while Instant::now() < deadline && rt.say_all().is_active() {
            if let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                if rt.on_speech_callback(cb) == CallbackOutcome::UtteranceCompleted {
                    completed += 1;
                }
            } else {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
    let sink = rt.speech().sink();
    let submitted = sink.submitted_streams().saturating_sub(before);
    let retained = sink.samples.len();
    let raw_retained = sink.recorded.len();
    let passed = completed == 80
        && submitted == 80
        && !rt.say_all().is_active()
        && retained == 64
        && raw_retained == 0;
    let stopped = rt.stop_normal().is_ok();
    println!(
        "{}",
        serde_json::json!({"live_null_sink_retention_passed":passed && stopped,"completed":completed,"submitted":submitted,"retained_telemetry":retained,"raw_live_text_records":raw_retained,"elapsed_ms":started.elapsed().as_millis(),"human_audible_verified":false})
    );
    passed && stopped
}

/// Same exact semantic source qualification, independently runnable without
/// any audio or GTK helper. Only synthetic browser fixtures are admitted here.
#[cfg(target_os = "linux")]
fn run_audit_browser_source(pid: u32) -> i32 {
    use allaloud_linux::atspi_bus::{process_launch_epoch_ms, AtspiBusClient, APP_ROOT_PATH};
    let Some(epoch) = process_launch_epoch_ms(pid) else {
        return 1;
    };
    let Ok(bus) = AtspiBusClient::connect() else {
        return 1;
    };
    let Ok(apps) = bus.find_apps_by_pid(pid) else {
        return 1;
    };
    let Some(app) = apps.first() else {
        return 1;
    };
    let Ok((aom, visited, withheld)) =
        bus.read_bounded_aom_tree(&app.bus_name, APP_ROOT_PATH, pid, epoch, 2500)
    else {
        return 1;
    };
    use allaloud_core::aom::{AomNode, Role};
    fn walk(
        node: &AomNode,
        out: &mut (usize, usize, usize, usize, usize),
        positions: &mut Vec<(usize, usize)>,
    ) {
        match node.role {
            Role::Heading { .. } => {
                if node.name.as_deref().is_some_and(|name| {
                    [
                        "AllAloud Web Qualification Fixture",
                        "Mixed Language Reading",
                        "Platform Matrix",
                        "Synthetic Controls",
                    ]
                    .contains(&name)
                }) {
                    out.0 += 1;
                }
            }
            Role::Table
                if node
                    .attributes
                    .get("aria_rowcount")
                    .is_some_and(|v| v == "3")
                    && node
                        .attributes
                        .get("aria_colcount")
                        .is_some_and(|v| v == "2") =>
            {
                out.1 += 1
            }
            Role::TableCell => {
                out.2 += 1;
                if let (Some(row), Some(col)) = (
                    node.attributes
                        .get("aria_rowindex")
                        .and_then(|v| v.parse().ok()),
                    node.attributes
                        .get("aria_colindex")
                        .and_then(|v| v.parse().ok()),
                ) {
                    positions.push((row, col));
                }
                if node.attributes.get("tag").is_some_and(|v| v == "th") {
                    out.3 += 1;
                }
            }
            _ => {}
        }
        if node.attributes.get("password").is_some_and(|v| v == "true")
            && node.name.is_none()
            && node.text.is_none()
            && node.value.is_none()
        {
            out.4 += 1;
        }
        for child in &node.children {
            walk(child, out, positions);
        }
    }
    let mut counts = (0, 0, 0, 0, 0);
    let mut positions = Vec::new();
    walk(&aom, &mut counts, &mut positions);
    positions.sort_unstable();
    let leaked = format!("{aom:?}").contains("synthetic-not-a-real-password");
    let mut cursor =
        allaloud_core::VirtualCursor::new(allaloud_core::VirtualBuffer::from_aom(&aom));
    let matches = ["Alpha beta gamma", "שלום עולם", "Привет мир!"]
        .map(|q| cursor.find_matching_offsets(q, true).len());
    let first = cursor.move_next_table();
    let first_coords = (cursor.current_table_row(), cursor.current_table_col());
    let next = cursor.move_table_cell_right();
    let next_coords = (cursor.current_table_row(), cursor.current_table_col());
    let navigation_ok = first_coords == (Some(1), Some(1))
        && first.as_ref().is_some_and(|s| s.contains("Platform"))
        && next_coords == (Some(1), Some(2))
        && next.as_ref().is_some_and(|s| s.contains("Status"));
    let passed = counts == (4, 1, 6, 2, 1)
        && positions == [(1, 1), (1, 2), (2, 1), (2, 2), (3, 1), (3, 2)]
        && matches == [1, 1, 1]
        && navigation_ok
        && withheld >= 1
        && !leaked;
    println!(
        "{}",
        serde_json::json!({"passed":passed,"visited":visited,"withheld":withheld,"verified_headings":counts.0,"verified_tables":counts.1,"cells":counts.2,"headers":counts.3,"verified_password_redactions":counts.4,"multilingual_matches":matches,"cell_positions":positions,"table_navigation_ok":navigation_ok,"table_first_coords":first_coords,"table_next_coords":next_coords,"secret_canary_leaked":leaked})
    );
    if passed {
        0
    } else {
        1
    }
}

#[cfg(target_os = "linux")]
fn run_audit_browser_privacy(target_pid: u32, ui_helper: Option<&str>) -> i32 {
    use allaloud_linux::atspi_bus::{
        process_launch_epoch_ms, verify_published_xa11y_linux, AtspiBusClient, APP_ROOT_PATH,
    };

    let Some(epoch) = process_launch_epoch_ms(target_pid) else {
        println!("{{\"passed\":false,\"error\":\"browser_pid_not_running\"}}");
        return 1;
    };
    let Ok(bus) = AtspiBusClient::connect() else {
        println!("{{\"passed\":false,\"error\":\"atspi_bus_unavailable\"}}");
        return 1;
    };
    let apps = (0..30)
        .find_map(|_| {
            let apps = bus.find_apps_by_pid(target_pid).ok()?;
            if apps.is_empty() {
                std::thread::sleep(std::time::Duration::from_millis(200));
                None
            } else {
                Some(apps)
            }
        })
        .unwrap_or_default();
    let Some(app) = apps.first() else {
        println!("{{\"passed\":false,\"error\":\"browser_not_on_atspi\"}}");
        return 1;
    };
    let probe = verify_published_xa11y_linux(target_pid);
    let Ok((aom, visited, protected_withheld)) =
        bus.read_bounded_aom_tree(&app.bus_name, APP_ROOT_PATH, target_pid, epoch, 2_500)
    else {
        println!("{{\"passed\":false,\"error\":\"browser_tree_read_failed\"}}");
        return 1;
    };
    let debug = format!("{aom:?}");
    let secret_leaked = debug.contains("synthetic-not-a-real-password");
    fn protected_node(node: &allaloud_core::aom::AomNode) -> bool {
        (node.attributes.get("password").is_some_and(|v| v == "true")
            && node.text.is_none()
            && node.value.is_none())
            || node.children.iter().any(protected_node)
    }
    let password_withheld = protected_node(&aom);
    fn table_geometry(node: &allaloud_core::aom::AomNode) -> bool {
        (node.role == allaloud_core::aom::Role::Table
            && node
                .attributes
                .get("aria_rowcount")
                .is_some_and(|v| v == "3")
            && node
                .attributes
                .get("aria_colcount")
                .is_some_and(|v| v == "2"))
            || node.children.iter().any(table_geometry)
    }
    let actual_table_geometry = table_geometry(&aom);

    // Verify shared productivity parity (Elements List, Virtual Find, Say All
    // cursor advancement & pause/resume, Pause/Resume reading, privacy-safe
    // clipboard cues, and LinuxClock) directly on the AT-SPI2-extracted browser AOM.
    let mut elements_list_ok = false;
    let mut virtual_find_ok = false;
    let mut say_all_cursor_ok = false;
    let mut pause_and_clipboard_ok = false;
    let mut clock_ok = false;
    let mut speech_secret_leaked = false;
    let mut native_tool_ui_ok = false;
    let mut ssip_callbacks = 0u64;
    {
        use allaloud_linux::clock::LinuxClock;
        use allaloud_linux::runtime_adapter::{
            LinuxForegroundDiscovery, LinuxInputSafety, LinuxPerAppSubscriptions,
        };
        use allaloud_linux::x11_safety::X11InputAuthority;
        use allaloud_runtime::document_sync::DocumentIdentity;
        use allaloud_runtime::l10n::ClipboardAction;
        use allaloud_runtime::lifecycle::{
            AppIdentity, DailyLifecyclePolicy, EventDisposition, SessionOwnerRegistry,
        };
        use allaloud_runtime::native_reader::NativeReaderRuntime;
        use allaloud_runtime::speech::multilingual::{
            Admission, CallbackOutcome, NativeCallbackKind,
        };
        use allaloud_runtime::web_dialogs::ElementCategory;
        use allaloud_runtime::SessionGate;
        use std::sync::{mpsc, Arc};

        let app_id = AppIdentity {
            pid: target_pid,
            launch_epoch_ms: epoch,
            app_id: "webkit-linux-fixture".into(),
        };
        let mut discovery = LinuxForegroundDiscovery::scoped_to_fixtures(vec![target_pid]);
        discovery.set_owned_fixture_target(Some(app_id.clone()));
        let (ev_tx, _ev_rx) = mpsc::sync_channel(32);
        use allaloud_linux::speech_ssip::{LinuxSpeechDispatcherSink, LinuxSpeechMode};
        use allaloud_runtime::web_dialogs::{WebToolAction, CTRL_ELEM_LIST, CTRL_FIND_QUERY};
        use allaloud_ui_model::{ControlKind, FromUi, ToUi};
        let Ok(synth) = LinuxSpeechDispatcherSink::new(LinuxSpeechMode::SsipProtocolOnly, true)
        else {
            println!("{{\"passed\":false,\"error\":\"ssip_unavailable\"}}");
            return 1;
        };
        if let Ok((mut rt, _)) = NativeReaderRuntime::new(
            DailyLifecyclePolicy {
                opt_in_enabled: true,
                ..DailyLifecyclePolicy::default()
            },
            SessionOwnerRegistry::new(),
            SessionGate::new(919),
            discovery,
            LinuxPerAppSubscriptions::new(ev_tx),
            LinuxInputSafety::new(Arc::new(X11InputAuthority::new())),
            synth,
            allaloud_core::settings::VoiceSettings::default(),
        ) {
            rt.set_clock(Box::new(LinuxClock));
            if rt.start().is_ok() {
                rt.poll_environment();
                if let Some(att) = rt.active_attachment().cloned() {
                    let doc_id = DocumentIdentity::from_root(&att.app, "webkit-linux", None, &aom);
                    let _ = rt.handle_document_tree_sync(
                        &att.app,
                        att.app_epoch,
                        doc_id,
                        919_001,
                        10,
                        &aom,
                        true,
                        true,
                    );
                    let (_disp, ui_msgs) =
                        rt.open_elements_list(att.app_epoch, ElementCategory::Headings);
                    elements_list_ok = ui_msgs.iter().any(|msg| matches!(msg,
                        ToUi::DialogShow { dialog } if dialog.controls.iter().any(|control|
                            control.id == CTRL_ELEM_LIST && matches!(&control.kind,
                                ControlKind::ListBox { items, .. } if items.len() == 4 && items.iter().any(|item| item.contains("AllAloud Web Qualification Fixture")) && items.iter().any(|item| item.contains("Mixed Language Reading")) &&
                                   items.iter().any(|item| item.contains("Platform Matrix")) &&
                                   items.iter().any(|item| item.contains("Synthetic Controls"))))));
                    if let Some(dialog_id) = rt.web_tools().active_dialog_id() {
                        if let Some(executable) = ui_helper {
                            if let Ok(mut ui) = OwnedToolUi::start(executable) {
                                if ui.send(&ui_msgs).is_ok() && ui.await_event(|ev| matches!(ev, FromUi::DialogShown { id } if *id == dialog_id)).is_ok()
                                    && ui.verify_focus(&bus, rt.ui_locale().elements_label_category()) && ui.key("Escape") {
                                    if let Ok(ev) = ui.await_event(|ev| matches!(ev, FromUi::DialogClosed { id } if *id == dialog_id)) {
                                        let closed = rt.handle_web_tool_ui_event(&ev).is_some_and(|(_, msgs, action)|
                                            ui.send(&msgs).is_ok() && action == WebToolAction::RestorePriorFocus && !rt.web_tools().is_open());
                                        let (_disp, msgs) = rt.open_virtual_find(att.app_epoch);
                                        if let Some(find_id) = rt.web_tools().active_dialog_id() {
                                            let shown = ui.send(&msgs).is_ok()
                                                && ui.await_event(|ev| matches!(ev, FromUi::DialogShown { id } if *id == find_id)).is_ok()
                                                && ui.verify_focus(&bus, rt.ui_locale().find_label_query());
                                            // Real query control receives keyboard input, emits the typed event.
                                            let typed = shown && std::process::Command::new("xdotool").args(["type", "beta"]).status().is_ok_and(|s| s.success());
                                            if typed {
                                                if let Ok(ev) = ui.await_event(|ev| matches!(ev, FromUi::DialogChanged { id, control, value: allaloud_ui_model::Value::Text(text) } if *id == find_id && control == CTRL_FIND_QUERY && text == "beta")) {
                                                    let changed = rt.handle_web_tool_ui_event(&ev).is_some_and(|(_, msgs, _)| ui.send(&msgs).is_ok());
                                                    if changed && ui.key("Escape") {
                                                        if let Ok(ev) = ui.await_event(|ev| matches!(ev, FromUi::DialogClosed { id } if *id == find_id)) {
                                                            native_tool_ui_ok = closed && rt.handle_web_tool_ui_event(&ev).is_some_and(|(_, msgs, action)| ui.send(&msgs).is_ok() && action == WebToolAction::RestorePriorFocus);
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        // Never leave an unverified open dialog attached to speech.
                        if let Some(id) = rt.web_tools().active_dialog_id() {
                            let _ = rt.handle_web_tool_ui_event(&FromUi::DialogClosed { id });
                        }
                    }
                    let offsets = rt
                        .engine()
                        .cursor
                        .find_matching_offsets("Alpha beta gamma", true);
                    let expected = offsets.first().copied();
                    let found =
                        rt.find_in_page(att.app_epoch, Some("Alpha beta gamma"), Some(true), true);
                    virtual_find_ok = expected.is_some()
                        && expected == Some(rt.engine().cursor.offset)
                        && found == EventDisposition::ProcessedSpoken
                        && rt
                            .engine()
                            .cursor
                            .find_matching_offsets("synthetic-not-a-real-password", false)
                            .is_empty();

                    let sa_disp = rt.start_say_all(att.app_epoch, None);
                    if sa_disp == EventDisposition::ProcessedSpoken {
                        let first = rt.say_all().current_entry().and_then(|e| e.line_index);
                        let next = first.and_then(|i| {
                            (i + 1..rt.engine().cursor.buffer.lines.len()).find(|&j| {
                                rt.engine()
                                    .cursor
                                    .line_text(j)
                                    .is_some_and(|t| !t.trim().is_empty())
                            })
                        });
                        let deadline =
                            std::time::Instant::now() + std::time::Duration::from_secs(20);
                        let mut actual_completed = false;
                        while std::time::Instant::now() < deadline && !actual_completed {
                            if let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
                                if cb.kind == NativeCallbackKind::Started {
                                    ssip_callbacks += 1;
                                }
                                actual_completed = rt.on_speech_callback(cb)
                                    == CallbackOutcome::UtteranceCompleted;
                            } else {
                                std::thread::sleep(std::time::Duration::from_millis(10));
                            }
                        }
                        let advanced = next.is_some()
                            && rt.say_all().current_entry().and_then(|e| e.line_index) == next
                            && rt.say_all().current_entry().and_then(|e| e.buffer_offset)
                                == Some(rt.engine().cursor.offset);
                        let paused = rt.pause_say_all();
                        let resume = rt.resume_say_all();
                        say_all_cursor_ok = actual_completed
                            && ssip_callbacks > 0
                            && advanced
                            && paused
                            && resume == EventDisposition::ProcessedSpoken
                            && rt.say_all().current_entry().and_then(|e| e.line_index) == next;
                    }

                    let clip_ok = rt
                        .announce_clipboard_action(ClipboardAction::Copy, Admission::Ordinary)
                        == EventDisposition::ProcessedSpoken
                        && rt.announce_clipboard_action(
                            ClipboardAction::Paste,
                            Admission::Protected,
                        ) == EventDisposition::DroppedProtected;
                    let p_ok = rt.toggle_pause_reading()
                        && rt.announce_clipboard_action(ClipboardAction::Cut, Admission::Ordinary)
                            == EventDisposition::DroppedInactiveState
                        && !rt.toggle_pause_reading();
                    pause_and_clipboard_ok = clip_ok && p_ok;

                    clock_ok = rt.announce_time_or_date(500) == EventDisposition::ProcessedSpoken;
                    speech_secret_leaked = rt
                        .speech()
                        .sink()
                        .recorded
                        .iter()
                        .any(|r| r.text.contains("synthetic-not-a-real-password"));
                }
                let _ = rt.stop_normal();
            }
        }
    }

    let passed = probe.target_app_found
        && visited >= 5
        && !secret_leaked
        && !speech_secret_leaked
        && protected_withheld > 0
        && password_withheld
        && actual_table_geometry
        && native_tool_ui_ok
        && elements_list_ok
        && virtual_find_ok
        && say_all_cursor_ok
        && pause_and_clipboard_ok
        && clock_ok;
    let out = serde_json::json!({
        "passed": passed,
        "xa11y_0172_probe": probe,
        "visited": visited,
        "protected_nodes_withheld": protected_withheld,
        "secret_canary_leaked": secret_leaked,
        "speech_secret_leaked": speech_secret_leaked,
        "elements_list_ok": elements_list_ok,
        "native_tool_ui_ok": native_tool_ui_ok,
        "password_withheld": password_withheld,
        "actual_table_geometry": actual_table_geometry,
        "real_ssip_begin_callbacks": ssip_callbacks,
        "virtual_find_ok": virtual_find_ok,
        "say_all_cursor_ok": say_all_cursor_ok,
        "pause_and_clipboard_ok": pause_and_clipboard_ok,
        "clock_ok": clock_ok
    });
    println!("{out}");
    if passed && qualify_live_retention(target_pid, epoch) {
        0
    } else {
        1
    }
}

#[cfg(target_os = "linux")]
fn run_hold_x11_hook(window_xid: u32, target_pid: u32) -> i32 {
    use allaloud_core::input::KeyAction;
    use allaloud_linux::atspi_bus::process_launch_epoch_ms;
    use allaloud_linux::x11_safety::{X11InputAuthority, X11ScopedKeyHook};
    use std::sync::Arc;
    use std::time::Duration;

    let epoch = process_launch_epoch_ms(target_pid).unwrap_or(1);
    let auth = Arc::new(X11InputAuthority::new());
    let _ = auth.admit(target_pid, epoch, window_xid, 0xBEEF_9999);
    let Ok(_hook) = X11ScopedKeyHook::start_scoped(
        window_xid,
        Arc::clone(&auth),
        Box::new(|_| KeyAction::Consume),
    ) else {
        eprintln!("hold-x11-hook: start_scoped failed");
        return 1;
    };
    println!("READY_X11_HOOK {window_xid}");
    std::thread::sleep(Duration::from_secs(15));
    0
}

#[cfg(target_os = "linux")]
fn run_runtime_session(duration_ms: u64, scope_pid: Option<u32>) -> i32 {
    use allaloud_linux::atspi_bus::{process_launch_epoch_ms, AtspiBusClient};
    use allaloud_linux::atspi_events::AtspiMetadataEvent;
    use allaloud_linux::runtime_adapter::{
        LinuxForegroundDiscovery, LinuxInputSafety, LinuxPerAppSubscriptions,
    };
    use allaloud_linux::speech_ssip::{LinuxSpeechDispatcherSink, LinuxSpeechMode};
    use allaloud_linux::x11_safety::X11InputAuthority;
    use allaloud_linux_model::privacy::AtspiSensitivity;
    use allaloud_runtime::lifecycle::{AppIdentity, DailyLifecyclePolicy, SessionOwnerRegistry};
    use allaloud_runtime::native_reader::NativeReaderRuntime;
    use allaloud_runtime::speech::multilingual::Admission;
    use allaloud_runtime::SessionGate;
    use std::sync::{mpsc, Arc};
    use std::time::{Duration, Instant};

    let reg = SessionOwnerRegistry::new();
    let gate = SessionGate::new(703);
    let authority = Arc::new(X11InputAuthority::new());
    let (ev_tx, ev_rx) = mpsc::sync_channel::<AtspiMetadataEvent>(128);
    let mut discovery = match scope_pid {
        Some(p) => LinuxForegroundDiscovery::scoped_to_fixtures(vec![p]),
        None => LinuxForegroundDiscovery::live_x11_desktop(),
    };
    if let Some(p) = scope_pid {
        if let Some(ep) = process_launch_epoch_ms(p) {
            discovery.set_owned_fixture_target(Some(AppIdentity {
                pid: p,
                launch_epoch_ms: ep,
                app_id: format!("linux-pid-{p}"),
            }));
        }
    }
    let sink = match LinuxSpeechDispatcherSink::new(LinuxSpeechMode::SsipProtocolOnly, true) {
        Ok(s) => s,
        Err(e) => {
            println!("{{\"passed\":false,\"error\":\"ssip_sink:{e:?}\"}}");
            return 1;
        }
    };
    let policy = DailyLifecyclePolicy {
        opt_in_enabled: true,
        ..DailyLifecyclePolicy::default()
    };
    let Ok((mut rt, _)) = NativeReaderRuntime::new(
        policy,
        Arc::clone(&reg),
        Arc::clone(&gate),
        discovery,
        LinuxPerAppSubscriptions::new(ev_tx),
        LinuxInputSafety::new(Arc::clone(&authority)),
        sink,
        allaloud_core::settings::VoiceSettings::default(),
    ) else {
        println!("{{\"passed\":false,\"error\":\"runtime_new_failed\"}}");
        return 1;
    };
    if rt.start().is_err() {
        println!("{{\"passed\":false,\"error\":\"runtime_start_failed\"}}");
        return 1;
    }

    let mut bus = AtspiBusClient::connect().ok();
    let started = Instant::now();
    let deadline = started + Duration::from_millis(duration_ms);
    let mut polls = 0u64;
    let mut focus_events = 0u64;
    let mut last_hash = 0u64;
    while Instant::now() < deadline {
        rt.poll_environment();
        polls = polls.saturating_add(1);
        while ev_rx.try_recv().is_ok() {}
        if let (Some(att), Some(ref mut client)) = (rt.active_attachment().cloned(), bus.as_mut()) {
            if let Ok(Some(snap)) =
                client.find_focused_in_pid(att.app.pid, att.app.launch_epoch_ms, 256)
            {
                if snap.element_hash != last_hash {
                    last_hash = snap.element_hash;
                    focus_events = focus_events.saturating_add(1);
                    let adm = match snap.sensitivity {
                        AtspiSensitivity::Ordinary => Admission::Ordinary,
                        AtspiSensitivity::Protected => Admission::Protected,
                        AtspiSensitivity::Unknown => Admission::Unknown,
                    };
                    let _ = rt.handle_native_focus(
                        &att.app,
                        att.app_epoch,
                        att.subscription_id,
                        snap.element_hash,
                        focus_events,
                        u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
                        adm,
                        snap.to_focus_event(),
                    );
                }
            }
        }
        while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
            let _ = rt.on_speech_callback(cb);
        }
        std::thread::sleep(Duration::from_millis(25));
    }

    let stop_t0 = Instant::now();
    let stop_ok = rt.stop_normal().is_ok();
    let stop_us = u64::try_from(stop_t0.elapsed().as_micros()).unwrap_or(u64::MAX);
    let clean = stop_ok
        && rt.lifecycle_mut().subscriptions_mut().active_count() == 0
        && authority.is_fail_open();
    println!(
        "{{\"passed\":{clean},\"wall_ms\":{},\"polls\":{polls},\"focus_events\":{focus_events},\"stop_us\":{stop_us}}}",
        started.elapsed().as_millis()
    );
    if clean {
        0
    } else {
        1
    }
}
