//! Real UIA text-action qualification through the existing bounded host.
//! Only the CI-owned private browser input is eligible. No keyboard hook,
//! physical IME, user browsing, new runtime, or acoustic claim.
use okur_core::{
    semantic_contract::*,
    settings::{Settings, Synthesizer},
    settings_layers::SettingsLayers,
    AomNode, Role, VirtualBuffer,
};
use okur_runtime::{
    command_admission::Composition,
    events::{LiveContext, ProviderHealth},
    host::{Config, ExitReason, ExitSender, Exits, Platform},
    native_requests::{NativeOperation, RequestTerminal},
    ui_host::{UiProcess, UiSpawner},
    EventSink, EventSource, MockKeyboardHook, RuntimeError, SilentSynthesizers,
};
use okur_windows::typed_text::{observed_composition, UiaTextOwner};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use xa11y_windows::uia_text;

const TITLE: &str = "AllAloud C0 Text Fixture";
const FIELD: &str = "AllAloud C0 synthetic text";
const INITIAL: &str = "A😀B";
const REPLACEMENT: &str = "Cé";

#[derive(Clone, Copy)]
enum Case {
    Select,
    Replace,
    Active,
    Unknown,
}

impl Case {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "select" => Ok(Self::Select),
            "replace" => Ok(Self::Replace),
            "active" => Ok(Self::Active),
            "unknown" => Ok(Self::Unknown),
            _ => Err("unknown fixed synthetic text case".into()),
        }
    }
}

fn err(value: impl std::fmt::Debug) -> String {
    format!("{value:?}")
}

// The harness supplies the exact private browser PID. Do not authorize a
// general native object from a PID or title: this fixture is a single
// precreated control with an exact synthetic name and actual UIA identity.
fn foreground(pid: u32) -> Result<isize, String> {
    let mut actual = 0u32;
    // SAFETY: structural, read-only native foreground queries.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid()
        || unsafe { GetWindowThreadProcessId(hwnd, Some(&mut actual)) } == 0
        || actual != pid
        || !crate::harness::foreground_title().starts_with(TITLE)
    {
        return Err("original private browser foreground unavailable".into());
    }
    Ok(hwnd.0 as isize)
}

fn initial_context() -> LiveContext {
    // Registration is for one owned synthetic fixture only, not a general
    // Windows C1 identity mapping or a production foreground resolver.
    let scope = Scope {
        session: SessionId::FIRST,
        provider: Some(ProviderInstanceId::FIRST),
        process: Some(ProcessIncarnation::FIRST),
        window: Some(WindowIncarnation::FIRST),
        root: None,
        document: None,
        focus: Some(FocusGeneration::FIRST),
    };
    let object = ObjectRef {
        scope: ObjectScope {
            session: scope.session,
            provider: ProviderInstanceId::FIRST,
            process: ProcessIncarnation::FIRST,
            window: WindowIncarnation::FIRST,
            root: None,
            generation: ObjectGeneration::FIRST,
        },
        token: ObjectToken::FIRST,
    };
    LiveContext {
        resolved: ScopeState {
            scope,
            object: Some(object),
            revision: Some(RevisionRef {
                object,
                revision: Revision::FIRST,
            }),
            text_revision: Some(TextRevisionRef {
                object,
                revision: TextRevision::FIRST,
            }),
        },
        permission: Permission::Granted,
        sensitivity: Sensitivity::Ordinary,
        editable: Fact::Known(true),
        health: ProviderHealth::Healthy,
    }
}

// Execute on the existing host's real registered provider lane. Keep the
// NativeOwner alive until the host has retired ingress during shutdown.
fn run_case(
    sink: &EventSink,
    pid: u32,
    case: Case,
    report: &mpsc::SyncSender<Result<(), String>>,
    stop: &AtomicBool,
) -> Result<(), String> {
    let _apartment = okur_windows::com::Mta::enter().map_err(err)?;
    let hwnd = foreground(pid)?;
    let automation = okur_windows::uia_capture::automation().map_err(err)?;
    let element = uia_text::focused_named(&automation, FIELD)
        .ok_or("original ordinary fixture element unavailable")?;
    let same = || {
        foreground(pid).ok() == Some(hwnd)
            && uia_text::is_current_ordinary_focus(&automation, &element)
    };
    if !same() {
        return Err("original fixture focus changed".into());
    }
    let composition = observed_composition(&element);
    let expected_composition = if matches!(case, Case::Active) {
        Composition::Active
    } else {
        Composition::Idle
    };
    if !matches!(case, Case::Unknown) && composition != expected_composition {
        return Err(format!(
            "native composition observed {composition:?}, expected {expected_composition:?}"
        ));
    }
    let pattern = if matches!(case, Case::Active | Case::Unknown) {
        None
    } else {
        Some(uia_text::text_pattern(&element).ok_or("native active-caret pattern unavailable")?)
    };
    let mut previous = if let Some(pattern) = &pattern {
        let state =
            uia_text::snapshot(pattern, 128).ok_or("original bounded native text unavailable")?;
        if state.text != INITIAL || state.caret != 0 || state.selection != (0..0) {
            return Err("original native fixture state mismatch".into());
        }
        Some(state.text)
    } else {
        // Active composition must be refused without reading its payload.
        None
    };
    let mut context = initial_context();
    let broker = sink.native_broker();
    let generation = sink.publish_live_contexts(0, &[context]).map_err(err)?;
    let owner = broker
        .register_owner(ProviderInstanceId::FIRST)
        .map_err(err)?;
    let result = (|| -> Result<(), String> {
        if !same() {
            return Err("original fixture changed before submit".into());
        }
        let target = context
            .resolved
            .object
            .ok_or("fixture object unavailable")?;
        let revision = context
            .resolved
            .text_revision
            .ok_or("fixture text revision unavailable")?;
        let id = RequestId::FIRST;
        let meta = RequestMeta {
            id,
            scope: context.resolved.scope,
            target: RequestTarget::Object(target),
            required_match: ScopeMatch::TextRevision,
            revision: context.resolved.revision,
            text_revision: Some(revision),
            deadline: broker
                .deadline_after(Duration::from_secs(2))
                .ok_or("native deadline unavailable")?,
            budget: Budget {
                max_items: 32,
                max_bytes: 512 * 1024,
                max_depth: 1,
            },
            cancellation: CancellationToken::new(),
            capability: if matches!(case, Case::Replace) {
                Capability::Edit
            } else {
                Capability::Select
            },
        };
        broker
            .submit(generation, meta, NativeOperation::TextAction)
            .map_err(err)?;
        let original = if matches!(case, Case::Replace) {
            TextRange::numeric(revision, OffsetUnit::Utf16, 0, 4)
        } else {
            TextRange::numeric(revision, OffsetUnit::Utf16, 1, 3)
        }
        .map_err(err)?;
        let adapter = UiaTextOwner {
            owner: &owner,
            broker: &broker,
            automation: &automation,
            element: &element,
            // Chrome's UIA composition query reported Idle during independently
            // observed browser composition. No independent native input-owner
            // composition witness is available in this lab entry. Refuse.
            independent_composition: &|| Composition::Unknown,
        };
        // Independent actual native text observations advance the fixture
        // revision only when its real text changes, never from the intent.
        let resolve = || -> Result<LiveContext, ErrorCode> {
            if !same() {
                return Err(ErrorCode::Stale);
            }
            if let (Some(pattern), Some(old)) = (&pattern, previous.as_mut()) {
                if observed_composition(&element) != Composition::Idle {
                    return Err(ErrorCode::Stale);
                }
                let state = uia_text::snapshot(pattern, 128).ok_or(ErrorCode::Unsupported)?;
                if *old != state.text {
                    *old = state.text;
                    let mut text = context.resolved.text_revision.ok_or(ErrorCode::Fault)?;
                    let mut object = context.resolved.revision.ok_or(ErrorCode::Fault)?;
                    text.revision = text.revision.checked_next().ok_or(ErrorCode::Fault)?;
                    object.revision = object.revision.checked_next().ok_or(ErrorCode::Fault)?;
                    context.resolved.text_revision = Some(text);
                    context.resolved.revision = Some(object);
                }
            }
            Ok(context)
        };
        let actual = match case {
            Case::Select | Case::Active | Case::Unknown => {
                adapter.select(id, original, None, resolve)
            }
            Case::Replace => adapter.replace_plain_value(id, original, REPLACEMENT, resolve),
        };
        let terminal = broker
            .take_terminal(ProviderInstanceId::FIRST, id)
            .map_err(err)?;
        if matches!(case, Case::Active | Case::Unknown) {
            if actual != Err(ErrorCode::Unsupported)
                || terminal != Some(RequestTerminal::Rejected(ErrorCode::Unsupported))
                || (matches!(case, Case::Active)
                    && observed_composition(&element) != Composition::Active)
            {
                return Err(format!(
                    "active native composition refusal mismatch: {actual:?}, {terminal:?}"
                ));
            }
        } else {
            let actual = actual.map_err(err)?;
            if !matches!(actual, RequestTerminal::ActionObserved(_)) || terminal != Some(actual) {
                return Err(format!(
                    "original action did not yield observed native receipt: {actual:?}"
                ));
            }
            let state = uia_text::snapshot(pattern.as_ref().ok_or("pattern lost")?, 128)
                .ok_or("independent native post-state unavailable")?;
            match case {
                Case::Select if state.text == INITIAL && state.selection == (1..5) => {}
                Case::Replace if state.text == REPLACEMENT && state.selection == (3..3) => {}
                _ => return Err("exact native post-state mismatch".into()),
            }
        }
        if broker.take_terminal(ProviderInstanceId::FIRST, id) != Err(ErrorCode::Stale)
            || broker.outstanding(ProviderInstanceId::FIRST).map_err(err)? != 0
            || broker
                .reserved_bytes(ProviderInstanceId::FIRST)
                .map_err(err)?
                != 0
        {
            return Err("original terminal or reservation not retired exactly once".into());
        }
        Ok(())
    })();
    report.send(result).map_err(err)?;
    // Original owner remains alive until the existing host stops ingress.
    while !stop.load(Ordering::Acquire) {
        thread::park_timeout(Duration::from_millis(5));
    }
    drop(owner);
    Ok(())
}

struct Source {
    pid: u32,
    case: Case,
    exit: ExitSender,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    drained: Arc<AtomicBool>,
}

impl EventSource for Source {
    fn start(&mut self, sink: EventSink) -> Result<(), RuntimeError> {
        let pid = self.pid;
        let case = self.case;
        let stop = self.stop.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        self.worker = Some(
            thread::Builder::new()
                .name("typed native fixture owner".into())
                .spawn(move || {
                    if let Err(error) = run_case(&sink, pid, case, &tx, &stop) {
                        let _ = tx.try_send(Err(error));
                    }
                })
                .map_err(|e| RuntimeError::EventSource(e.to_string()))?,
        );
        rx.recv_timeout(Duration::from_secs(12))
            .map_err(|e| RuntimeError::EventSource(e.to_string()))?
            .map_err(RuntimeError::EventSource)?;
        self.exit.send(ExitReason::EmergencyStop);
        Ok(())
    }

    fn stop(&mut self) -> Result<(), RuntimeError> {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            let deadline = Instant::now() + Duration::from_secs(3);
            while !worker.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(5));
            }
            if !worker.is_finished() {
                return Err(RuntimeError::EventSource(
                    "native fixture owner did not drain".into(),
                ));
            }
            worker
                .join()
                .map_err(|_| RuntimeError::EventSource("native fixture owner failed".into()))?;
            self.drained.store(true, Ordering::Release);
        }
        Ok(())
    }

    fn is_active(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|worker| !worker.is_finished())
    }
}

struct NoUi;
impl UiSpawner for NoUi {
    fn spawn(&self, _: &Path) -> Option<UiProcess> {
        None
    }
}

pub async fn run(pid: u32, case: &str) -> Result<(), String> {
    // The lab-only command is intentionally unusable on arbitrary fields.
    if std::env::var_os("ALLALOUD_CI_TYPED_TEXT_FIXTURE").as_deref()
        != Some(std::ffi::OsStr::new("1"))
    {
        return Err("typed text action is only a controlled CI fixture".into());
    }
    let case = Case::parse(case)?;
    let _ = foreground(pid)?;
    let exits = Exits::new();
    let drained = Arc::new(AtomicBool::new(false));
    let platform = Platform {
        keyboard_hook: Box::new(MockKeyboardHook::new()),
        event_source: Box::new(Source {
            pid,
            case,
            exit: exits.sender(),
            stop: Arc::new(AtomicBool::new(false)),
            worker: None,
            drained: drained.clone(),
        }),
        synthesizers: Arc::new(SilentSynthesizers),
        ui_spawner: Box::new(NoUi),
        actions: None,
        clock: None,
        sounds: None,
        start_options: None,
    };
    let mut settings = Settings::default();
    settings.voice.synthesizer = Synthesizer::NoSpeech;
    let config = Config {
        layers: SettingsLayers::with_global(&settings),
        settings,
        settings_folder: None,
        first_start: false,
        speech_log: None,
        buffer: VirtualBuffer::from_aom(&AomNode::new(0, Role::Document)),
        is_fixture: false,
        console: false,
    };
    let reason = okur_runtime::host::run(platform, config, exits)
        .await
        .map_err(err)?;
    if !drained.load(Ordering::Acquire) {
        return Err("native fixture worker was not joined".into());
    }
    if reason != ExitReason::EmergencyStop {
        return Err(format!("unexpected actual host exit: {reason:?}"));
    }
    println!("original native text receipt and owner drain verified");
    Ok(())
}
