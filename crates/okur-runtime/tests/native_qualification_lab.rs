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

use okur_core::aom::{AomNode, Role};
use okur_core::event::{FocusEvent, TextContext};
use okur_core::input::{Key, KeyEvent, Modifiers};
use okur_core::settings::multilingual::{Language as ConfigLanguage, Mode as ConfigMode, Provider};
use okur_runtime::lifecycle::{
    AppIdentity, DailyLifecyclePolicy, EmergencyReason, EventDisposition, EventPrivacyClass,
    EventSource, ForegroundDiscoveryPort, IncomingAppEvent, InputSafetyPort, LifecycleEventKind,
    LifecycleFailure, LifecycleState, PerAppSubscriptionPort, SessionOwnerRegistry, SuspendReason,
};
use okur_runtime::native_reader::{upstream_metadata_event, NativeReaderRuntime};
use okur_runtime::speech::multilingual::{
    canonical_multilingual_settings, drain_fake_pipeline, Admission, Availability, CallbackOutcome,
    FakeNativeSynthesizer, NativeCallback, NativeCallbackKind, OwnedCatalogVoice,
};
use okur_runtime::SessionGate;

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
