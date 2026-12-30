//! Reproducible automated performance and reliability qualification for
//! AllAloud's integrated event -> multilingual speech plan -> bounded queue ->
//! app-switching lifecycle pipeline.
//!
//! Strictly measures automated in-process pipeline latency and bounded-resource
//! behavior on synthetic EN/HE/RU workloads. Does NOT claim or substitute for
//! human-confirmed audible speech onset latency.

#![cfg(feature = "multilingual-routing")]

use std::time::Instant;

use allaloud_core::settings::multilingual::{
    Language as ConfigLanguage, Mode as ConfigMode, Provider,
};
use allaloud_runtime::lifecycle::{
    AppIdentity, DailyLifecyclePolicy, DailySessionLifecycle, EventPrivacyClass, EventSource,
    ForegroundDiscoveryPort, IncomingAppEvent, IncomingKeySignal, InputSafetyPort, KeySignalKind,
    LifecycleEventKind, LifecycleFailure, PerAppSubscriptionPort, SessionOwnerRegistry,
};
use allaloud_runtime::speech::multilingual::{
    canonical_multilingual_settings, drain_fake_pipeline, Admission, Availability,
    FakeNativeSynthesizer, Hint, Language, Literal, MultilingualSpeechPipeline, NativeCallback,
    NativeCallbackKind, OwnedCatalogVoice, Provenance, SpeechKind,
};
use allaloud_runtime::SessionGate;

struct BenchDiscovery {
    fg: Option<AppIdentity>,
}

impl ForegroundDiscoveryPort for BenchDiscovery {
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

struct BenchSubscriptions {
    next_id: u64,
    active_count: usize,
}

impl PerAppSubscriptionPort for BenchSubscriptions {
    fn attach(&mut self, _app: &AppIdentity, _app_epoch: u64) -> Result<u64, LifecycleFailure> {
        self.next_id = self.next_id.saturating_add(1);
        self.active_count = self.active_count.saturating_add(1);
        Ok(self.next_id)
    }
    fn retire(&mut self, _subscription_id: u64) -> Result<(), LifecycleFailure> {
        self.active_count = self.active_count.saturating_sub(1);
        Ok(())
    }
}

struct BenchInputSafety {
    fail_open: bool,
}

impl InputSafetyPort for BenchInputSafety {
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

fn bench_catalog() -> Vec<OwnedCatalogVoice> {
    vec![
        OwnedCatalogVoice {
            provider: Provider::MacAvSpeech,
            opaque_id: "bench-en".into(),
            display_name: "Bench EN".into(),
            language_tag: Some("en-US".into()),
            availability: Availability::VerifiedInstalledLocal,
            is_novelty: false,
        },
        OwnedCatalogVoice {
            provider: Provider::MacAvSpeech,
            opaque_id: "bench-he".into(),
            display_name: "Bench HE".into(),
            language_tag: Some("he-IL".into()),
            availability: Availability::VerifiedInstalledLocal,
            is_novelty: false,
        },
        OwnedCatalogVoice {
            provider: Provider::MacAvSpeech,
            opaque_id: "bench-ru".into(),
            display_name: "Bench RU".into(),
            language_tag: Some("ru-RU".into()),
            availability: Availability::VerifiedInstalledLocal,
            is_novelty: false,
        },
    ]
}

fn bench_settings() -> allaloud_core::settings::VoiceSettings {
    canonical_multilingual_settings(
        Provider::MacAvSpeech,
        ConfigMode::Auto,
        ConfigLanguage::English,
        Some(ConfigLanguage::English),
        Some("bench-en"),
        Some("bench-he"),
        Some("bench-ru"),
        1,
        -1,
        0,
        85,
    )
}

#[derive(Debug, Clone, Copy)]
struct MicroStats {
    p50_us: u64,
    p95_us: u64,
    p99_us: u64,
    max_us: u64,
}

fn summarize_us(samples: &mut [u64]) -> MicroStats {
    if samples.is_empty() {
        return MicroStats {
            p50_us: 0,
            p95_us: 0,
            p99_us: 0,
            max_us: 0,
        };
    }
    samples.sort_unstable();
    let n = samples.len();
    let at = |pct: usize| -> u64 {
        let idx = (n.saturating_mul(pct)).saturating_sub(1) / 100;
        samples.get(idx).copied().unwrap_or(0)
    };
    MicroStats {
        p50_us: at(50),
        p95_us: at(95),
        p99_us: at(99),
        max_us: samples.last().copied().unwrap_or(0),
    }
}

fn make_lifecycle() -> Result<
    DailySessionLifecycle<
        BenchDiscovery,
        BenchSubscriptions,
        BenchInputSafety,
        FakeNativeSynthesizer,
    >,
    String,
> {
    let reg = SessionOwnerRegistry::new();
    let gate = SessionGate::new(500);
    let sink = FakeNativeSynthesizer::new(Provider::MacAvSpeech, bench_catalog());
    let policy = DailyLifecyclePolicy {
        opt_in_enabled: true,
        max_reattach_attempts: 100,
        ..DailyLifecyclePolicy::default()
    };
    let app = AppIdentity {
        pid: 1001,
        launch_epoch_ms: 10_000,
        app_id: "synth-editor".into(),
    };
    let (mut lc, _) = DailySessionLifecycle::new(
        policy,
        reg,
        gate,
        BenchDiscovery { fg: Some(app) },
        BenchSubscriptions {
            next_id: 0,
            active_count: 0,
        },
        BenchInputSafety { fail_open: true },
        sink,
        bench_settings(),
    )
    .map_err(|e| format!("{e:?}"))?;
    lc.start().map_err(|e| format!("{e:?}"))?;
    Ok(lc)
}

#[test]
fn performance_and_reliability_qualification_suite() -> Result<(), String> {
    // 1. Accessibility event -> normalized event -> speech plan -> accepted queue (2,000 events)
    {
        let mut lc = make_lifecycle()?;
        let att = lc.active_attachment().cloned().ok_or("missing att")?;
        let workload = 2_000usize;
        let mut samples = Vec::with_capacity(workload);
        let t_all = Instant::now();
        for i in 0..workload {
            let seq = (i as u64) + 1;
            let text = match i % 3 {
                0 => "Heading 2: Release notes 2026-12-29 — English ordinary control.",
                1 => "שלום עולם: פריט תפריט 42, נבחר. Status ready.",
                _ => "Привет мир! Строка 7: текст для проверки маршрутизации.",
            };
            let t0 = Instant::now();
            let _ = lc.enqueue_event_nonblocking(IncomingAppEvent {
                source: EventSource::NativeGuardedAdapter,
                privacy_class: EventPrivacyClass::ContentBearing,
                admission: Admission::Ordinary,
                app: att.app.clone(),
                app_epoch: att.app_epoch,
                subscription_id: att.subscription_id,
                source_seq: seq,
                timestamp_ms: seq * 100,
                kind: LifecycleEventKind::FocusChanged,
                target_fingerprint: seq,
                content_fingerprint: seq,
                announcement: Some(text.to_owned()),
                interrupt: true,
            });
            let _ = lc.step_once();
            let us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);
            samples.push(us);
            drain_fake_pipeline(lc.speech_mut());
            lc.speech_mut().sink_mut().recorded.clear();
        }
        let total_ms = t_all.elapsed().as_millis();
        let st = summarize_us(&mut samples);
        assert_eq!(lc.metrics().events_processed, workload as u64);
        assert!(lc.metrics().max_event_queue_depth <= 128);
        println!(
            "{{\"bench\":\"event_to_plan_queue\",\"measurement_scope\":\"automated_in_process_pipeline_not_audible_onset\",\"workload\":{workload},\"p50_us\":{},\"p95_us\":{},\"p99_us\":{},\"max_us\":{},\"total_ms\":{total_ms},\"max_queue_depth\":{},\"dropped\":{}}}",
            st.p50_us, st.p95_us, st.p99_us, st.max_us, lc.metrics().max_event_queue_depth, lc.metrics().events_dropped_overflow
        );
    }

    // 2. Mixed-language text routing and segmentation (1,500 complex EN/HE/RU utterances with hints/literals)
    {
        let gate = SessionGate::new(501);
        let sink = FakeNativeSynthesizer::new(Provider::MacAvSpeech, bench_catalog());
        let (mut pipe, _) = MultilingualSpeechPipeline::new(sink, gate, bench_settings(), true)
            .map_err(|e| format!("{e:?}"))?;
        let workload = 1_500usize;
        let sample_doc =
            "Section 3.1: English intro (2026) — שלום עולם A😀e\u{0301} — Привет мир! End of item.";
        let literals = [Literal {
            start_utf8: 0,
            end_utf8: 12,
        }];
        let mut samples = Vec::with_capacity(workload);
        let t_all = Instant::now();
        for _ in 0..workload {
            let rev = pipe.advance_source_revision();
            let hints = [Hint {
                start_utf8: 0,
                end_utf8: 12,
                lang: Language::En,
                provenance: Provenance::Exact,
                revision: rev,
            }];
            let t0 = Instant::now();
            let _ = pipe
                .enqueue(
                    SpeechKind::Document,
                    Admission::Ordinary,
                    sample_doc,
                    &hints,
                    &literals,
                    None,
                    true,
                )
                .map_err(|e| format!("{e:?}"))?;
            drain_fake_pipeline(&mut pipe);
            let us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);
            samples.push(us);
            let reconstructed: String = pipe
                .sink()
                .recorded
                .iter()
                .map(|r| r.text.as_str())
                .collect();
            assert_eq!(reconstructed, sample_doc);
            pipe.sink_mut().recorded.clear();
        }
        let total_ms = t_all.elapsed().as_millis();
        let st = summarize_us(&mut samples);
        println!(
            "{{\"bench\":\"mixed_language_routing\",\"measurement_scope\":\"automated_in_process_pipeline_not_audible_onset\",\"workload\":{workload},\"p50_us\":{},\"p95_us\":{},\"p99_us\":{},\"max_us\":{},\"total_ms\":{total_ms},\"voice_switches\":{}}}",
            st.p50_us, st.p95_us, st.p99_us, st.max_us, pipe.metrics().voice_switches
        );
    }

    // 3. Keyboard feedback, rapid focus changes, and interruption + stale callback rejection (2,000 cycles)
    {
        let mut lc = make_lifecycle()?;
        let att = lc.active_attachment().cloned().ok_or("missing att")?;
        let workload = 2_000usize;
        let mut samples = Vec::with_capacity(workload);
        let t_all = Instant::now();
        for i in 0..workload {
            let seq = (i as u64) + 1;
            let t0 = Instant::now();
            let _ = lc.enqueue_key_nonblocking(IncomingKeySignal {
                app_epoch: att.app_epoch,
                target_generation: att.target_generation,
                timestamp_ms: seq * 50,
                kind: KeySignalKind::OrdinaryCharacter,
                feedback_text: Some("a".into()),
            });
            let _ = lc.step_once();
            let stale_pair = lc.speech().sink().last_stream();
            let _ = lc.enqueue_event_nonblocking(IncomingAppEvent {
                source: EventSource::NativeGuardedAdapter,
                privacy_class: EventPrivacyClass::ContentBearing,
                admission: Admission::Ordinary,
                app: att.app.clone(),
                app_epoch: att.app_epoch,
                subscription_id: att.subscription_id,
                source_seq: seq,
                timestamp_ms: seq * 50 + 10,
                kind: LifecycleEventKind::FocusChanged,
                target_fingerprint: seq,
                content_fingerprint: seq,
                announcement: Some("Next field edit".into()),
                interrupt: true,
            });
            let _ = lc.step_once();
            if let Some((old_ep, old_stream)) = stale_pair {
                let _ = lc.on_speech_callback(NativeCallback {
                    output_epoch: old_ep,
                    stream_id: old_stream,
                    kind: NativeCallbackKind::BackingReleased,
                });
            }
            let us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);
            samples.push(us);
            lc.speech_mut().sink_mut().recorded.clear();
        }
        let total_ms = t_all.elapsed().as_millis();
        let st = summarize_us(&mut samples);
        assert_eq!(
            lc.speech().metrics().stale_callbacks_rejected,
            workload as u64
        );
        println!(
            "{{\"bench\":\"keyboard_focus_interrupt\",\"measurement_scope\":\"automated_in_process_pipeline_not_audible_onset\",\"workload\":{workload},\"p50_us\":{},\"p95_us\":{},\"p99_us\":{},\"max_us\":{},\"total_ms\":{total_ms},\"stale_callbacks_rejected\":{}}}",
            st.p50_us, st.p95_us, st.p99_us, st.max_us, lc.speech().metrics().stale_callbacks_rejected
        );
    }

    // 4. Queue saturation and recoverable adapter disconnect (10,000 burst events + 50 disconnect cycles)
    {
        let mut lc = make_lifecycle()?;
        let cycles = 50usize;
        let burst_per_cycle = 200usize; // > 128 queue capacity -> deterministic bounded drops
        let mut samples = Vec::with_capacity(cycles);
        let t_all = Instant::now();
        for c in 0..cycles {
            let att = lc.active_attachment().cloned().ok_or("missing att")?;
            let t0 = Instant::now();
            for j in 0..burst_per_cycle {
                let seq = (j as u64) + 1;
                let _ = lc.enqueue_event_nonblocking(IncomingAppEvent {
                    source: EventSource::UpstreamXa11y,
                    privacy_class: EventPrivacyClass::MetadataInvalidation,
                    admission: Admission::Ordinary,
                    app: att.app.clone(),
                    app_epoch: att.app_epoch,
                    subscription_id: att.subscription_id,
                    source_seq: seq,
                    timestamp_ms: (c as u64) * 100_000 + seq * 50,
                    kind: LifecycleEventKind::WindowOpened,
                    target_fingerprint: seq,
                    content_fingerprint: seq,
                    announcement: None,
                    interrupt: false,
                });
            }
            let _ = lc.drain_pending();
            lc.on_provider_disconnect(att.subscription_id);
            let us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);
            samples.push(us);
        }
        let total_ms = t_all.elapsed().as_millis();
        let st = summarize_us(&mut samples);
        assert_eq!(lc.metrics().reattach_successes, cycles as u64);
        assert!(lc.metrics().events_dropped_overflow > 0);
        assert!(lc.metrics().max_event_queue_depth <= 128);
        println!(
            "{{\"bench\":\"queue_saturation_and_disconnect\",\"measurement_scope\":\"automated_in_process_pipeline_not_audible_onset\",\"workload_events\":{},\"disconnect_cycles\":{cycles},\"p50_us\":{},\"p95_us\":{},\"p99_us\":{},\"max_us\":{},\"total_ms\":{total_ms},\"max_queue_depth\":{},\"dropped\":{},\"reattached\":{}}}",
            cycles * burst_per_cycle,
            st.p50_us,
            st.p95_us,
            st.p99_us,
            st.max_us,
            lc.metrics().max_event_queue_depth,
            lc.metrics().events_dropped_overflow,
            lc.metrics().reattach_successes
        );
    }

    // 5. App switching and subscription retirement (1,500 A -> B -> C -> A switches with stale events)
    {
        let mut lc = make_lifecycle()?;
        let apps = [
            AppIdentity {
                pid: 1001,
                launch_epoch_ms: 10_000,
                app_id: "textedit".into(),
            },
            AppIdentity {
                pid: 1002,
                launch_epoch_ms: 20_000,
                app_id: "safari".into(),
            },
            AppIdentity {
                pid: 1003,
                launch_epoch_ms: 30_000,
                app_id: "finder".into(),
            },
        ];
        let switches = 1_500usize;
        let mut samples = Vec::with_capacity(switches);
        let t_all = Instant::now();
        for i in 0..switches {
            let prev = lc.active_attachment().cloned().ok_or("missing prev att")?;
            let next_app = apps
                .get((i + 1) % apps.len())
                .cloned()
                .ok_or("missing app")?;
            let t0 = Instant::now();
            lc.discovery_mut().fg = Some(next_app);
            lc.poll_foreground_and_environment();
            // Inject one stale event from the just-retired app epoch.
            let _ = lc.enqueue_event_nonblocking(IncomingAppEvent {
                source: EventSource::NativeGuardedAdapter,
                privacy_class: EventPrivacyClass::ContentBearing,
                admission: Admission::Ordinary,
                app: prev.app,
                app_epoch: prev.app_epoch,
                subscription_id: prev.subscription_id,
                source_seq: 1,
                timestamp_ms: (i as u64) * 100,
                kind: LifecycleEventKind::FocusChanged,
                target_fingerprint: 1,
                content_fingerprint: 1,
                announcement: Some("Stale from previous app".into()),
                interrupt: true,
            });
            let _ = lc.step_once();
            let us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);
            samples.push(us);
        }
        let total_ms = t_all.elapsed().as_millis();
        let st = summarize_us(&mut samples);
        assert_eq!(lc.metrics().events_dropped_stale, switches as u64);
        assert!(lc.speech().sink().recorded.is_empty());
        assert_eq!(lc.subscriptions_mut().active_count, 1);
        lc.stop_normal().map_err(|e| format!("{e:?}"))?;
        assert_eq!(lc.subscriptions_mut().active_count, 0);
        println!(
            "{{\"bench\":\"app_switch_and_retirement\",\"measurement_scope\":\"automated_in_process_pipeline_not_audible_onset\",\"workload\":{switches},\"p50_us\":{},\"p95_us\":{},\"p99_us\":{},\"max_us\":{},\"total_ms\":{total_ms},\"stale_rejected\":{},\"subscriptions_retired\":{}}}",
            st.p50_us,
            st.p95_us,
            st.p99_us,
            st.max_us,
            lc.metrics().events_dropped_stale,
            lc.metrics().subscriptions_retired
        );
    }

    Ok(())
}
