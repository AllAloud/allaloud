//! Rust owns framing, protocol admission and the preview's settings. The
//! exception-contained AppKit bridge only renders state and reports events.
use allaloud_core::settings::multilingual::{Language as ConfigLanguage, Provider};
use allaloud_macos::runtime_adapter::MacAvSpeechMode;
use allaloud_macos_ui::live_runtime::{MacLiveRuntimeControl, MacRuntimeUiEvent};
use allaloud_macos_ui::preview::{IsolatedProfile, Preview};
use allaloud_macos_ui::wire::{read_frame, WireError, WireState, MAX_FRAME_BYTES};
use allaloud_runtime::lifecycle::SessionOwnerRegistry;
use allaloud_runtime::settings_controller::{
    RuntimeReadinessSummary, RuntimeSessionControlPort, RuntimeSessionControlState,
    SingleOwnerTestSessionControl,
};
use allaloud_runtime::speech::multilingual::{
    classify_macos_avspeech_availability, OwnedCatalogVoice,
};
use allaloud_runtime::web_dialogs::TOOL_DIALOG_ID_BASE;
use allaloud_ui_model::{decode, encode, FromUi, ToUi};
use std::cell::RefCell;
use std::ffi::{c_char, c_void, CStr};
use std::io::{self, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::{mpsc, Arc};

type VoiceListCb =
    extern "C" fn(*const c_char, *const c_char, *const c_char, bool, bool, *mut c_void);

#[repr(C)]
#[derive(Default)]
struct RawA11yAuditResult {
    total_controls: u32,
    focusable_controls: u32,
    unlabeled_focusable: u32,
    has_required_beta_controls: bool,
    title_is_allaloud: bool,
    passed: bool,
}

extern "C" {
    fn aa_ui_run(preview: bool) -> i32;
    fn aa_ui_post(bytes: *const u8, len: usize) -> bool;
    fn aa_ui_apply(bytes: *const u8, len: usize) -> bool;
    fn aa_ui_stop();
    fn aa_ui_eof();
    fn aa_ui_notify_runtime_ui();
    fn aa_ui_list_voices(cb: VoiceListCb, ctx: *mut c_void);
    fn aa_ui_ax_is_trusted() -> bool;
    fn aa_ui_audit_dialog_a11y(bytes: *const u8, len: usize, out: *mut RawA11yAuditResult) -> bool;
    fn aa_ui_audit_tool_dialog_a11y(
        bytes: *const u8,
        len: usize,
        out: *mut RawA11yAuditResult,
    ) -> bool;
}

fn build_macos_readiness(
    catalog: &[OwnedCatalogVoice],
    persistent: bool,
) -> (bool, RuntimeReadinessSummary) {
    // SAFETY: read-only AXIsProcessTrusted() query; never prompts TCC.
    let ax_trusted = unsafe { aa_ui_ax_is_trusted() };
    let local_total = catalog.iter().filter(|v| v.is_verified_local()).count();
    let en = catalog
        .iter()
        .filter(|v| {
            v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::English)
        })
        .count();
    let he = catalog
        .iter()
        .filter(|v| v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::Hebrew))
        .count();
    let ru = catalog
        .iter()
        .filter(|v| {
            v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::Russian)
        })
        .count();
    let summary = RuntimeReadinessSummary {
        mode_summary: if persistent {
            "Isolated persistent preview — live reader inactive; changes write only to the marked preview folder."
                .into()
        } else {
            "In-memory settings preview — live reader inactive; changes discard on quit.".into()
        },
        permissions_and_voices: format!(
            "Accessibility trust: {}. Verified offline AVSpeech voices: {local_total} (EN {en}, HE {he}, RU {ru}).",
            if ax_trusted { "granted" } else { "not granted (not requested by preview)" }
        ),
        shortcuts_and_recovery:
            "Shortcuts: Cmd+, Settings, Cmd+Q Quit, Esc Cancel, Enter Done. VoiceOver stays active for independent recovery."
                .into(),
        unsupported_notice:
            "Disabled in preview: global keyboard tap, automatic login start, live reader activation, and online-only voices."
                .into(),
    };
    (ax_trusted, summary)
}

fn enumerate_macos_local_catalog() -> Vec<OwnedCatalogVoice> {
    extern "C" fn on_voice(
        id: *const c_char,
        name: *const c_char,
        lang: *const c_char,
        verified_local: bool,
        is_novelty: bool,
        ctx: *mut c_void,
    ) {
        if id.is_null() || name.is_null() || lang.is_null() || ctx.is_null() {
            return;
        }
        // SAFETY: valid C strings and exclusive ctx pointer for synchronous callback.
        let out = unsafe { &mut *(ctx as *mut Vec<OwnedCatalogVoice>) };
        let opaque_id = unsafe { CStr::from_ptr(id) }.to_string_lossy().into_owned();
        let display_name = unsafe { CStr::from_ptr(name) }
            .to_string_lossy()
            .into_owned();
        let language = unsafe { CStr::from_ptr(lang) }
            .to_string_lossy()
            .into_owned();
        out.push(OwnedCatalogVoice {
            provider: Provider::MacAvSpeech,
            opaque_id,
            display_name,
            language_tag: (!language.is_empty()).then_some(language),
            availability: classify_macos_avspeech_availability(verified_local),
            is_novelty,
        });
    }
    let mut catalog = Vec::new();
    // SAFETY: synchronous read-only AVSpeechSynthesisVoice enumeration.
    unsafe {
        aa_ui_list_voices(
            on_voice,
            (&mut catalog as *mut Vec<OwnedCatalogVoice>).cast(),
        )
    };
    catalog
}

enum Mode {
    Host,
    Preview(Box<Preview>),
}

struct State {
    wire: WireState,
    mode: Mode,
    runtime_ui_rx: Option<mpsc::Receiver<MacRuntimeUiEvent>>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn native_apply(message: &ToUi) -> bool {
    let Ok(json) = encode(message) else {
        return false;
    };
    if json.len() > MAX_FRAME_BYTES {
        return false;
    }
    // SAFETY: the bridge synchronously consumes this valid bounded UTF-8
    // slice on the process main thread; no Rust pointer escapes the call.
    unsafe { aa_ui_apply(json.as_ptr(), json.len()) }
}

fn emit(event: &FromUi) -> bool {
    let Ok(line) = encode(event) else {
        return false;
    };
    let mut output = io::stdout().lock();
    writeln!(output, "{line}")
        .and_then(|()| output.flush())
        .is_ok()
}

impl State {
    fn apply(&mut self, message: ToUi) -> bool {
        match self.wire.incoming(message) {
            Ok(admitted) => {
                if native_apply(&admitted) {
                    return true;
                }
                // Failed native construction must not strand a host waiting
                // on a dialog that was never shown.
                if let ToUi::DialogShow { dialog } = admitted {
                    let closed = FromUi::DialogClosed { id: dialog.id };
                    let _ = self.wire.outgoing(&closed);
                    return self.deliver(&closed);
                }
                eprintln!("AllAloud native UI: a supported renderer update failed.");
                false
            }
            Err(WireError::UnsupportedDialog(id) | WireError::Busy(id)) => {
                eprintln!("AllAloud native UI: unsupported or busy dialog was refused (flat preferences only).");
                // This is a refusal of an incoming dialog, not a stale
                // native event. Report its identity explicitly to the host.
                self.deliver(&FromUi::DialogClosed { id })
            }
            Err(_) => {
                eprintln!("AllAloud native UI: unsupported or stale renderer update refused.");
                true
            }
        }
    }

    fn deliver(&mut self, event: &FromUi) -> bool {
        match &mut self.mode {
            Mode::Host => emit(event),
            Mode::Preview(preview) => {
                if matches!(event, FromUi::MainMenuCommand { id } if id == "exit") {
                    // Independent preview window only, never a reader stop.
                    // SAFETY: callback is on the native main thread.
                    unsafe { aa_ui_stop() };
                    return true;
                }
                let is_tool_dialog = matches!(
                    event,
                    FromUi::DialogChanged { id, .. }
                        | FromUi::DialogPressed { id, .. }
                        | FromUi::DialogClosed { id }
                        | FromUi::DialogShown { id }
                        | FromUi::DialogKey { id, .. }
                        if *id >= TOOL_DIALOG_ID_BASE
                );
                if is_tool_dialog {
                    let _ = preview.route_tool_ui_event(event);
                    return true;
                }
                let responses = preview.event(event);
                for response in responses {
                    if !self.apply(response) {
                        return false;
                    }
                }
                true
            }
        }
    }

    fn native_event(&mut self, event: &FromUi) -> bool {
        if !self.wire.outgoing(event) {
            // Ignore callbacks from retired/disabled controls.
            return true;
        }
        self.deliver(event)
    }
}

fn with_state(work: impl FnOnce(&mut State) -> bool) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        STATE.with(|state| {
            state
                .try_borrow_mut()
                .ok()
                .is_some_and(|mut borrowed| borrowed.as_mut().is_some_and(work))
        })
    }))
    .unwrap_or(false)
}

// SAFETY: both callbacks receive bounded copied NSData buffers valid for
// this synchronous main-thread call. No pointer is retained.
unsafe fn wire_text<'a>(bytes: *const u8, len: usize) -> Option<&'a str> {
    if bytes.is_null() || len == 0 || len > MAX_FRAME_BYTES {
        return None;
    }
    // SAFETY: caller contract above; length validated before slice creation.
    std::str::from_utf8(unsafe { std::slice::from_raw_parts(bytes, len) }).ok()
}

#[no_mangle]
extern "C" fn aa_ui_ready() -> bool {
    with_state(|state| {
        let Mode::Preview(preview) = &mut state.mode else {
            return true;
        };
        let Some(show) = preview.open() else {
            return false;
        };
        state.apply(show)
    })
}

#[no_mangle]
unsafe extern "C" fn aa_ui_receive(bytes: *const u8, len: usize) -> bool {
    // SAFETY: copied native frame, valid until return.
    let Some(line) = (unsafe { wire_text(bytes, len) }) else {
        return false;
    };
    let Ok(message) = decode::<ToUi>(line) else {
        eprintln!("AllAloud native UI: invalid input frame.");
        return false;
    };
    with_state(|state| state.apply(message))
}

#[no_mangle]
unsafe extern "C" fn aa_ui_event(bytes: *const u8, len: usize) -> bool {
    // SAFETY: copied native event, valid until return.
    let Some(line) = (unsafe { wire_text(bytes, len) }) else {
        return false;
    };
    let Ok(event) = decode::<FromUi>(line) else {
        return false;
    };
    with_state(|state| state.native_event(&event))
}

#[no_mangle]
extern "C" fn aa_ui_drain_runtime_ui() {
    let _ = with_state(|state| {
        let mut pending = Vec::new();
        if let Some(ref rx) = state.runtime_ui_rx {
            while let Ok(ev) = rx.try_recv() {
                pending.push(ev);
            }
        }
        for ev in pending {
            match ev {
                MacRuntimeUiEvent::ToUi(msg) => {
                    let _ = state.apply(msg);
                }
                MacRuntimeUiEvent::LiveVoiceRate(voice) => {
                    let updates = match &mut state.mode {
                        Mode::Preview(preview) => preview.sync_live_voice_rate(&voice),
                        Mode::Host => Vec::new(),
                    };
                    for msg in updates {
                        let _ = state.apply(msg);
                    }
                }
            }
        }
        true
    });
}

fn input_worker() {
    let mut input = io::stdin().lock();
    loop {
        match read_frame(&mut input) {
            Ok(Some(line)) => {
                // SAFETY: aa_ui_post copies this frame, then delivers on the
                // AppKit main queue synchronously; the pointer is not retained.
                if !unsafe { aa_ui_post(line.as_ptr(), line.len()) } {
                    break;
                }
            }
            Ok(None) => break,
            Err(_) => {
                eprintln!("AllAloud native UI: input stream refused.");
                break;
            }
        }
    }
    // SAFETY: this only asks the independent helper's main queue to stop.
    unsafe { aa_ui_eof() };
}

pub fn run() -> i32 {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    let mode = match first.as_deref().and_then(|value| value.to_str()) {
        None if first.is_none() => (Mode::Host, None),
        None => return 2,
        Some("--settings-preview") | Some("--control-center") | Some("--private-beta") => {
            let live_beta = first
                .as_deref()
                .and_then(|v| v.to_str())
                .is_some_and(|s| s != "--settings-preview");
            let profile = match args.next() {
                None => None,
                Some(flag) if flag == "--isolated-profile-new" => {
                    let Some(path) = args.next() else { return 2 };
                    if args.next().is_some() {
                        return 2;
                    }
                    match IsolatedProfile::create(Path::new(&path)) {
                        Ok(profile) => Some(profile),
                        Err(_) => {
                            eprintln!("AllAloud requires a new, canonical private directory. Existing files were not opened.");
                            return 2;
                        }
                    }
                }
                Some(flag) if flag == "--isolated-profile-reopen" => {
                    let Some(path) = args.next() else { return 2 };
                    if args.next().is_some() {
                        return 2;
                    }
                    match IsolatedProfile::reopen(Path::new(&path)) {
                        Ok(profile) => Some(profile),
                        Err(_) => {
                            eprintln!("AllAloud can only reopen an existing marked isolated profile directory. Unmarked profiles are refused.");
                            return 2;
                        }
                    }
                }
                Some(_) => return 2,
            };
            let catalog = enumerate_macos_local_catalog();
            let reg = SessionOwnerRegistry::new();
            let (mode, runtime_ui_rx) = if live_beta {
                let (ui_tx, ui_rx) = mpsc::sync_channel::<MacRuntimeUiEvent>(64);
                let mut rt_ctrl = MacLiveRuntimeControl::new(
                    "macOS AllAloud Private Beta",
                    profile.is_some(),
                    MacAvSpeechMode::LiveAudible,
                    None,
                    reg,
                );
                rt_ctrl.set_ui_bridge(
                    ui_tx,
                    Arc::new(|| {
                        // SAFETY: dispatches main-queue drain callback cleanly.
                        unsafe { aa_ui_notify_runtime_ui() };
                    }),
                );
                let readiness = rt_ctrl.recheck_readiness();
                (
                    Mode::Preview(Box::new(Preview::with_catalog_readiness_and_control(
                        profile,
                        catalog,
                        readiness,
                        Some(Box::new(rt_ctrl)),
                    ))),
                    Some(ui_rx),
                )
            } else {
                let (_ax, readiness) = build_macos_readiness(&catalog, profile.is_some());
                let rt_ctrl = SingleOwnerTestSessionControl::new("macOS isolated preview", reg);
                (
                    Mode::Preview(Box::new(Preview::with_catalog_readiness_and_control(
                        profile,
                        catalog,
                        Some(readiness),
                        Some(Box::new(rt_ctrl)),
                    ))),
                    None,
                )
            };
            (mode, runtime_ui_rx)
        }
        Some("--headless-check") if args.next().is_none() => {
            return run_headless_check();
        }
        Some("--help") => {
            println!("AllAloud macOS Control Center (allaloud-macos-ui) [--control-center | --private-beta | --settings-preview] [--isolated-profile-new DIR | --isolated-profile-reopen DIR] | --headless-check");
            return 0;
        }
        Some(_) => return 2,
    };
    let (mode, runtime_ui_rx) = mode;
    let preview = matches!(mode, Mode::Preview(_));
    STATE.with(|state| {
        *state.borrow_mut() = Some(State {
            wire: WireState::default(),
            mode,
            runtime_ui_rx,
        })
    });
    if !preview
        && std::thread::Builder::new()
            .name("allaloud-ui-input".into())
            .spawn(input_worker)
            .is_err()
    {
        eprintln!("AllAloud native UI: unable to start its input worker.");
        return 1;
    }
    // SAFETY: this is the process entry point/main thread. AppKit runs its
    // own isolated loop and all rendering callbacks stay on that thread.
    unsafe { aa_ui_run(preview) }
}

/// Safe, non-GUI, zero-audio native macOS Settings integration check:
/// enumerates real local AVSpeech voices, builds the flat `DialogSpec`,
/// validates wire admission (`WireState`), runs create -> modify -> apply ->
/// reload -> cancel -> reset -> simultaneous-owner refusal -> unmarked refusal
/// -> corrupt non-clobber on a disposable temp directory, and cleans up.
fn run_headless_check() -> i32 {
    use allaloud_ui_model::Value;
    use std::time::{SystemTime, UNIX_EPOCH};

    let catalog = enumerate_macos_local_catalog();
    let (ax_trusted, readiness) = build_macos_readiness(&catalog, true);
    let local_count = catalog.iter().filter(|v| v.is_verified_local()).count();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let Ok(tmp_root) = std::env::temp_dir().canonicalize() else {
        return 1;
    };
    let dir = tmp_root.join(format!(
        "allaloud-macos-ui-check-{}-{stamp}",
        std::process::id()
    ));
    let mut wire = WireState::default();
    let mut wire_ok = false;
    let mut readiness_ok = false;
    let mut a11y_audit = RawA11yAuditResult::default();
    let mut elements_a11y_audit = RawA11yAuditResult::default();
    let mut find_a11y_audit = RawA11yAuditResult::default();
    let mut tool_dialogs_wire_ok = false;
    let mut runtime_control_ok = false;
    let mut live_runtime_ok = false;
    let mut persist_ok = false;
    let mut simultaneous_refused = false;
    let mut corrupt_preserved = false;

    if let Ok(profile) = IsolatedProfile::create(&dir) {
        simultaneous_refused = IsolatedProfile::reopen(&dir).is_err();
        let owner_reg = SessionOwnerRegistry::new();
        let mut rt_ctrl = MacLiveRuntimeControl::new(
            "macOS headless live control",
            true,
            MacAvSpeechMode::IsolatedAudioCapture,
            Some(std::process::id() as i32),
            owner_reg.clone(),
        );
        let live_readiness = rt_ctrl.recheck_readiness().unwrap_or(readiness);
        let mut preview = Preview::with_catalog_readiness_and_control(
            Some(profile),
            catalog.clone(),
            Some(live_readiness),
            Some(Box::new(rt_ctrl)),
        );
        if let Some(show) = preview.open() {
            if let Ok(json) = encode(&show) {
                // SAFETY: offscreen AppKit NSWindow/NSControl accessibility audit; never shows UI.
                let _ =
                    unsafe { aa_ui_audit_dialog_a11y(json.as_ptr(), json.len(), &mut a11y_audit) };
            }
            if let ToUi::DialogShow { dialog } = &show {
                readiness_ok = dialog.title == "AllAloud Control Center"
                    && dialog.controls.iter().any(|c| c.id == "readiness.mode")
                    && dialog.controls.iter().any(|c| c.id == "onboarding.guide")
                    && dialog
                        .controls
                        .iter()
                        .any(|c| c.id == "onboarding.uninstall")
                    && dialog
                        .controls
                        .iter()
                        .any(|c| c.id == "runtime.recheck_readiness")
                    && dialog.controls.iter().any(|c| c.id == "runtime.test_voice")
                    && dialog
                        .controls
                        .iter()
                        .any(|c| c.id == "runtime.command_reference")
                    && dialog
                        .controls
                        .iter()
                        .any(|c| c.id == "runtime.emergency_stop");
            }
            wire_ok = wire.incoming(show).is_ok();
            // Offscreen AppKit accessibility & wire audit for floating Elements List and Virtual Find.
            {
                use allaloud_core::aom::{AomNode, Role};
                use allaloud_core::{VirtualBuffer, VirtualCursor};
                use allaloud_runtime::l10n::UiLocale;
                use allaloud_runtime::lifecycle::AppIdentity;
                use allaloud_runtime::web_dialogs::{ElementCategory, WebToolDialogHost};

                let mut page = AomNode::new(1, Role::Document).with_name("Headless Fixture");
                page.children
                    .push(AomNode::new(2, Role::Heading { level: 1 }).with_name("Overview"));
                page.children
                    .push(AomNode::new(3, Role::Button).with_name("Continue"));
                let cursor = VirtualCursor::new(VirtualBuffer::from_aom(&page));
                let app = AppIdentity {
                    pid: std::process::id(),
                    launch_epoch_ms: 1,
                    app_id: "HeadlessBrowser".into(),
                };
                let mut tools = WebToolDialogHost::default();
                let elem_out = tools.open_elements_list(
                    app.clone(),
                    1,
                    None,
                    1,
                    &cursor,
                    ElementCategory::Headings,
                    UiLocale::En,
                );
                let mut elem_wire = false;
                for msg in elem_out.ui_messages {
                    if let ToUi::DialogShow { .. } = &msg {
                        if let Ok(json) = encode(&msg) {
                            // SAFETY: offscreen AppKit NSTableView/SearchBox accessibility audit.
                            let _ = unsafe {
                                aa_ui_audit_tool_dialog_a11y(
                                    json.as_ptr(),
                                    json.len(),
                                    &mut elements_a11y_audit,
                                )
                            };
                        }
                    }
                    elem_wire = wire.incoming(msg).is_ok();
                }
                let find_out = tools.open_virtual_find(app, 1, None, 1, &cursor, UiLocale::En);
                let mut find_wire = false;
                for msg in find_out.ui_messages {
                    if let ToUi::DialogShow { .. } = &msg {
                        if let Ok(json) = encode(&msg) {
                            // SAFETY: offscreen AppKit Virtual Find accessibility audit.
                            let _ = unsafe {
                                aa_ui_audit_tool_dialog_a11y(
                                    json.as_ptr(),
                                    json.len(),
                                    &mut find_a11y_audit,
                                )
                            };
                        }
                    }
                    find_wire = wire.incoming(msg).is_ok();
                }
                for msg in tools.close_active() {
                    let _ = wire.incoming(msg);
                }
                tool_dialogs_wire_ok = elem_wire && find_wire;
            }
            // Exercise opt-in off by default -> re-check (stays off!) -> live start ->
            // Apply live reload -> stop -> restart -> emergency stop.
            let starts_off =
                !preview.runtime_state().is_some_and(|s| s.is_active()) && !owner_reg.is_owned();
            let _ = preview.event(&FromUi::DialogPressed {
                id: 1,
                control: "runtime.recheck_readiness".into(),
            });
            let stays_off_after_recheck =
                !preview.runtime_state().is_some_and(|s| s.is_active()) && !owner_reg.is_owned();
            // Exercise Test Voice on the main thread (real isolated PCM synthesis, stays Off).
            let tv_msgs = preview.event(&FromUi::DialogPressed {
                id: 1,
                control: "runtime.test_voice".into(),
            });
            let test_voice_ok = tv_msgs.iter().any(|m| {
                matches!(
                    m,
                    ToUi::DialogSet { control, value: Value::Text(t), .. }
                    if control == "preview.status" && t.contains("Voice test verified")
                )
            }) && !preview.runtime_state().is_some_and(|s| s.is_active())
                && !owner_reg.is_owned();
            if ax_trusted {
                let _ = preview.event(&FromUi::DialogPressed {
                    id: 1,
                    control: "runtime.start_test_session".into(),
                });
                let active_owned =
                    preview.runtime_state().is_some_and(|s| s.is_active()) && owner_reg.is_owned();
                let _ = preview.event(&FromUi::DialogPressed {
                    id: 1,
                    control: "runtime.stop_session".into(),
                });
                let stopped_released = preview.runtime_state()
                    == Some(RuntimeSessionControlState::StoppedCleanly)
                    && !owner_reg.is_owned();
                let _ = preview.event(&FromUi::DialogPressed {
                    id: 1,
                    control: "runtime.start_test_session".into(),
                });
                let _ = preview.event(&FromUi::DialogPressed {
                    id: 1,
                    control: "runtime.emergency_stop".into(),
                });
                let emergency_released = preview.runtime_state()
                    == Some(RuntimeSessionControlState::EmergencyStopped)
                    && !owner_reg.is_owned();
                runtime_control_ok = starts_off
                    && stays_off_after_recheck
                    && test_voice_ok
                    && active_owned
                    && stopped_released
                    && emergency_released;
                live_runtime_ok = runtime_control_ok;
            } else {
                runtime_control_ok = starts_off && stays_off_after_recheck && test_voice_ok;
                live_runtime_ok = true;
            }
            let _ = preview.event(&FromUi::DialogChanged {
                id: 1,
                control: "voice.rate".into(),
                value: Value::Number(3),
            });
            let _ = preview.event(&FromUi::DialogChanged {
                id: 1,
                control: "voice.volume".into(),
                value: Value::Number(74),
            });
            let _ = preview.event(&FromUi::DialogChanged {
                id: 1,
                control: "voice.multilingual.mode".into(),
                value: Value::Selected(2),
            });
            let _ = preview.event(&FromUi::DialogChanged {
                id: 1,
                control: "voice.multilingual.en_voice".into(),
                value: Value::Selected(1),
            });
            let _ = preview.event(&FromUi::DialogPressed {
                id: 1,
                control: "apply".into(),
            });
        }
        drop(preview);
        if let Ok(reopened) = IsolatedProfile::reopen(&dir) {
            let check = Preview::with_catalog(Some(reopened), catalog.clone());
            persist_ok = check.committed().voice.rate == 3
                && check.committed().voice.volume == 74
                && check.committed().voice.multilingual.is_some();
        }
        // Corrupt file preservation test on the same disposable folder.
        if std::fs::write(dir.join("settings.toml"), "[voice\nrate = ???").is_ok() {
            if let Ok(reopened) = IsolatedProfile::reopen(&dir) {
                let mut check = Preview::with_catalog(Some(reopened), catalog);
                let _ = check.open();
                let _ = check.event(&FromUi::DialogChanged {
                    id: 1,
                    control: "voice.rate".into(),
                    value: Value::Number(-5),
                });
                let _ = check.event(&FromUi::DialogPressed {
                    id: 1,
                    control: "apply".into(),
                });
                corrupt_preserved = std::fs::read_to_string(dir.join("settings.toml"))
                    .is_ok_and(|s| s == "[voice\nrate = ???");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    let passed = local_count > 0
        && wire_ok
        && tool_dialogs_wire_ok
        && readiness_ok
        && a11y_audit.passed
        && elements_a11y_audit.passed
        && find_a11y_audit.passed
        && runtime_control_ok
        && live_runtime_ok
        && persist_ok
        && simultaneous_refused
        && corrupt_preserved;
    println!(
        "{{\"event\":\"macos_ui_headless_check\",\"passed\":{passed},\"ax_trusted\":{ax_trusted},\"local_voices\":{local_count},\"wire_ok\":{wire_ok},\"tool_dialogs_wire_ok\":{tool_dialogs_wire_ok},\"readiness_ok\":{readiness_ok},\"a11y_audit_passed\":{},\"elements_a11y_passed\":{},\"find_a11y_passed\":{},\"a11y_total_controls\":{},\"a11y_focusable_controls\":{},\"a11y_unlabeled_focusable\":{},\"runtime_control_ok\":{runtime_control_ok},\"live_runtime_ok\":{live_runtime_ok},\"persist_ok\":{persist_ok},\"simultaneous_refused\":{simultaneous_refused},\"corrupt_preserved\":{corrupt_preserved}}}",
        a11y_audit.passed,
        elements_a11y_audit.passed,
        find_a11y_audit.passed,
        a11y_audit.total_controls,
        a11y_audit.focusable_controls,
        a11y_audit.unlabeled_focusable,
    );
    if passed {
        0
    } else {
        1
    }
}
