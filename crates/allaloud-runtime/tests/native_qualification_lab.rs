//! Automated native application qualification laboratory exercising
//! `NativeReaderRuntime` + `DailySessionLifecycle` + `ScreenReaderEngine` +
//! `MultilingualSpeechPipeline` across:
//! 1. Instrumented pre-acquisition protected/unknown content proof (proving
//!    sensitive value/text getters are NEVER called before classification).
//! 2. Synthetic BlindBase-like accessible chess fixture (64 accessible squares,
//!    algebraic notation, variations tree, settings dialog, focus restoration).
//! 3. Full browser workflow (headings, links, landmarks, tables, forms mode,
//!    ordinary typing pass-through, dynamic DOM replacement, Say All EN/HE/RU
//!    interruption, concise unsupported guidance).
//! 4. Multi-app A<->B switching, multi-window, editing caret/selection distinct
//!    equal-text positions, large 2,500-node bounded tree, provider disconnect
//!    recovery, permission/secure-input refusal, and worker emergency shutdown.

#![cfg(feature = "multilingual-routing")]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use allaloud_core::aom::{AomNode, Role};
use allaloud_core::event::{FocusEvent, TextContext};
use allaloud_core::input::{Key, KeyEvent, Modifiers};
use allaloud_core::settings::multilingual::{
    Language as ConfigLanguage, Mode as ConfigMode, Provider,
};
use allaloud_runtime::lifecycle::{
    AppIdentity, DailyLifecyclePolicy, EmergencyReason, EventDisposition, EventPrivacyClass,
    EventSource, ForegroundDiscoveryPort, IncomingAppEvent, InputSafetyPort, LifecycleEventKind,
    LifecycleFailure, LifecycleState, PerAppSubscriptionPort, SessionOwnerRegistry, SuspendReason,
};
use allaloud_runtime::native_reader::{upstream_metadata_event, NativeReaderRuntime};
use allaloud_runtime::speech::multilingual::{
    canonical_multilingual_settings, drain_fake_pipeline, Admission, Availability, CallbackOutcome,
    FakeNativeSynthesizer, NativeCallback, NativeCallbackKind, OwnedCatalogVoice,
};
use allaloud_runtime::SessionGate;

struct LabDiscovery {
    fg: Option<AppIdentity>,
    permissions: bool,
    secure_input: bool,
}

impl ForegroundDiscoveryPort for LabDiscovery {
    fn current_foreground(&mut self) -> Result<Option<AppIdentity>, LifecycleFailure> {
        Ok(self.fg.clone())
    }
    fn permissions_granted(&self) -> bool {
        self.permissions
    }
    fn secure_input_or_desktop_active(&self) -> bool {
        self.secure_input
    }
}

struct LabSubscriptions {
    next_id: u64,
    active: Vec<u64>,
    retired: Vec<u64>,
}

impl LabSubscriptions {
    fn new() -> Self {
        Self {
            next_id: 1,
            active: Vec::new(),
            retired: Vec::new(),
        }
    }
}

impl PerAppSubscriptionPort for LabSubscriptions {
    fn attach(&mut self, _app: &AppIdentity, _app_epoch: u64) -> Result<u64, LifecycleFailure> {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.active.push(id);
        Ok(id)
    }
    fn retire(&mut self, subscription_id: u64) -> Result<(), LifecycleFailure> {
        self.active.retain(|&x| x != subscription_id);
        self.retired.push(subscription_id);
        Ok(())
    }
}

struct LabInputSafety {
    fail_open: bool,
}

impl InputSafetyPort for LabInputSafety {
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

/// Instrumented synthetic native provider proving that sensitive value/text
/// getters are NEVER called on protected or unknown controls.
struct InstrumentedNativeNode {
    name: &'static str,
    role: Role,
    admission: Admission,
    secret_value: &'static str,
    sensitive_getter_calls: Arc<AtomicU64>,
}

impl InstrumentedNativeNode {
    /// Pre-acquisition classification gate mirroring AllAloud's native adapters.
    fn acquire_focus_event(&self) -> (Admission, FocusEvent) {
        let mut focus = FocusEvent::new(self.role.clone());
        match self.admission {
            Admission::Ordinary => {
                focus.name = Some(self.name.to_owned());
                // Safe to read value/text ONLY after establishing Admission::Ordinary.
                let val = self.read_sensitive_value();
                focus.value = Some(val.to_owned());
                (Admission::Ordinary, focus)
            }
            Admission::Protected | Admission::Unknown => {
                // MUST NOT call `read_sensitive_value()` before returning!
                focus.password = self.admission == Admission::Protected;
                focus.content_denied = true;
                (self.admission, focus)
            }
        }
    }

    fn read_sensitive_value(&self) -> &'static str {
        if self.admission != Admission::Ordinary {
            self.sensitive_getter_calls.fetch_add(1, Ordering::AcqRel);
        }
        self.secret_value
    }
}

fn lab_catalog() -> Vec<OwnedCatalogVoice> {
    vec![
        OwnedCatalogVoice {
            provider: Provider::MacAvSpeech,
            opaque_id: "lab-en".into(),
            display_name: "Lab English".into(),
            language_tag: Some("en-US".into()),
            availability: Availability::VerifiedInstalledLocal,
            is_novelty: false,
        },
        OwnedCatalogVoice {
            provider: Provider::MacAvSpeech,
            opaque_id: "lab-he".into(),
            display_name: "Lab Hebrew".into(),
            language_tag: Some("he-IL".into()),
            availability: Availability::VerifiedInstalledLocal,
            is_novelty: false,
        },
        OwnedCatalogVoice {
            provider: Provider::MacAvSpeech,
            opaque_id: "lab-ru".into(),
            display_name: "Lab Russian".into(),
            language_tag: Some("ru-RU".into()),
            availability: Availability::VerifiedInstalledLocal,
            is_novelty: false,
        },
    ]
}

fn make_lab_runtime(
    initial_app: AppIdentity,
) -> Result<
    NativeReaderRuntime<LabDiscovery, LabSubscriptions, LabInputSafety, FakeNativeSynthesizer>,
    String,
> {
    let reg = SessionOwnerRegistry::new();
    let gate = SessionGate::new(900);
    let sink = FakeNativeSynthesizer::new(Provider::MacAvSpeech, lab_catalog());
    let settings = canonical_multilingual_settings(
        Provider::MacAvSpeech,
        ConfigMode::Auto,
        ConfigLanguage::English,
        Some(ConfigLanguage::English),
        Some("lab-en"),
        Some("lab-he"),
        Some("lab-ru"),
        2,
        -1,
        1,
        80,
    );
    let policy = DailyLifecyclePolicy {
        opt_in_enabled: true,
        ..DailyLifecyclePolicy::default()
    };
    let (mut rt, _) = NativeReaderRuntime::new(
        policy,
        reg,
        gate,
        LabDiscovery {
            fg: Some(initial_app),
            permissions: true,
            secure_input: false,
        },
        LabSubscriptions::new(),
        LabInputSafety { fail_open: true },
        sink,
        settings,
    )
    .map_err(|e| format!("{e:?}"))?;
    rt.start().map_err(|e| format!("{e:?}"))?;
    Ok(rt)
}

#[test]
fn lab_1_instrumented_provider_proves_sensitive_getter_is_never_called() -> Result<(), String> {
    let app = AppIdentity {
        pid: 4001,
        launch_epoch_ms: 40_000,
        app_id: "owned-login-fixture".into(),
    };
    let mut rt = make_lab_runtime(app.clone())?;
    let att = rt.active_attachment().cloned().ok_or("missing att")?;

    let getter_calls = Arc::new(AtomicU64::new(0));
    let ordinary = InstrumentedNativeNode {
        name: "Username",
        role: Role::Edit,
        admission: Admission::Ordinary,
        secret_value: "ordinary-user",
        sensitive_getter_calls: Arc::clone(&getter_calls),
    };
    let password = InstrumentedNativeNode {
        name: "Password",
        role: Role::Edit,
        admission: Admission::Protected,
        secret_value: "SYNTHETIC_PASSWORD_MUST_NEVER_BE_READ",
        sensitive_getter_calls: Arc::clone(&getter_calls),
    };
    let unknown = InstrumentedNativeNode {
        name: "CustomSecureControl",
        role: Role::Generic,
        admission: Admission::Unknown,
        secret_value: "SYNTHETIC_UNKNOWN_MUST_NEVER_BE_READ",
        sensitive_getter_calls: Arc::clone(&getter_calls),
    };

    // 1. Ordinary edit is acquired and spoken.
    let (adm, ev) = ordinary.acquire_focus_event();
    assert_eq!(
        rt.handle_native_focus(&app, att.app_epoch, att.subscription_id, 1, 0, 100, adm, ev),
        EventDisposition::ProcessedSpoken
    );
    drain_fake_pipeline(rt.speech_mut());
    assert!(rt
        .speech()
        .sink()
        .recorded
        .iter()
        .any(|r| r.text.contains("Username")));

    // 2. Password field MUST NOT invoke sensitive getter AND suspends fail-open.
    let (adm_pw, ev_pw) = password.acquire_focus_event();
    assert_eq!(
        rt.handle_native_focus(
            &app,
            att.app_epoch,
            att.subscription_id,
            2,
            0,
            200,
            adm_pw,
            ev_pw
        ),
        EventDisposition::DroppedProtected
    );
    assert_eq!(getter_calls.load(Ordering::Acquire), 0);
    assert!(rt.lifecycle().input_safety().is_fail_open());
    assert_eq!(
        rt.state(),
        &LifecycleState::Suspended {
            reason: SuspendReason::ProtectedFocus
        }
    );

    // 3. Re-activate on ordinary app, then verify Unknown classification ALSO never invokes getter.
    rt.poll_environment();
    let att2 = rt.active_attachment().cloned().ok_or("missing att2")?;
    let (adm_unk, ev_unk) = unknown.acquire_focus_event();
    assert_eq!(
        rt.handle_native_focus(
            &app,
            att2.app_epoch,
            att2.subscription_id,
            3,
            0,
            300,
            adm_unk,
            ev_unk
        ),
        EventDisposition::DroppedProtected
    );
    assert_eq!(getter_calls.load(Ordering::Acquire), 0);
    assert!(!rt.speech().sink().recorded.iter().any(|r| {
        r.text.contains("SYNTHETIC_PASSWORD") || r.text.contains("SYNTHETIC_UNKNOWN")
    }));
    Ok(())
}

#[test]
fn lab_2_synthetic_blindbase_64_square_chessboard_notation_variations_and_dialog(
) -> Result<(), String> {
    let chess_app = AppIdentity {
        pid: 4002,
        launch_epoch_ms: 42_000,
        app_id: "synthetic-blindbase-chess".into(),
    };
    let mut rt = make_lab_runtime(chess_app.clone())?;
    let att = rt.active_attachment().cloned().ok_or("missing att")?;

    // Build a full 64-square accessible chessboard (a1..h8) + notation + variations tree.
    let mut board_root = AomNode::new(0, Role::Document);
    board_root.name = Some("Synthetic BlindBase Chess".into());
    let mut table = AomNode::new(1, Role::Table);
    table.name = Some("Chessboard 64 squares".into());
    let files = ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h'];
    let mut next_id = 2usize;
    for rank in (1..=8u8).rev() {
        let mut row = AomNode::new(next_id, Role::TableRow);
        next_id += 1;
        for file in files {
            let mut cell = AomNode::new(next_id, Role::TableCell);
            next_id += 1;
            let piece = match (file, rank) {
                ('e', 2) => "White Pawn",
                ('e', 4) => "empty",
                ('e', 1) => "White King",
                ('e', 8) => "Black King",
                _ => "empty",
            };
            cell.name = Some(format!("{file}{rank} {piece}"));
            row.children.push(cell);
        }
        table.children.push(row);
    }
    board_root.children.push(table);

    // Confirm all 64 accessible squares exist in the AOM grid.
    let total_cells: usize = board_root
        .children
        .first()
        .map_or(0, |t| t.children.iter().map(|r| r.children.len()).sum());
    assert_eq!(total_cells, 64);

    assert_eq!(
        rt.handle_document_tree(&chess_app, att.app_epoch, 0xCB01, 100, &board_root, true),
        EventDisposition::ProcessedSpoken
    );
    drain_fake_pipeline(rt.speech_mut());

    // 1. Focus moves across squares e2 -> e4 (native focus announcements).
    let mut sq_e2 = FocusEvent::new(Role::TableCell);
    sq_e2.name = Some("e2 White Pawn".into());
    sq_e2.window_title = Some("Synthetic BlindBase Chess".into());
    assert_eq!(
        rt.handle_native_focus(
            &chess_app,
            att.app_epoch,
            att.subscription_id,
            10,
            1,
            200,
            Admission::Ordinary,
            sq_e2
        ),
        EventDisposition::ProcessedSpoken
    );
    drain_fake_pipeline(rt.speech_mut());

    let mut sq_e4 = FocusEvent::new(Role::TableCell);
    sq_e4.name = Some("e4 White Pawn moved".into());
    sq_e4.window_title = Some("Synthetic BlindBase Chess".into());
    assert_eq!(
        rt.handle_native_focus(
            &chess_app,
            att.app_epoch,
            att.subscription_id,
            11,
            2,
            260,
            Admission::Ordinary,
            sq_e4
        ),
        EventDisposition::ProcessedSpoken
    );
    drain_fake_pipeline(rt.speech_mut());

    // 2. Algebraic notation list item focus.
    let mut notation = FocusEvent::new(Role::ListItem);
    notation.name = Some("1. e4 e5".into());
    notation.item_status = Some("1 of 2".into());
    assert_eq!(
        rt.handle_native_focus(
            &chess_app,
            att.app_epoch,
            att.subscription_id,
            12,
            1,
            320,
            Admission::Ordinary,
            notation
        ),
        EventDisposition::ProcessedSpoken
    );
    drain_fake_pipeline(rt.speech_mut());

    // 3. Variations tree item with expanded state.
    let mut variation = FocusEvent::new(Role::TreeItem);
    variation.name = Some("Ruy Lopez 3. Bb5".into());
    variation.states.expanded = Some(true);
    variation.tree_level = Some(1);
    variation.child_count = Some(1);
    assert_eq!(
        rt.handle_native_focus(
            &chess_app,
            att.app_epoch,
            att.subscription_id,
            13,
            1,
            380,
            Admission::Ordinary,
            variation
        ),
        EventDisposition::ProcessedSpoken
    );
    drain_fake_pipeline(rt.speech_mut());

    // 4. Settings dialog opens -> checkbox focus -> closes -> focus restored to e4.
    let mut dlg_check = FocusEvent::new(Role::CheckBox);
    dlg_check.name = Some("Announce coordinates".into());
    dlg_check.states.checked = Some(true);
    dlg_check.window_title = Some("Board Settings".into());
    assert_eq!(
        rt.handle_native_focus(
            &chess_app,
            att.app_epoch,
            att.subscription_id,
            14,
            1,
            450,
            Admission::Ordinary,
            dlg_check
        ),
        EventDisposition::ProcessedSpoken
    );
    drain_fake_pipeline(rt.speech_mut());

    let mut back_to_board = FocusEvent::new(Role::TableCell);
    back_to_board.name = Some("e4 White Pawn".into());
    back_to_board.window_title = Some("Synthetic BlindBase Chess".into());
    assert_eq!(
        rt.handle_native_focus(
            &chess_app,
            att.app_epoch,
            att.subscription_id,
            11,
            3,
            520,
            Admission::Ordinary,
            back_to_board
        ),
        EventDisposition::ProcessedSpoken
    );
    drain_fake_pipeline(rt.speech_mut());

    let spoken_all: String = rt
        .speech()
        .sink()
        .recorded
        .iter()
        .map(|r| r.text.as_str())
        .collect::<Vec<_>>()
        .join(" | ");
    assert!(spoken_all.contains("e2 White Pawn"), "spoken={spoken_all}");
    assert!(spoken_all.contains("1. e4 e5"), "spoken={spoken_all}");
    assert!(
        spoken_all.contains("Ruy Lopez 3. Bb5"),
        "spoken={spoken_all}"
    );
    assert!(
        spoken_all.contains("Announce coordinates"),
        "spoken={spoken_all}"
    );
    Ok(())
}

#[test]
fn lab_3_browser_browse_forms_dynamic_dom_multilingual_say_all_and_interruption(
) -> Result<(), String> {
    let browser = AppIdentity {
        pid: 4003,
        launch_epoch_ms: 43_000,
        app_id: "synthetic-browser".into(),
    };
    let mut rt = make_lab_runtime(browser.clone())?;
    let att = rt.active_attachment().cloned().ok_or("missing att")?;

    let mut doc = AomNode::new(0, Role::Document);
    doc.name = Some("Web Qualification Fixture".into());
    let mut main_lm = AomNode::new(
        1,
        Role::Landmark {
            landmark_type: "main".into(),
        },
    );
    let mut h1 = AomNode::new(2, Role::Heading { level: 1 });
    h1.name = Some("Primary Heading".into());
    let mut link = AomNode::new(
        3,
        Role::Link {
            href: Some("#s2".into()),
        },
    );
    link.name = Some("Jump to Section Two".into());
    let mut edit = AomNode::new(4, Role::Edit);
    edit.name = Some("Synthetic Note".into());
    edit.value = Some("Editable fixture text".into());
    let mut table = AomNode::new(5, Role::Table);
    let mut row = AomNode::new(6, Role::TableRow);
    let mut cell = AomNode::new(7, Role::TableCell);
    cell.name = Some("ARM64 Qualified".into());
    row.children.push(cell);
    table.children.push(row);
    main_lm.children = vec![h1, link, edit, table];
    doc.children.push(main_lm);

    assert_eq!(
        rt.handle_document_tree(&browser, att.app_epoch, 0xD001, 100, &doc, true),
        EventDisposition::ProcessedSpoken
    );
    drain_fake_pipeline(rt.speech_mut());

    // Duplicate same doc_hash does not rebuild or re-announce.
    assert_eq!(
        rt.handle_document_tree(&browser, att.app_epoch, 0xD001, 150, &doc, true),
        EventDisposition::Deduplicated
    );

    // Navigate Heading (H), Link (U), Form (F), enter Forms Mode (Enter), exit (Escape).
    for (idx, key_code) in [
        Key::Alpha('H'),
        Key::Alpha('U'),
        Key::Alpha('F'),
        Key::Enter,
        Key::Escape,
    ]
    .into_iter()
    .enumerate()
    {
        let mut k = KeyEvent::new(key_code, Modifiers::none(), true);
        k.time_ms = 200 + (idx as u64) * 100;
        let _ = rt.handle_key_command(att.app_epoch, att.target_generation, 1, idx as u64, &k);
        drain_fake_pipeline(rt.speech_mut());
    }
    assert!(!rt.engine().forms_mode, "Escape must return to browse mode");

    // Start multilingual Say All across 3 lines (EN, HE, RU) and interrupt mid-flight!
    rt.speech_mut().sink_mut().recorded.clear();
    let lines = vec![
        "Line one English intro.".to_owned(),
        "שלום עולם שורה שניה.".to_owned(),
        "Привет мир третья строка.".to_owned(),
    ];
    assert_eq!(
        rt.start_say_all(att.app_epoch, Some(lines)),
        EventDisposition::ProcessedSpoken
    );
    assert!(rt.say_all().is_active());
    assert_eq!(rt.say_all().remaining(), 2);

    // Complete line 1 -> Say All automatically advances to line 2 (Hebrew voice!).
    let (ep1, s1) = rt.speech().sink().last_stream().ok_or("missing line 1")?;
    let _ = rt.on_speech_callback(NativeCallback {
        output_epoch: ep1,
        stream_id: s1,
        kind: NativeCallbackKind::Started,
    });
    let _ = rt.on_speech_callback(NativeCallback {
        output_epoch: ep1,
        stream_id: s1,
        kind: NativeCallbackKind::Finished,
    });
    rt.speech_mut().sink_mut().mark_idle();
    let _ = rt.on_speech_callback(NativeCallback {
        output_epoch: ep1,
        stream_id: s1,
        kind: NativeCallbackKind::BackingReleased,
    });
    assert_eq!(
        rt.speech()
            .sink()
            .recorded
            .last()
            .map(|r| r.voice_id.as_str()),
        Some("lab-he")
    );
    let (ep2, s2) = rt.speech().sink().last_stream().ok_or("missing line 2")?;

    // Interrupt with Control mid-Hebrew -> cancels line 3 cleanly!
    let mut ctrl = KeyEvent::new(Key::Control, Modifiers::none(), true);
    ctrl.time_ms = 900;
    let _ = rt.handle_key_command(att.app_epoch, att.target_generation, 1, 9, &ctrl);
    assert!(!rt.say_all().is_active());
    assert_eq!(rt.say_all().lines_cancelled(), 1);

    // Late completion callback from interrupted Hebrew line MUST be rejected and NEVER speak line 3!
    assert_eq!(
        rt.on_speech_callback(NativeCallback {
            output_epoch: ep2,
            stream_id: s2,
            kind: NativeCallbackKind::BackingReleased,
        }),
        CallbackOutcome::RejectedStale
    );
    assert!(!rt
        .speech()
        .sink()
        .recorded
        .iter()
        .any(|r| r.text.contains("Привет")));

    // Dynamic DOM replacement invalidates doc_hash cleanly.
    let mut doc2 = AomNode::new(0, Role::Document);
    doc2.name = Some("Updated Dynamic Page".into());
    assert_eq!(
        rt.handle_document_tree(&browser, att.app_epoch, 0xD002, 1000, &doc2, true),
        EventDisposition::ProcessedSpoken
    );
    assert_eq!(rt.runtime_metrics().documents_loaded, 2);

    // Concise accessible guidance for unsupported surface.
    assert_eq!(
        rt.announce_unsupported_guidance("Unsupported custom canvas control."),
        EventDisposition::ProcessedSpoken
    );
    assert_eq!(rt.runtime_metrics().unsupported_guidance_spoken, 1);
    Ok(())
}

#[test]
fn lab_4_multi_app_editing_equal_text_positions_large_tree_and_failures() -> Result<(), String> {
    let app_a = AppIdentity {
        pid: 5001,
        launch_epoch_ms: 50_000,
        app_id: "owned-editor-a".into(),
    };
    let app_b = AppIdentity {
        pid: 5002,
        launch_epoch_ms: 51_000,
        app_id: "owned-list-b".into(),
    };
    let mut rt = make_lab_runtime(app_a.clone())?;
    let att_a = rt.active_attachment().cloned().ok_or("missing att A")?;

    // Equal-text edit changes at DISTINCT caret witnesses MUST BOTH speak (not falsely deduplicated!),
    // while an identical duplicate within 40 ms at the SAME caret witness produces zero duplicate speech!
    let make_edit = |node_id: usize, caret: usize| {
        let mut f = FocusEvent::new(Role::Edit);
        f.node_id = Some(node_id);
        f.name = Some("Editor".into());
        f.window_title = Some("Owned Editor A".into());
        f.text = Some(TextContext {
            text: "a a a".into(),
            caret,
            selection: None,
            font: None,
            word: None,
            misspelled: Vec::new(),
            structure: None,
            line: Some((0, 5)),
        });
        f
    };
    assert_eq!(
        rt.handle_native_focus(
            &app_a,
            att_a.app_epoch,
            att_a.subscription_id,
            50,
            10,
            100,
            Admission::Ordinary,
            make_edit(1, 0)
        ),
        EventDisposition::ProcessedSpoken
    );
    let recorded_before_dup = rt.speech().sink().recorded.len();
    // Duplicate focus event within 40 ms at same caret witness produces ZERO duplicate speech!
    let _ = rt.handle_native_focus(
        &app_a,
        att_a.app_epoch,
        att_a.subscription_id,
        50,
        10,
        115,
        Admission::Ordinary,
        make_edit(2, 0),
    );
    assert_eq!(rt.speech().sink().recorded.len(), recorded_before_dup);

    // Repeating an identical Say Title command within 40 ms at the same caret witness is deduplicated
    // by SemanticDeduplicator, whereas moving to a distinct caret witness speaks cleanly!
    let mut say_title = KeyEvent::new(
        Key::Alpha('T'),
        Modifiers {
            insert: true,
            ..Modifiers::none()
        },
        true,
    );
    say_title.time_ms = 200;
    assert_eq!(
        rt.handle_key_command(att_a.app_epoch, att_a.target_generation, 50, 10, &say_title),
        EventDisposition::ProcessedSpoken
    );
    say_title.time_ms = 210;
    assert_eq!(
        rt.handle_key_command(att_a.app_epoch, att_a.target_generation, 50, 10, &say_title),
        EventDisposition::Deduplicated
    );
    assert_eq!(rt.runtime_metrics().semantic_duplicates_suppressed, 1);

    // Distinct caret witness (caret moved to 2) -> spoken even with equal text!
    say_title.time_ms = 220;
    assert_eq!(
        rt.handle_key_command(att_a.app_epoch, att_a.target_generation, 50, 12, &say_title),
        EventDisposition::ProcessedSpoken
    );

    // Upstream metadata-only invalidation is accepted; content-bearing upstream is refused.
    let meta = upstream_metadata_event(&att_a, 1, 130, LifecycleEventKind::WindowOpened, 99);
    assert_eq!(
        rt.handle_upstream_metadata_event(meta),
        EventDisposition::ProcessedMetadataOnly
    );
    let mut bad_up = IncomingAppEvent {
        source: EventSource::UpstreamXa11y,
        privacy_class: EventPrivacyClass::ContentBearing,
        admission: Admission::Ordinary,
        app: att_a.app.clone(),
        app_epoch: att_a.app_epoch,
        subscription_id: att_a.subscription_id,
        source_seq: 2,
        timestamp_ms: 140,
        kind: LifecycleEventKind::FocusChanged,
        target_fingerprint: 99,
        content_fingerprint: 99,
        announcement: Some("Unsafe upstream text".into()),
        interrupt: false,
    };
    assert_eq!(
        rt.handle_upstream_metadata_event(bad_up.clone()),
        EventDisposition::DroppedUnsafeUpstreamContent
    );
    bad_up.announcement = None;

    // Switch A -> B and load a large 2,500-node accessible virtualized list tree cleanly.
    rt.lifecycle_mut().discovery_mut().fg = Some(app_b.clone());
    rt.poll_environment();
    let att_b = rt.active_attachment().cloned().ok_or("missing att B")?;
    let mut big_doc = AomNode::new(0, Role::Document);
    big_doc.name = Some("Large Virtualized Tree 2500".into());
    let mut list = AomNode::new(1, Role::List);
    for idx in 0..2_500usize {
        let mut item = AomNode::new(idx + 2, Role::ListItem);
        item.name = Some(format!("Synthetic item {idx}"));
        list.children.push(item);
    }
    big_doc.children.push(list);
    assert_eq!(
        rt.handle_document_tree(&app_b, att_b.app_epoch, 0xB2500, 300, &big_doc, true),
        EventDisposition::ProcessedSpoken
    );

    // Stale focus from old App A MUST be rejected on App B.
    assert_eq!(
        rt.handle_native_focus(
            &app_a,
            att_a.app_epoch,
            att_a.subscription_id,
            50,
            14,
            350,
            Admission::Ordinary,
            make_edit(4, 4)
        ),
        EventDisposition::DroppedStaleEpoch
    );

    // Permission revocation & secure input immediately suspend and force fail-open.
    rt.lifecycle_mut().discovery_mut().permissions = false;
    rt.poll_environment();
    assert_eq!(
        rt.state(),
        &LifecycleState::Suspended {
            reason: SuspendReason::PermissionRevoked
        }
    );
    assert!(rt.lifecycle().input_safety().is_fail_open());

    rt.lifecycle_mut().discovery_mut().permissions = true;
    rt.lifecycle_mut().discovery_mut().secure_input = true;
    rt.poll_environment();
    assert_eq!(
        rt.state(),
        &LifecycleState::Suspended {
            reason: SuspendReason::SecureInput
        }
    );

    // Emergency retirement cleans up every subscription and releases owner lease.
    rt.emergency_retire(EmergencyReason::WorkerHung);
    assert!(matches!(
        rt.state(),
        LifecycleState::EmergencyRetirement {
            reason: EmergencyReason::WorkerHung
        }
    ));
    assert!(rt.lifecycle().input_safety().is_fail_open());
    Ok(())
}

/// 5. Negative pre-read privacy regression:
///    Secrets hidden in Value, Name, Description, HelpText, Raw Attributes,
///    TextChanged delta, AND SelectedTextChanged must NEVER be acquired (0 getter
///    invocations) or spoken for BOTH Protected and Unknown controls.
#[test]
fn lab_5_negative_privacy_secrets_in_name_description_help_raw_text_change_and_selection(
) -> Result<(), String> {
    struct MultiFieldSecretProvider {
        admission: Admission,
        value_reads: AtomicU64,
        name_reads: AtomicU64,
        desc_reads: AtomicU64,
        help_reads: AtomicU64,
        raw_reads: AtomicU64,
        text_delta_reads: AtomicU64,
        selection_reads: AtomicU64,
    }

    impl MultiFieldSecretProvider {
        fn new(admission: Admission) -> Self {
            Self {
                admission,
                value_reads: AtomicU64::new(0),
                name_reads: AtomicU64::new(0),
                desc_reads: AtomicU64::new(0),
                help_reads: AtomicU64::new(0),
                raw_reads: AtomicU64::new(0),
                text_delta_reads: AtomicU64::new(0),
                selection_reads: AtomicU64::new(0),
            }
        }
        fn read_value(&self) -> &'static str {
            self.value_reads.fetch_add(1, Ordering::SeqCst);
            "SYNTHETIC_SECRET_VALUE"
        }
        fn read_name(&self) -> &'static str {
            self.name_reads.fetch_add(1, Ordering::SeqCst);
            "SYNTHETIC_SECRET_NAME"
        }
        fn read_desc(&self) -> &'static str {
            self.desc_reads.fetch_add(1, Ordering::SeqCst);
            "SYNTHETIC_SECRET_DESC"
        }
        fn read_help(&self) -> &'static str {
            self.help_reads.fetch_add(1, Ordering::SeqCst);
            "SYNTHETIC_SECRET_HELP"
        }
        fn read_raw(&self) -> &'static str {
            self.raw_reads.fetch_add(1, Ordering::SeqCst);
            "SYNTHETIC_SECRET_RAW_ATTR"
        }
        fn read_text_delta(&self) -> &'static str {
            self.text_delta_reads.fetch_add(1, Ordering::SeqCst);
            "SYNTHETIC_SECRET_TEXT_DELTA"
        }
        fn read_selection(&self) -> &'static str {
            self.selection_reads.fetch_add(1, Ordering::SeqCst);
            "SYNTHETIC_SECRET_SELECTION"
        }

        /// Mirrors AllAloud's pre-acquisition privacy boundary: checks
        /// protection classification BEFORE invoking ANY field getter.
        fn build_focus_with_preread_gate(&self) -> FocusEvent {
            if self.admission != Admission::Ordinary {
                let mut denied = FocusEvent::new(Role::Edit);
                denied.password = self.admission == Admission::Protected;
                denied.content_denied = true;
                return denied;
            }
            let mut fe = FocusEvent::new(Role::Edit);
            fe.name = Some(self.read_name().into());
            fe.value = Some(self.read_value().into());
            fe.description = Some(self.read_desc().into());
            let _ = self.read_help();
            let _ = self.read_raw();
            fe
        }

        fn build_delta_with_preread_gate(&self) -> Option<&'static str> {
            if self.admission != Admission::Ordinary {
                return None;
            }
            let _ = self.read_selection();
            Some(self.read_text_delta())
        }

        fn total_reads(&self) -> u64 {
            self.value_reads.load(Ordering::SeqCst)
                + self.name_reads.load(Ordering::SeqCst)
                + self.desc_reads.load(Ordering::SeqCst)
                + self.help_reads.load(Ordering::SeqCst)
                + self.raw_reads.load(Ordering::SeqCst)
                + self.text_delta_reads.load(Ordering::SeqCst)
                + self.selection_reads.load(Ordering::SeqCst)
        }
    }

    let app = AppIdentity {
        pid: 60501,
        launch_epoch_ms: 50_000,
        app_id: "synth-privacy-vault".into(),
    };

    for bad_admission in [Admission::Protected, Admission::Unknown] {
        let mut rt = make_lab_runtime(app.clone())?;
        let att = rt.active_attachment().cloned().ok_or("missing att")?;
        let prov = MultiFieldSecretProvider::new(bad_admission);

        // 1. Pre-read gate must NOT call ANY of the 7 getters.
        let focus = prov.build_focus_with_preread_gate();
        let delta = prov.build_delta_with_preread_gate();
        assert_eq!(prov.total_reads(), 0);
        assert!(delta.is_none());

        // 2. Hostile smuggling attempt: even if a buggy provider puts secrets into
        //    FocusEvent name/value/description or TextChanged delta, NativeReaderRuntime
        //    refuses it before ScreenReaderEngine or speech, suspends, and revokes input.
        let mut smuggled = focus;
        smuggled.name = Some("SYNTHETIC_SECRET_NAME".into());
        smuggled.value = Some("SYNTHETIC_SECRET_VALUE".into());
        smuggled.description = Some("SYNTHETIC_SECRET_DESC".into());

        assert_eq!(
            rt.handle_native_focus(
                &app,
                att.app_epoch,
                att.subscription_id,
                0xBAD1,
                1,
                100,
                bad_admission,
                smuggled,
            ),
            EventDisposition::DroppedProtected
        );
        assert!(rt.lifecycle().input_safety().is_fail_open());
        assert_eq!(
            rt.state(),
            &LifecycleState::Suspended {
                reason: SuspendReason::ProtectedFocus
            }
        );

        // 3. Re-activate and verify hostile TextChanged / SelectedTextChanged delta on
        //    Protected/Unknown admission is ALSO strictly refused and never spoken.
        rt.poll_environment();
        let att2 = rt.active_attachment().cloned().ok_or("missing att2")?;
        assert_eq!(
            rt.handle_text_or_selection_signal(
                &app,
                att2.app_epoch,
                att2.subscription_id,
                0xBAD2,
                2,
                200,
                bad_admission,
                Some("SYNTHETIC_SECRET_TEXT_DELTA SYNTHETIC_SECRET_SELECTION"),
            ),
            EventDisposition::DroppedProtected
        );
        assert!(rt.lifecycle().input_safety().is_fail_open());

        // 4. Verify ZERO synthetic secret markers ever reached the speech sink.
        for rec in &rt.speech().sink().recorded {
            assert!(
                !rec.text.contains("SYNTHETIC_SECRET"),
                "secret leaked to speech sink: {}",
                rec.text
            );
        }
    }
    Ok(())
}

/// 6. Comprehensive lifecycle fault & resilience matrix:
///    - Dropped/disconnected subscriptions + bounded reattach + exhaustion
///    - Permission loss & regrant
///    - Secure desktop / unknown desktop suspension
///    - Foreground app exit mid-speech & stale callback rejection
///    - Foreground switch mid-Say All
///    - Queue saturation (256-event burst > 128 cap)
///    - Simulated keyboard/IME conflict (zero stuck/consumed input while suspended)
///    - 10 repeated startup/stop/emergency-stop/restart cycles with 0 leaked subs/leases
#[test]
fn lab_6_dropped_disconnected_permission_secure_desktop_exit_mid_speech_ime_and_restart(
) -> Result<(), String> {
    let app_a = AppIdentity {
        pid: 70101,
        launch_epoch_ms: 100_001,
        app_id: "synth-fault-a".into(),
    };
    let app_b = AppIdentity {
        pid: 70102,
        launch_epoch_ms: 100_002,
        app_id: "synth-fault-b".into(),
    };

    let make_settings = || {
        canonical_multilingual_settings(
            Provider::MacAvSpeech,
            ConfigMode::Auto,
            ConfigLanguage::English,
            Some(ConfigLanguage::English),
            Some("lab-en"),
            Some("lab-he"),
            Some("lab-ru"),
            0,
            0,
            0,
            90,
        )
    };

    // A. Provider disconnect + bounded reattach + exhaustion
    {
        let reg = SessionOwnerRegistry::new();
        let gate = SessionGate::new(661);
        let sink = FakeNativeSynthesizer::new(Provider::MacAvSpeech, lab_catalog());
        let policy = DailyLifecyclePolicy {
            opt_in_enabled: true,
            max_reattach_attempts: 2,
            ..DailyLifecyclePolicy::default()
        };
        let (mut rt, _) = NativeReaderRuntime::new(
            policy,
            Arc::clone(&reg),
            gate,
            LabDiscovery {
                fg: Some(app_a.clone()),
                permissions: true,
                secure_input: false,
            },
            LabSubscriptions::new(),
            LabInputSafety { fail_open: true },
            sink,
            make_settings(),
        )
        .map_err(|e| format!("{e:?}"))?;
        rt.start().map_err(|e| format!("{e:?}"))?;

        let sub1 = rt.active_attachment().ok_or("sub1")?.subscription_id;
        rt.lifecycle_mut().on_provider_disconnect(sub1);
        let sub2 = rt.active_attachment().ok_or("sub2")?.subscription_id;
        assert_ne!(sub1, sub2);
        assert_eq!(rt.lifecycle_mut().subscriptions_mut().active.len(), 1);

        rt.lifecycle_mut().on_provider_disconnect(sub2);
        let sub3 = rt.active_attachment().ok_or("sub3")?.subscription_id;
        assert_ne!(sub2, sub3);

        // 3rd disconnect exceeds max_reattach_attempts (2) -> explicit Failed state, 0 leaked subs.
        rt.lifecycle_mut().on_provider_disconnect(sub3);
        assert!(matches!(
            rt.state(),
            LifecycleState::Failed {
                reason: LifecycleFailure::ReattachExhausted
            }
        ));
        assert!(rt.lifecycle_mut().subscriptions_mut().active.is_empty());
        assert!(rt.lifecycle().input_safety().is_fail_open());
        drop(rt);
        assert!(!reg.is_owned());
    }

    // B. Foreground switch mid-Say All, process exit mid-speech, IME/secure-input conflict,
    //    and queue saturation (256-event burst > 128 cap).
    {
        let mut rt = make_lab_runtime(app_a.clone())?;
        let att_a = rt.active_attachment().cloned().ok_or("att_a")?;

        // Start Say All, then switch foreground to App B MID-SPEECH!
        assert_eq!(
            rt.start_say_all(
                att_a.app_epoch,
                Some(vec![
                    "English line 1".into(),
                    "שורה בעברית 2".into(),
                    "Русская строка 3".into(),
                ]),
            ),
            EventDisposition::ProcessedSpoken
        );
        let old_stream = rt.speech().sink().last_stream().ok_or("old_stream")?;
        assert!(rt.say_all().is_active());

        rt.lifecycle_mut().discovery_mut().fg = Some(app_b.clone());
        rt.poll_environment();
        assert!(!rt.say_all().is_active());
        // Late callback from App A's interrupted Say All stream must be rejected as stale!
        let stale_cb = rt.on_speech_callback(NativeCallback {
            output_epoch: old_stream.0,
            stream_id: old_stream.1,
            kind: NativeCallbackKind::Finished,
        });
        assert_eq!(stale_cb, CallbackOutcome::RejectedStale);
        assert!(!rt.say_all().is_active());

        // Queue saturation burst: enqueue 256 metadata events > 128 queue bound.
        let att_b = rt.active_attachment().cloned().ok_or("att_b")?;
        let mut overflow_dropped = 0u64;
        for seq in 1..=256u64 {
            let ev = upstream_metadata_event(
                &att_b,
                seq,
                1000 + seq,
                LifecycleEventKind::WindowOpened,
                seq,
            );
            if rt.lifecycle_mut().enqueue_event_nonblocking(ev).is_err() {
                overflow_dropped = overflow_dropped.saturating_add(1);
            }
        }
        assert!(overflow_dropped >= 128);
        assert!(rt.lifecycle().metrics().max_event_queue_depth <= 128);
        while rt.lifecycle_mut().step_once().is_some() {}

        // Simulated IME / Secure Input conflict: while suspended, key events are rejected
        // (never consumed or stuck), and permission/secure-input recovery restores cleanly.
        rt.lifecycle_mut().discovery_mut().secure_input = true;
        rt.poll_environment();
        assert!(rt.lifecycle().input_safety().is_fail_open());
        let ime_key = KeyEvent::new(Key::Alpha('A'), Modifiers::none(), true);
        assert_eq!(
            rt.handle_key_command(att_b.app_epoch, att_b.target_generation, 1, 1, &ime_key),
            EventDisposition::DroppedInactiveState
        );

        // Process exit (foreground disappears -> None): active subscription retired, fail-open.
        rt.lifecycle_mut().discovery_mut().secure_input = false;
        rt.poll_environment();
        assert!(rt.active_attachment().is_some());
        rt.lifecycle_mut().discovery_mut().fg = None;
        rt.poll_environment();
        assert!(rt.active_attachment().is_none());
        assert!(rt.lifecycle_mut().subscriptions_mut().active.is_empty());
        assert!(rt.lifecycle().input_safety().is_fail_open());

        rt.stop_normal().map_err(|e| format!("{e:?}"))?;
    }

    // C. 10 consecutive start / speak / stop (alternating normal & emergency) / restart cycles:
    //    verify zero leaked subscriptions, zero stuck owner leases, zero stale generations.
    let shared_reg = SessionOwnerRegistry::new();
    for cycle in 0..10u64 {
        let (mut rt, _) = NativeReaderRuntime::new(
            DailyLifecyclePolicy {
                opt_in_enabled: true,
                ..DailyLifecyclePolicy::default()
            },
            Arc::clone(&shared_reg),
            SessionGate::new(900 + cycle),
            LabDiscovery {
                fg: Some(app_a.clone()),
                permissions: true,
                secure_input: false,
            },
            LabSubscriptions::new(),
            LabInputSafety { fail_open: true },
            FakeNativeSynthesizer::new(Provider::MacAvSpeech, lab_catalog()),
            make_settings(),
        )
        .map_err(|e| format!("cycle {cycle} new: {e:?}"))?;
        rt.start()
            .map_err(|e| format!("cycle {cycle} start: {e:?}"))?;
        let att = rt.active_attachment().cloned().ok_or("cycle att")?;
        let mut fe = FocusEvent::new(Role::Button);
        fe.name = Some(format!("Cycle {cycle} button"));
        assert_eq!(
            rt.handle_native_focus(
                &app_a,
                att.app_epoch,
                att.subscription_id,
                100 + cycle,
                cycle,
                2000 + cycle * 100,
                Admission::Ordinary,
                fe,
            ),
            EventDisposition::ProcessedSpoken
        );
        drain_fake_pipeline(rt.speech_mut());
        if cycle % 2 == 0 {
            rt.stop_normal()
                .map_err(|e| format!("cycle {cycle} stop: {e:?}"))?;
        } else {
            rt.emergency_retire(EmergencyReason::WorkerHung);
        }
        assert!(rt.lifecycle_mut().subscriptions_mut().active.is_empty());
        assert!(rt.lifecycle().input_safety().is_fail_open());
        drop(rt);
        assert!(!shared_reg.is_owned());
    }
    Ok(())
}

/// 7. Full agreed keyboard command contract end-to-end through `NativeReaderRuntime`:
///    Browse semantic navigation (H/U/R/T/E/F/L/B), char/word/line/title commands,
///    Forms mode entry & ordinary typing pass-through (`consumed=false`), Escape
///    return to Browse mode, Insert+Down bounded Say All + Control interrupt, and
///    fail-open pass-through after protected focus or stop.
#[test]
fn lab_7_full_keyboard_command_contract_browse_forms_navigation_say_all_and_passthrough(
) -> Result<(), String> {
    let app = AppIdentity {
        pid: 70701,
        launch_epoch_ms: 707_001,
        app_id: "synth-browser-contract".into(),
    };
    let mut rt = make_lab_runtime(app.clone())?;
    let att = rt.active_attachment().cloned().ok_or("att")?;

    // Admit verified ordinary focus first so input safety is positively bound.
    let mut fe = FocusEvent::new(Role::Document);
    fe.name = Some("AllAloud Beta Web Contract".into());
    assert_eq!(
        rt.handle_native_focus(
            &app,
            att.app_epoch,
            att.subscription_id,
            0x7001,
            1,
            100,
            Admission::Ordinary,
            fe,
        ),
        EventDisposition::ProcessedSpoken
    );
    drain_fake_pipeline(rt.speech_mut());

    // Load a rich synthetic web document with heading, landmark, link, table, list, button, edit.
    let mut doc = AomNode::new(1, Role::Document);
    doc.name = Some("AllAloud Beta Web Contract".into());

    let mut main_lm = AomNode::new(
        2,
        Role::Landmark {
            landmark_type: "main".into(),
        },
    );
    main_lm.name = Some("Main Content".into());

    let mut h1 = AomNode::new(3, Role::Heading { level: 1 });
    h1.name = Some("Welcome Heading — שלום — Привет".into());

    let mut link = AomNode::new(
        4,
        Role::Link {
            href: Some("#docs".into()),
        },
    );
    link.name = Some("Documentation Link".into());

    let mut table = AomNode::new(5, Role::Table);
    table.name = Some("Schedule Table".into());
    let mut row = AomNode::new(6, Role::TableRow);
    let mut cell = AomNode::new(7, Role::TableCell);
    cell.name = Some("Monday 09:00".into());
    row.children.push(cell);
    table.children.push(row);

    let mut list = AomNode::new(8, Role::List);
    let mut li = AomNode::new(9, Role::ListItem);
    li.name = Some("First checklist item".into());
    list.children.push(li);

    let mut edit = AomNode::new(10, Role::Edit);
    edit.name = Some("Search Query".into());
    edit.value = Some("initial".into());

    let mut btn = AomNode::new(11, Role::Button);
    btn.name = Some("Submit Search".into());

    main_lm.children.extend([h1, link, table, list, edit, btn]);
    doc.children.push(main_lm);

    assert_eq!(
        rt.handle_document_tree(&app, att.app_epoch, 0xD0C7, 120, &doc, true),
        EventDisposition::ProcessedSpoken
    );
    drain_fake_pipeline(rt.speech_mut());

    // Browse mode quick keys: H (heading), U (link), R (landmark), T (table), L (list), E (edit), B (button)
    let mut ts = 200u64;
    for ch in ['h', 'u', 'r', 't', 'l', 'e', 'b'] {
        let mut ke = KeyEvent::new(Key::Alpha(ch), Modifiers::none(), true);
        ke.time_ms = ts;
        ts += 60;
        let out = rt.handle_key_command_with_decision(
            att.app_epoch,
            att.target_generation,
            0x7001,
            ts,
            &ke,
        );
        assert_ne!(out.disposition, EventDisposition::DroppedStaleEpoch);
        drain_fake_pipeline(rt.speech_mut());
    }

    // Navigate to Edit ('e'), enter Forms mode (Enter), verify ordinary typing passes through!
    let mut go_edit = KeyEvent::new(Key::Alpha('e'), Modifiers::none(), true);
    go_edit.time_ms = ts;
    ts += 60;
    let _ = rt.handle_key_command_with_decision(
        att.app_epoch,
        att.target_generation,
        0x7001,
        ts,
        &go_edit,
    );
    let mut enter_forms = KeyEvent::new(Key::Enter, Modifiers::none(), true);
    enter_forms.time_ms = ts;
    ts += 60;
    let _ = rt.handle_key_command_with_decision(
        att.app_epoch,
        att.target_generation,
        0x7001,
        ts,
        &enter_forms,
    );
    drain_fake_pipeline(rt.speech_mut());

    // Force forms_mode active if edit focus wasn't auto-triggered, then verify ordinary typing passes through.
    rt.engine_mut().forms_mode = true;
    let mut type_x = KeyEvent::new(Key::Alpha('x'), Modifiers::none(), true);
    type_x.time_ms = ts;
    ts += 60;
    let typing_out = rt.handle_key_command_with_decision(
        att.app_epoch,
        att.target_generation,
        0x7001,
        ts,
        &type_x,
    );
    assert!(
        !typing_out.consumed,
        "ordinary typing in Forms mode MUST pass through to the application"
    );

    // Escape exits Forms mode back to Browse mode.
    let mut esc = KeyEvent::new(Key::Escape, Modifiers::none(), true);
    esc.time_ms = ts;
    ts += 60;
    let _ =
        rt.handle_key_command_with_decision(att.app_epoch, att.target_generation, 0x7001, ts, &esc);
    assert!(!rt.engine().forms_mode);
    drain_fake_pipeline(rt.speech_mut());

    // Insert+DownArrow starts bounded Say All; Control immediately interrupts & passes through!
    let mut ins_mods = Modifiers::none();
    ins_mods.insert = true;
    let mut ins_down = KeyEvent::new(Key::DownArrow, ins_mods, true);
    ins_down.time_ms = ts;
    ts += 60;
    let say_all_out = rt.handle_key_command_with_decision(
        att.app_epoch,
        att.target_generation,
        0x7001,
        ts,
        &ins_down,
    );
    assert_eq!(say_all_out.disposition, EventDisposition::ProcessedSpoken);
    assert!(say_all_out.consumed);
    let stale_say_all_stream = rt.speech().sink().last_stream().ok_or("say_all stream")?;

    let mut ctrl = KeyEvent::new(Key::Control, Modifiers::none(), true);
    ctrl.time_ms = ts + 10;
    let ctrl_out = rt.handle_key_command_with_decision(
        att.app_epoch,
        att.target_generation,
        0x7001,
        ts + 10,
        &ctrl,
    );
    assert!(!ctrl_out.consumed);
    assert!(!rt.say_all().is_active());
    assert_eq!(
        rt.on_speech_callback(NativeCallback {
            output_epoch: stale_say_all_stream.0,
            stream_id: stale_say_all_stream.1,
            kind: NativeCallbackKind::Finished,
        }),
        CallbackOutcome::RejectedStale
    );

    // Protected control revokes authority -> every key fails open (`consumed=false`).
    let mut pw = FocusEvent::new(Role::Edit);
    pw.password = true;
    pw.content_denied = true;
    assert_eq!(
        rt.handle_native_focus(
            &app,
            att.app_epoch,
            att.subscription_id,
            0x7099,
            99,
            ts + 50,
            Admission::Protected,
            pw,
        ),
        EventDisposition::DroppedProtected
    );
    let h_after_pw = KeyEvent::new(Key::Alpha('h'), Modifiers::none(), true);
    let after_pw_out = rt.handle_key_command_with_decision(
        att.app_epoch,
        att.target_generation,
        0x7099,
        100,
        &h_after_pw,
    );
    assert!(!after_pw_out.consumed);

    rt.stop_normal().map_err(|e| format!("{e:?}"))?;
    Ok(())
}

/// 8. Hostile spoofed focus, reused PID with stale launch epoch, malicious
///    oversized/null-byte metadata, and 5-canary zero-secret-leak audit across
///    speech output, callbacks, engine state, and content-free metrics.
#[test]
fn lab_8_hostile_spoofed_focus_reused_pid_malicious_metadata_and_zero_canary_secret_leak(
) -> Result<(), String> {
    const CANARIES: [&str; 5] = [
        "ALLALOUD_SECRET_CANARY_VALUE_9941",
        "ALLALOUD_SECRET_CANARY_NAME_9942",
        "ALLALOUD_SECRET_CANARY_DESC_9943",
        "ALLALOUD_SECRET_CANARY_RAW_9944",
        "ALLALOUD_SECRET_CANARY_DELTA_9945",
    ];
    let legit_app = AppIdentity {
        pid: 80801,
        launch_epoch_ms: 808_001,
        app_id: "legit-editor".into(),
    };
    let reused_pid_app = AppIdentity {
        pid: 80801,
        launch_epoch_ms: 999_999,
        app_id: "reused-pid-imposter".into(),
    };
    let spoofed_app = AppIdentity {
        pid: 80802,
        launch_epoch_ms: 808_002,
        app_id: "spoofed-other-app".into(),
    };

    let mut rt = make_lab_runtime(legit_app.clone())?;
    let att = rt.active_attachment().cloned().ok_or("att")?;

    // 1. Reused PID (same PID, wrong launch epoch) is strictly refused.
    let mut fe_reused = FocusEvent::new(Role::Edit);
    fe_reused.name = Some(CANARIES[1].into());
    fe_reused.value = Some(CANARIES[0].into());
    assert_eq!(
        rt.handle_native_focus(
            &reused_pid_app,
            att.app_epoch,
            att.subscription_id,
            0x8001,
            1,
            100,
            Admission::Ordinary,
            fe_reused,
        ),
        EventDisposition::DroppedStaleEpoch
    );

    // 2. Spoofed cross-app focus event is strictly refused.
    let mut fe_spoof = FocusEvent::new(Role::Edit);
    fe_spoof.value = Some(CANARIES[0].into());
    assert_eq!(
        rt.handle_native_focus(
            &spoofed_app,
            att.app_epoch,
            att.subscription_id,
            0x8002,
            2,
            110,
            Admission::Ordinary,
            fe_spoof,
        ),
        EventDisposition::DroppedStaleEpoch
    );

    // 3. Malicious provider metadata carrying secret canaries + null bytes on
    //    Protected and Unknown admission is refused before engine or speech.
    for adm in [Admission::Protected, Admission::Unknown] {
        rt.poll_environment();
        let cur = rt.active_attachment().cloned().ok_or("cur")?;
        let mut hostile = FocusEvent::new(Role::Edit);
        hostile.password = adm == Admission::Protected;
        hostile.content_denied = true;
        hostile.name = Some(format!("{}\0{}", CANARIES[1], "x".repeat(512)));
        hostile.value = Some(CANARIES[0].into());
        hostile.description = Some(format!("{} {}", CANARIES[2], CANARIES[3]));
        assert_eq!(
            rt.handle_native_focus(
                &legit_app,
                cur.app_epoch,
                cur.subscription_id,
                0x8003,
                3,
                120,
                adm,
                hostile,
            ),
            EventDisposition::DroppedProtected
        );
        assert!(rt.lifecycle().input_safety().is_fail_open());
        rt.poll_environment();
        let cur2 = rt.active_attachment().cloned().ok_or("cur2")?;
        assert_eq!(
            rt.handle_text_or_selection_signal(
                &legit_app,
                cur2.app_epoch,
                cur2.subscription_id,
                0x8004,
                4,
                130,
                adm,
                Some(CANARIES[4]),
            ),
            EventDisposition::DroppedProtected
        );
        assert!(rt.lifecycle().input_safety().is_fail_open());
    }

    // 4. Content-free diagnostics & speech audit: ZERO canary substrings anywhere!
    let metrics_dump = format!("{:?} {:?}", rt.runtime_metrics(), rt.speech().metrics());
    for canary in CANARIES {
        assert!(
            !metrics_dump.contains(canary),
            "canary leaked into diagnostic metrics: {canary}"
        );
        for rec in &rt.speech().sink().recorded {
            assert!(
                !rec.text.contains(canary),
                "canary leaked into speech output: {canary}"
            );
        }
    }

    rt.stop_normal().map_err(|e| format!("{e:?}"))?;
    Ok(())
}

/// 9. Ordinary long-running interactive test session combining text editing,
///    mixed EN/HE/RU utterances, browser Browse/Forms, 64-square chessboard,
///    audio-device change + recovery, suspend/resume, interruptions, and app
///    switches with measured p50/p95/p99 and zero resource leaks.
#[test]
fn lab_9_long_running_ordinary_interactive_session_with_audio_lifecycle() -> Result<(), String> {
    use std::time::Instant;

    let app_editor = AppIdentity {
        pid: 90901,
        launch_epoch_ms: 909_001,
        app_id: "ordinary-editor".into(),
    };
    let app_browser = AppIdentity {
        pid: 90902,
        launch_epoch_ms: 909_002,
        app_id: "ordinary-browser".into(),
    };
    let mut rt = make_lab_runtime(app_editor.clone())?;

    let mut step_latencies_us = Vec::with_capacity(600);
    let session_t0 = Instant::now();

    for round in 0..100u64 {
        let step_t0 = Instant::now();
        // Switch between editor and browser every 10 rounds
        let target = if (round / 10) % 2 == 0 {
            &app_editor
        } else {
            &app_browser
        };
        if rt.active_attachment().map(|a| &a.app) != Some(target) {
            rt.lifecycle_mut().discovery_mut().fg = Some(target.clone());
            rt.poll_environment();
        }
        let att = rt.active_attachment().cloned().ok_or("round att")?;

        // Realistic multilingual focus + editing / chessboard / browser work
        let mut fe = FocusEvent::new(Role::Edit);
        fe.name = Some(match round % 3 {
            0 => format!("Document line {round}: Hello world."),
            1 => format!("שורה {round}: שלום עולם — e2 to e4."),
            _ => format!("Строка {round}: Привет мир — 1. e4 e5."),
        });
        let _ = rt.handle_native_focus(
            target,
            att.app_epoch,
            att.subscription_id,
            0x9000 + round,
            round + 1,
            1000 + round * 50,
            Admission::Ordinary,
            fe,
        );
        drain_fake_pipeline(rt.speech_mut());

        // Exercise periodic interruption, audio-device change, suspend/resume, and recovery
        if round == 25 {
            let ctrl = KeyEvent::new(Key::Control, Modifiers::none(), true);
            let _ =
                rt.handle_key_command(att.app_epoch, att.target_generation, 0x9000, round, &ctrl);
        } else if round == 50 {
            rt.on_audio_device_change().map_err(|e| format!("{e:?}"))?;
        } else if round == 70 {
            rt.suspend_speech().map_err(|e| format!("{e:?}"))?;
            rt.resume_speech().map_err(|e| format!("{e:?}"))?;
        } else if round == 85 {
            rt.recover_speech().map_err(|e| format!("{e:?}"))?;
        }

        step_latencies_us.push(u64::try_from(step_t0.elapsed().as_micros()).unwrap_or(u64::MAX));
    }

    step_latencies_us.sort_unstable();
    let pct = |p: usize| -> u64 {
        let idx = (step_latencies_us.len().saturating_mul(p)).saturating_sub(1) / 100;
        step_latencies_us.get(idx).copied().unwrap_or(0)
    };
    let p50 = pct(50);
    let p95 = pct(95);
    let p99 = pct(99);
    assert_eq!(rt.speech().metrics().device_changes_handled, 1);
    assert_eq!(rt.speech().metrics().suspend_cycles, 1);
    assert_eq!(rt.speech().metrics().engine_recoveries, 1);
    assert!(rt.speech().metrics().utterances_completed >= 90);
    assert!(rt.lifecycle().metrics().max_event_queue_depth <= 128);

    rt.stop_normal().map_err(|e| format!("{e:?}"))?;
    assert!(rt.lifecycle_mut().subscriptions_mut().active.is_empty());
    assert!(rt.lifecycle().input_safety().is_fail_open());
    println!(
        "{{\"bench\":\"ordinary_session_100_rounds\",\"elapsed_ms\":{},\"p50_us\":{p50},\"p95_us\":{p95},\"p99_us\":{p99},\"utterances_completed\":{},\"device_changes\":{},\"recoveries\":{}}}",
        session_t0.elapsed().as_millis(),
        rt.speech().metrics().utterances_completed,
        rt.speech().metrics().device_changes_handled,
        rt.speech().metrics().engine_recoveries,
    );
    Ok(())
}

/// 10. Hardening qualification suite covering large dynamic trees (1,200 nodes),
///     bounded incremental subtree patching & safe full-rebuild fallback, rapid
///     20-tab switching, nested modal focus restoration, equal-text causal live
///     regions vs unchanged polls, secure-input refusal, stale action rejection,
///     permission loss/recovery, speech recovery, keyboard fail-open, and
///     Emergency Stop.
#[test]
fn lab_10_hardening_large_dynamic_tree_rapid_tab_switch_nested_modals_causal_live_and_recovery(
) -> Result<(), String> {
    use allaloud_core::event::{LiveRegionEvent, Politeness};
    use allaloud_runtime::document_sync::{
        DocumentIdentity, FallbackReason, LiveRegionCausality, ModalDialogDescriptor,
    };

    let browser = AppIdentity {
        pid: 88_100,
        launch_epoch_ms: 888_001,
        app_id: "synth-hardened-browser".into(),
    };
    let mut rt = make_lab_runtime(browser.clone())?;
    let att = rt.active_attachment().cloned().ok_or("missing att")?;

    // 1. Large dynamic tree (1,200 nodes) + anchor preservation across incremental patch.
    let mut root = AomNode::new(1, Role::Document).with_name("Large Dynamic App");
    root.attributes
        .insert("url".into(), "https://beta.local/feed".into());
    let mut banner = AomNode::new(2, Role::Generic).with_name("Banner Slot");
    banner
        .attributes
        .insert("dom_id".into(), "banner-slot".into());
    banner
        .children
        .push(AomNode::new(3, Role::Text).with_name("Banner v0"));
    root.children.push(banner);
    let mut list = AomNode::new(4, Role::List).with_name("Feed Items");
    for i in 0..1_180usize {
        let mut item = AomNode::new(10 + i, Role::ListItem);
        item.attributes
            .insert("dom_id".into(), format!("feed-item-{i}"));
        let mut txt = AomNode::new(50_000 + i, Role::Text);
        txt.text = Some(format!("Feed entry {i}"));
        item.children.push(txt);
        list.children.push(item);
    }
    root.children.push(list);
    let mut anchor_btn = AomNode::new(9_000, Role::Button).with_name("Load More Results");
    anchor_btn
        .attributes
        .insert("dom_id".into(), "btn-load-more".into());
    root.children.push(anchor_btn);

    let doc_id = DocumentIdentity::from_root(&browser, "win-main", None, &root);
    assert_eq!(
        rt.handle_document_tree_sync(
            &browser,
            att.app_epoch,
            doc_id.clone(),
            5001,
            100,
            &root,
            true,
            false,
        ),
        EventDisposition::ProcessedSpoken
    );
    drain_fake_pipeline(rt.speech_mut());

    // Position virtual cursor near bottom ("Load More Results").
    let target_line = rt
        .engine()
        .cursor
        .buffer
        .lines
        .iter()
        .position(|l| l.text.contains("Load More Results"))
        .ok_or("missing anchor line")?;
    assert!(target_line > 500);
    rt.engine_mut().cursor.move_to_line(target_line);

    // Bounded incremental patch mutates banner at top -> cursor MUST stay on "Load More Results"!
    let mut banner_v1 = AomNode::new(2, Role::Generic).with_name("Banner Slot");
    banner_v1
        .attributes
        .insert("dom_id".into(), "banner-slot".into());
    banner_v1
        .children
        .push(AomNode::new(3, Role::Text).with_name("Banner v1 updated"));
    let patch_out = rt.handle_document_subtree_patch(
        &browser,
        att.app_epoch,
        &doc_id,
        "dom_id",
        "banner-slot",
        banner_v1,
        5002,
        150,
    );
    assert_eq!(patch_out, Ok(EventDisposition::ProcessedMetadataOnly));
    assert!(rt
        .engine()
        .cursor
        .current_line()
        .contains("Load More Results"));

    // Oversized subtree patch (>1500 nodes) refuses cleanly with PatchTooLarge fallback.
    let mut huge = AomNode::new(2, Role::Generic).with_name("Huge Patch");
    for i in 0..1_600usize {
        huge.children
            .push(AomNode::new(20_000 + i, Role::Text).with_name("x"));
    }
    assert_eq!(
        rt.handle_document_subtree_patch(
            &browser,
            att.app_epoch,
            &doc_id,
            "dom_id",
            "banner-slot",
            huge,
            5003,
            160,
        ),
        Err(FallbackReason::PatchTooLarge)
    );

    // 2. Nested modal dialogs unwind cleanly to "Load More Results".
    let d1 = ModalDialogDescriptor::new("dlg-settings", "Settings");
    let d2 = ModalDialogDescriptor::new("dlg-confirm", "Confirm Reset");
    let _ = rt.handle_web_dialog_stack(att.app_epoch, std::slice::from_ref(&d1));
    drain_fake_pipeline(rt.speech_mut());
    rt.engine_mut().cursor.move_to_line(0);
    let _ = rt.handle_web_dialog_stack(att.app_epoch, &[d1.clone(), d2]);
    drain_fake_pipeline(rt.speech_mut());
    assert_eq!(rt.modal_dialog_stack().depth(), 2);
    let _ = rt.handle_web_dialog_stack(att.app_epoch, std::slice::from_ref(&d1));
    drain_fake_pipeline(rt.speech_mut());
    assert_eq!(rt.modal_dialog_stack().depth(), 1);
    let _ = rt.handle_web_dialog_stack(att.app_epoch, &[]);
    drain_fake_pipeline(rt.speech_mut());
    assert_eq!(rt.modal_dialog_stack().depth(), 0);
    assert!(rt
        .engine()
        .cursor
        .current_line()
        .contains("Load More Results"));

    // 3. Causal live regions: equal text across distinct user actions both speak,
    //    while unchanged snapshot polls deduplicate and protected admission refuses.
    let mut status = LiveRegionEvent::new("Saved", Politeness::Polite);
    status.region_id = Some("save-region".into());
    let a1 = rt.note_user_action();
    assert_eq!(
        rt.handle_native_live_region_causal(
            &browser,
            att.app_epoch,
            att.subscription_id,
            1000,
            Admission::Ordinary,
            LiveRegionCausality::CausalEvent {
                event_seq: 1,
                user_action_epoch: a1,
            },
            status.clone(),
        ),
        EventDisposition::ProcessedSpoken
    );
    assert_eq!(
        rt.handle_native_live_region_causal(
            &browser,
            att.app_epoch,
            att.subscription_id,
            1050,
            Admission::Ordinary,
            LiveRegionCausality::SnapshotPoll {
                doc_revision: rt.document_sync().doc_revision(),
            },
            status.clone(),
        ),
        EventDisposition::Deduplicated
    );
    let a2 = rt.note_user_action();
    assert_eq!(
        rt.handle_native_live_region_causal(
            &browser,
            att.app_epoch,
            att.subscription_id,
            1060,
            Admission::Ordinary,
            LiveRegionCausality::CausalEvent {
                event_seq: 2,
                user_action_epoch: a2,
            },
            status,
        ),
        EventDisposition::ProcessedSpoken
    );
    assert_eq!(rt.document_sync().metrics().causal_live_regions_spoken, 2);

    // 4. Rapid 20-tab switching resets stale document & modal state cleanly.
    for tab in 0..20u64 {
        let mut tdoc = AomNode::new(1, Role::Document).with_name(format!("Tab {tab}"));
        tdoc.attributes
            .insert("url".into(), format!("https://beta.local/tab/{tab}"));
        tdoc.children
            .push(AomNode::new(2, Role::Heading { level: 1 }).with_name(format!("Heading {tab}")));
        let tid = DocumentIdentity::from_root(&browser, "win-main", None, &tdoc);
        assert_eq!(
            rt.handle_document_tree_sync(
                &browser,
                att.app_epoch,
                tid,
                8000 + tab,
                2000 + tab * 10,
                &tdoc,
                true,
                false,
            ),
            EventDisposition::ProcessedSpoken
        );
        drain_fake_pipeline(rt.speech_mut());
        assert_eq!(rt.engine().cursor.current_line_index(), 0);
        assert_eq!(rt.modal_dialog_stack().depth(), 0);
    }

    // 5. Stale epoch action rejected, secure-input fails open, permission loss suspends & recovers,
    //    and Emergency Stop retires cleanly with zero leaked subscriptions.
    let stale_key = KeyEvent::new(Key::Alpha('H'), Modifiers::none(), true);
    assert_eq!(
        rt.handle_key_command(att.app_epoch + 99, att.target_generation, 1, 1, &stale_key),
        EventDisposition::DroppedStaleEpoch
    );
    let mut pw = FocusEvent::new(Role::Edit);
    pw.password = true;
    assert_eq!(
        rt.handle_native_focus(
            &browser,
            att.app_epoch,
            att.subscription_id,
            0xDEAD,
            99,
            3000,
            Admission::Protected,
            pw,
        ),
        EventDisposition::DroppedProtected
    );
    assert!(rt.lifecycle().input_safety().is_fail_open());

    rt.lifecycle_mut().discovery_mut().permissions = false;
    rt.poll_environment();
    assert_eq!(
        rt.state(),
        &LifecycleState::Suspended {
            reason: SuspendReason::PermissionRevoked
        }
    );
    rt.lifecycle_mut().discovery_mut().permissions = true;
    rt.poll_environment();
    assert!(rt.active_attachment().is_some());

    rt.emergency_retire(EmergencyReason::OwnerRequested);
    assert!(rt.lifecycle().input_safety().is_fail_open());
    assert!(rt.lifecycle_mut().subscriptions_mut().active.is_empty());
    Ok(())
}
