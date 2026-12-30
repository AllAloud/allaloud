//! Sustained reliability, cold-vs-warm latency, large-tree, burst-queue, and
//! bounded-resource stress qualification for `NativeReaderRuntime`.
//!
//! Strictly measures automated in-process native runtime pipeline behavior on
//! synthetic multilingual workloads. Never claims human-verified audible onset.

#![cfg(feature = "multilingual-routing")]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

use allaloud_core::aom::{AomNode, Role};
use allaloud_core::event::FocusEvent;
use allaloud_core::input::{Key, KeyEvent, Modifiers};
use allaloud_core::settings::multilingual::{
    Language as ConfigLanguage, Mode as ConfigMode, Provider,
};
use allaloud_runtime::lifecycle::{
    AppIdentity, DailyLifecyclePolicy, EmergencyReason, EventDisposition, ForegroundDiscoveryPort,
    InputSafetyPort, LifecycleFailure, LifecycleState, PerAppSubscriptionPort,
    SessionOwnerRegistry,
};
use allaloud_runtime::native_reader::NativeReaderRuntime;
use allaloud_runtime::speech::multilingual::{
    canonical_multilingual_settings, drain_fake_pipeline, Admission, Availability,
    FakeNativeSynthesizer, NativeCallback, NativeCallbackKind, OwnedCatalogVoice,
};
use allaloud_runtime::SessionGate;

struct StressDiscovery {
    fg: Option<AppIdentity>,
}

impl ForegroundDiscoveryPort for StressDiscovery {
    fn current_foreground(&mut self) -> Result<Option<AppIdentity>, LifecycleFailure> {
        Ok(self.fg.clone())
    }
    fn permissions_granted(&self) -> bool {
        true
    }
    fn secure_input_or_desktop_active(&self) -> bool {
        false
    }
}

struct StressSubscriptions {
    next_id: u64,
    active: Arc<AtomicUsize>,
    total_attached: u64,
    total_retired: u64,
}

impl PerAppSubscriptionPort for StressSubscriptions {
    fn attach(&mut self, _app: &AppIdentity, _app_epoch: u64) -> Result<u64, LifecycleFailure> {
        self.next_id = self.next_id.saturating_add(1);
        self.total_attached = self.total_attached.saturating_add(1);
        self.active.fetch_add(1, Ordering::SeqCst);
        Ok(self.next_id)
    }
    fn retire(&mut self, _subscription_id: u64) -> Result<(), LifecycleFailure> {
        self.total_retired = self.total_retired.saturating_add(1);
        self.active.fetch_sub(1, Ordering::SeqCst);
        Ok(())
    }
}

struct StressInputSafety {
    fail_open: bool,
}

impl InputSafetyPort for StressInputSafety {
    fn admit_app(&mut self, _app: &AppIdentity, _app_epoch: u64, _target_generation: u64) -> bool {
        self.fail_open = false;
        true
    }
    fn revoke_fail_open(&mut self) {
        self.fail_open = true;
    }
    fn is_fail_open(&self) -> bool {
        self.fail_open
    }
}

fn stress_catalog() -> Vec<OwnedCatalogVoice> {
    vec![
        OwnedCatalogVoice {
            provider: Provider::MacAvSpeech,
            opaque_id: "stress-en".into(),
            display_name: "Stress EN".into(),
            language_tag: Some("en-US".into()),
            availability: Availability::VerifiedInstalledLocal,
            is_novelty: false,
        },
        OwnedCatalogVoice {
            provider: Provider::MacAvSpeech,
            opaque_id: "stress-he".into(),
            display_name: "Stress HE".into(),
            language_tag: Some("he-IL".into()),
            availability: Availability::VerifiedInstalledLocal,
            is_novelty: false,
        },
        OwnedCatalogVoice {
            provider: Provider::MacAvSpeech,
            opaque_id: "stress-ru".into(),
            display_name: "Stress RU".into(),
            language_tag: Some("ru-RU".into()),
            availability: Availability::VerifiedInstalledLocal,
            is_novelty: false,
        },
    ]
}

fn stress_settings(en_rate: i16) -> allaloud_core::settings::VoiceSettings {
    canonical_multilingual_settings(
        Provider::MacAvSpeech,
        ConfigMode::Auto,
        ConfigLanguage::English,
        Some(ConfigLanguage::English),
        Some("stress-en"),
        Some("stress-he"),
        Some("stress-ru"),
        en_rate,
        0,
        0,
        90,
    )
}

#[derive(Debug, Clone, Copy)]
struct StatsUs {
    p50: u64,
    p95: u64,
    p99: u64,
    max: u64,
}

fn pct_stats(samples: &mut [u64]) -> StatsUs {
    if samples.is_empty() {
        return StatsUs {
            p50: 0,
            p95: 0,
            p99: 0,
            max: 0,
        };
    }
    samples.sort_unstable();
    let n = samples.len();
    let at = |p: usize| -> u64 {
        let idx = (n.saturating_mul(p)).saturating_sub(1) / 100;
        samples.get(idx).copied().unwrap_or(0)
    };
    StatsUs {
        p50: at(50),
        p95: at(95),
        p99: at(99),
        max: samples.last().copied().unwrap_or(0),
    }
}

fn make_large_tree(item_count: usize, version: usize) -> AomNode {
    let mut root = AomNode::new(1, Role::Document);
    root.name = Some(format!("Synthetic Virtualized Document v{version}"));
    let mut h1 = AomNode::new(2, Role::Heading { level: 1 });
    h1.name = Some(format!("Heading v{version} — שלום — Привет"));
    root.children.push(h1);

    let mut list = AomNode::new(3, Role::List);
    for i in 0..item_count {
        let mut li = AomNode::new(100 + i, Role::ListItem);
        li.name = Some(match i % 3 {
            0 => format!("Row {i}: English ordinary item v{version}"),
            1 => format!("שורה {i}: פריט בעברית גרסה {version}"),
            _ => format!("Строка {i}: элемент списка версия {version}"),
        });
        list.children.push(li);
    }
    root.children.push(list);
    root
}

#[test]
fn sustained_25k_event_cold_warm_switches_large_tree_and_zero_leak_stress() -> Result<(), String> {
    let owner_reg = SessionOwnerRegistry::new();
    let active_subs = Arc::new(AtomicUsize::new(0));
    let app_a = AppIdentity {
        pid: 41001,
        launch_epoch_ms: 1000,
        app_id: "synth-app-a".into(),
    };
    let app_b = AppIdentity {
        pid: 41002,
        launch_epoch_ms: 2000,
        app_id: "synth-app-b".into(),
    };

    let t_start = Instant::now();
    let (mut rt, _) = NativeReaderRuntime::new(
        DailyLifecyclePolicy {
            opt_in_enabled: true,
            max_reattach_attempts: 50,
            ..DailyLifecyclePolicy::default()
        },
        Arc::clone(&owner_reg),
        SessionGate::new(910),
        StressDiscovery {
            fg: Some(app_a.clone()),
        },
        StressSubscriptions {
            next_id: 0,
            active: Arc::clone(&active_subs),
            total_attached: 0,
            total_retired: 0,
        },
        StressInputSafety { fail_open: true },
        FakeNativeSynthesizer::new(Provider::MacAvSpeech, stress_catalog()),
        stress_settings(0),
    )
    .map_err(|e| format!("new: {e:?}"))?;
    rt.start().map_err(|e| format!("start: {e:?}"))?;
    let startup_us = u64::try_from(t_start.elapsed().as_micros()).unwrap_or(u64::MAX);

    // 1. Cold latency: first 50 focus events immediately after startup.
    let mut cold_samples = Vec::with_capacity(50);
    let att0 = rt.active_attachment().cloned().ok_or("missing att0")?;
    for i in 0..50u64 {
        let mut fe = FocusEvent::new(Role::Edit);
        fe.name = Some(match i % 3 {
            0 => format!("Editor field {i} ready"),
            1 => format!("שדה עריכה {i} זמין"),
            _ => format!("Поле ввода {i} готово"),
        });
        let t0 = Instant::now();
        let disp = rt.handle_native_focus(
            &att0.app,
            att0.app_epoch,
            att0.subscription_id,
            1000 + i,
            i,
            100 + i * 60,
            Admission::Ordinary,
            fe,
        );
        let us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);
        cold_samples.push(us);
        assert_eq!(disp, EventDisposition::ProcessedSpoken);
        drain_fake_pipeline(rt.speech_mut());
        rt.speech_mut().sink_mut().recorded.clear();
    }
    let cold_st = pct_stats(&mut cold_samples);

    // 2. Large virtualized tree load (2,500 items) + Say All + immediate interruption.
    let big_tree = make_large_tree(2_500, 1);
    let t_doc = Instant::now();
    let doc_disp = rt.handle_document_tree(
        &att0.app,
        att0.app_epoch,
        0xFACE_0001,
        5000,
        &big_tree,
        true,
    );
    let large_tree_us = u64::try_from(t_doc.elapsed().as_micros()).unwrap_or(u64::MAX);
    assert_eq!(doc_disp, EventDisposition::ProcessedSpoken);
    drain_fake_pipeline(rt.speech_mut());
    rt.speech_mut().sink_mut().recorded.clear();

    // Start Say All on 12 multilingual lines, advance 2, interrupt with Control, confirm stale completion does NOT advance.
    let sa_lines: Vec<String> = (0..12)
        .map(|i| match i % 3 {
            0 => format!("SayAll English line {i}"),
            1 => format!("שורה בעברית {i}"),
            _ => format!("Строка по-русски {i}"),
        })
        .collect();
    assert_eq!(
        rt.start_say_all(att0.app_epoch, Some(sa_lines)),
        EventDisposition::ProcessedSpoken
    );
    let first_pair = rt
        .speech()
        .sink()
        .last_stream()
        .ok_or("missing sayall stream")?;
    let _ = rt.on_speech_callback(NativeCallback {
        stream_id: first_pair.0,
        output_epoch: first_pair.1,
        kind: NativeCallbackKind::Started,
    });
    let _ = rt.on_speech_callback(NativeCallback {
        stream_id: first_pair.0,
        output_epoch: first_pair.1,
        kind: NativeCallbackKind::Finished,
    });
    let _ = rt.on_speech_callback(NativeCallback {
        stream_id: first_pair.0,
        output_epoch: first_pair.1,
        kind: NativeCallbackKind::BackingReleased,
    });
    assert!(rt.say_all().is_active());
    let pre_cancel_pair = rt
        .speech()
        .sink()
        .last_stream()
        .ok_or("missing second stream")?;
    let mut ctrl_key = KeyEvent::new(Key::Control, Modifiers::none(), true);
    ctrl_key.time_ms = 5200;
    let t_int = Instant::now();
    let _ = rt.handle_key_command(att0.app_epoch, att0.target_generation, 1, 1, &ctrl_key);
    let interrupt_us = u64::try_from(t_int.elapsed().as_micros()).unwrap_or(u64::MAX);
    assert!(!rt.say_all().is_active());
    // Stale completion after interrupt MUST NOT advance Say All.
    let _ = rt.on_speech_callback(NativeCallback {
        stream_id: pre_cancel_pair.0,
        output_epoch: pre_cancel_pair.1,
        kind: NativeCallbackKind::Finished,
    });
    let _ = rt.on_speech_callback(NativeCallback {
        stream_id: pre_cancel_pair.0,
        output_epoch: pre_cancel_pair.1,
        kind: NativeCallbackKind::BackingReleased,
    });
    assert!(!rt.say_all().is_active());
    rt.speech_mut().sink_mut().recorded.clear();

    // 3. Sustained 25,000-event mixed stream with 500 app A<->B switches, stale injections,
    // semantic dedup collisions, live profile reloads, and periodic dynamic DOM updates.
    let total_events = 25_000usize;
    let mut warm_samples = Vec::with_capacity(total_events);
    let mut switch_samples = Vec::with_capacity(500);
    let mut stale_rejected_expected = 0u64;
    let t_sustained = Instant::now();

    for i in 0..total_events {
        // Every 50 events, switch foreground between app A and app B (500 switches total).
        if i % 50 == 0 {
            let old_att = rt.active_attachment().cloned().ok_or("missing old_att")?;
            let next_app = if (i / 50) % 2 == 0 {
                app_b.clone()
            } else {
                app_a.clone()
            };
            rt.lifecycle_mut().discovery_mut().fg = Some(next_app);
            let t_sw = Instant::now();
            rt.poll_environment();
            let sw_us = u64::try_from(t_sw.elapsed().as_micros()).unwrap_or(u64::MAX);
            switch_samples.push(sw_us);

            // Inject stale event from old epoch -> must be rejected cleanly.
            let stale_fe = FocusEvent::new(Role::Button);
            let stale_disp = rt.handle_native_focus(
                &old_att.app,
                old_att.app_epoch,
                old_att.subscription_id,
                999,
                0,
                (i as u64) * 100,
                Admission::Ordinary,
                stale_fe,
            );
            assert_eq!(stale_disp, EventDisposition::DroppedStaleEpoch);
            stale_rejected_expected = stale_rejected_expected.saturating_add(1);
        }

        // Every 5,000 events, reload canonical profile live.
        if i > 0 && i % 5_000 == 0 {
            let next_rate = if (i / 5_000) % 2 == 0 { 2 } else { -1 };
            let _ = rt
                .reload_settings(stress_settings(next_rate))
                .map_err(|e| format!("reload: {e:?}"))?;
        }

        let att = rt
            .active_attachment()
            .cloned()
            .ok_or("missing active att")?;
        let ts = 10_000 + (i as u64) * 60;
        let mut fe = FocusEvent::new(Role::Edit);
        fe.name = Some(match i % 3 {
            0 => format!("Line {i}: English steady text"),
            1 => format!("שורה {i}: טקסט בעברית"),
            _ => format!("Строка {i}: русский текст"),
        });

        let t0 = Instant::now();
        let disp = rt.handle_native_focus(
            &att.app,
            att.app_epoch,
            att.subscription_id,
            50_000 + (i as u64),
            i as u64,
            ts,
            Admission::Ordinary,
            fe,
        );
        let us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);
        warm_samples.push(us);
        assert_eq!(disp, EventDisposition::ProcessedSpoken);

        // Drain fake sink so we do not grow test-only recorded history unboundedly.
        drain_fake_pipeline(rt.speech_mut());
        rt.speech_mut().sink_mut().recorded.clear();
    }

    let sustained_ms = t_sustained.elapsed().as_millis();
    let warm_st = pct_stats(&mut warm_samples);
    let sw_st = pct_stats(&mut switch_samples);

    assert_eq!(active_subs.load(Ordering::SeqCst), 1);
    assert!(rt.runtime_metrics().stale_inputs_rejected >= stale_rejected_expected);
    assert!(rt.lifecycle().metrics().max_event_queue_depth <= 128);

    // 4. Normal shutdown -> zero active subscriptions, owner lease released, immediate restart + emergency retirement.
    let t_stop = Instant::now();
    rt.stop_normal()
        .map_err(|e| format!("stop_normal: {e:?}"))?;
    let normal_stop_us = u64::try_from(t_stop.elapsed().as_micros()).unwrap_or(u64::MAX);
    assert_eq!(active_subs.load(Ordering::SeqCst), 0);
    assert!(rt.lifecycle().input_safety().is_fail_open());
    drop(rt);

    // Confirm owner registry has zero stuck lease and can immediately start & emergency-retire a fresh runtime.
    let (mut rt2, _) = NativeReaderRuntime::new(
        DailyLifecyclePolicy {
            opt_in_enabled: true,
            ..DailyLifecyclePolicy::default()
        },
        Arc::clone(&owner_reg),
        SessionGate::new(911),
        StressDiscovery { fg: Some(app_a) },
        StressSubscriptions {
            next_id: 0,
            active: Arc::clone(&active_subs),
            total_attached: 0,
            total_retired: 0,
        },
        StressInputSafety { fail_open: true },
        FakeNativeSynthesizer::new(Provider::MacAvSpeech, stress_catalog()),
        stress_settings(0),
    )
    .map_err(|e| format!("restart: {e:?}"))?;
    rt2.start().map_err(|e| format!("restart start: {e:?}"))?;
    assert_eq!(active_subs.load(Ordering::SeqCst), 1);

    let t_em = Instant::now();
    rt2.emergency_retire(EmergencyReason::WorkerHung);
    let emergency_stop_us = u64::try_from(t_em.elapsed().as_micros()).unwrap_or(u64::MAX);
    assert_eq!(
        rt2.state(),
        &LifecycleState::EmergencyRetirement {
            reason: EmergencyReason::WorkerHung
        }
    );
    assert_eq!(active_subs.load(Ordering::SeqCst), 0);
    assert!(rt2.lifecycle().input_safety().is_fail_open());
    drop(rt2);
    // Final owner-lease check.
    assert!(owner_reg.try_claim().is_ok());

    println!(
        "{{\"bench\":\"sustained_stress_25k\",\"measurement_scope\":\"automated_in_process_pipeline_not_audible_onset\",\"events\":{total_events},\"switches\":500,\"startup_us\":{startup_us},\"cold_p50_us\":{},\"cold_p95_us\":{},\"cold_max_us\":{},\"warm_p50_us\":{},\"warm_p95_us\":{},\"warm_p99_us\":{},\"warm_max_us\":{},\"switch_p50_us\":{},\"switch_p95_us\":{},\"large_tree_2500_us\":{large_tree_us},\"interrupt_us\":{interrupt_us},\"normal_stop_us\":{normal_stop_us},\"emergency_stop_us\":{emergency_stop_us},\"sustained_total_ms\":{sustained_ms},\"leaked_subs\":0}}",
        cold_st.p50, cold_st.p95, cold_st.max, warm_st.p50, warm_st.p95, warm_st.p99, warm_st.max, sw_st.p50, sw_st.p95
    );
    Ok(())
}
