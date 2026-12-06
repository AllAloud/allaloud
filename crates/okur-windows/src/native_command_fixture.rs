//! Isolated real-provider scalar command fixture. Only a private Chromium
//! button and synthetic, in-memory input ownership are used. No OS hook,
//! SendInput, real user focus claim, activation/action, W2 or acoustic proof.
use crate::document_ia2_fixture::{with_owned_button, OwnedButton, BUTTON_NAME};
use okur_core::semantic_contract::*;
use okur_runtime::command_admission::{
    CommandAdmission, CommandOutputOrigin, Composition, Eligibility, InputDecision, InputOrigin,
    InputOwner, KeySide, NativeAuthority, NativeInput, NativeWitness, OutputAvailability,
    OutputState, PhysicalKey, ReaderMode, ScalarQueryOutcome, SystemGesture, TerminalOutcome,
};
use okur_runtime::events::{LiveContext, LiveEnvelope, ProviderHealth};
use okur_runtime::hook::SharedHookMode;
use okur_runtime::host::{Config, ExitReason, ExitSender, Exits, Platform, SharedFocusOutput};
use okur_runtime::native_requests::{
    CommandQueryFacts, NativeBroker, NativeOperation, NativeOwner,
};
use okur_runtime::ui_host::{UiProcess, UiSpawner};
use okur_runtime::{
    EventSink, EventSource, HookCallback, KeyboardHook, RuntimeError, SilentSynthesizers,
};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{sync_channel, SyncSender},
        Arc,
    },
    task::{Wake, Waker},
    thread::{self, JoinHandle, Thread},
    time::{Duration, Instant},
};

fn error(value: impl std::fmt::Debug) -> String {
    format!("{value:?}")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Scenario {
    Complete,
    RevokeBeforeName,
}

struct State {
    scenario: Scenario,
    revoked: AtomicBool,
    stop: AtomicBool,
    armed: AtomicBool,
    terminal_seen: AtomicBool,
    paired: AtomicBool,
    output: AtomicUsize,
    terminals: AtomicUsize,
    calls: AtomicUsize,
    cleaned: AtomicBool,
    failed: AtomicBool,
    exit: ExitSender,
}
impl State {
    fn new(exit: ExitSender, scenario: Scenario) -> Self {
        Self {
            scenario,
            revoked: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            armed: AtomicBool::new(false),
            terminal_seen: AtomicBool::new(false),
            paired: AtomicBool::new(false),
            output: AtomicUsize::new(0),
            terminals: AtomicUsize::new(0),
            calls: AtomicUsize::new(0),
            cleaned: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            exit,
        }
    }
    fn fail(&self) {
        self.failed.store(true, Ordering::Release);
        self.exit.send(ExitReason::RuntimeFault);
    }
}

fn fixture_context() -> (LiveContext, SourceRef) {
    // Synthetic registration only, tied to the private fixture by its
    // native owner. Never encode HWND, native unique ID or replay identity.
    let scope = Scope {
        session: SessionId::FIRST,
        provider: Some(ProviderInstanceId::FIRST),
        process: Some(ProcessIncarnation::FIRST),
        window: Some(WindowIncarnation::FIRST),
        root: Some(RootIncarnation::FIRST),
        document: None,
        focus: Some(FocusGeneration::FIRST),
    };
    let object = ObjectRef {
        scope: ObjectScope {
            session: scope.session,
            provider: ProviderInstanceId::FIRST,
            process: ProcessIncarnation::FIRST,
            window: WindowIncarnation::FIRST,
            root: scope.root,
            generation: ObjectGeneration::FIRST,
        },
        token: ObjectToken::FIRST,
    };
    let context = LiveContext {
        resolved: ScopeState {
            scope,
            object: Some(object),
            revision: Some(RevisionRef {
                object,
                revision: Revision::FIRST,
            }),
            text_revision: None,
        },
        permission: Permission::Granted,
        sensitivity: Sensitivity::Ordinary,
        editable: Fact::Known(false),
        health: ProviderHealth::Healthy,
    };
    (
        context,
        SourceRef {
            session: scope.session,
            provider: scope.provider,
            source: SourceId::FIRST,
        },
    )
}

fn witness() -> NativeWitness {
    NativeWitness {
        input_epoch: 1,
        layout_revision: 1,
        scope: fixture_context().0.resolved.scope,
    }
}

struct OwnerWake(Thread);
impl Wake for OwnerWake {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

struct OwnerService<'a> {
    sink: &'a EventSink,
    broker: NativeBroker,
    owner: NativeOwner,
    context: LiveContext,
    source: SourceRef,
    generation: u64,
    epoch: u64,
    case: &'a OwnedButton<'a>,
}
impl OwnerService<'_> {
    fn current(&self) -> bool {
        (self.case.current)()
            && self.sink.document_epoch().current() == self.epoch
            && self
                .sink
                .live_lease(ProviderInstanceId::FIRST)
                .is_some_and(|lease| {
                    lease.generation == self.generation && lease.context == self.context
                })
    }

    fn service_one(&self, state: &State) -> Result<bool, String> {
        let pending = match self.owner.pending_command_request() {
            Ok(Some(pending)) => pending,
            Ok(None) | Err(ErrorCode::Busy) => return Ok(false),
            Err(code) => return Err(error(code)),
        };
        let target = self
            .context
            .resolved
            .object
            .ok_or("fixture object missing")?;
        let meta = &pending.request;
        // Compare the request with the original registration, never resolve
        // the request's own fields as the source of native authority.
        if !pending.typed_query
            || pending.operation != NativeOperation::Query
            || pending.original_generation != self.generation
            || meta.scope != self.context.resolved.scope
            || meta.target != RequestTarget::Object(target)
            || meta.revision != self.context.resolved.revision
            || meta.required_match != ScopeMatch::ObjectRevision
            || !matches!(meta.capability, Capability::Role | Capability::Name)
            || !self.current()
        {
            return Err("original typed fixture request not current".into());
        }
        // The original role has actually reached the existing reducer and
        // the second request is now pending. Revoke while the owner still
        // holds the original native object, before any second COM call.
        if state.scenario == Scenario::RevokeBeforeName && meta.capability == Capability::Name {
            if state.calls.load(Ordering::Acquire) != 1
                || state.revoked.swap(true, Ordering::AcqRel)
            {
                return Err("unexpected native dispatch after revocation".into());
            }
            self.sink
                .command_admission()
                .ok_or("fixture admission missing")?
                .disarm();
            // Existing broker reconciliation owns cancellation and terminal
            // delivery. Do not synthesize a terminal or invoke the Name query.
            return Ok(true);
        }
        self.owner
            .query_command(
                meta.id,
                self.context,
                CapabilityState::Supported,
                |permit| {
                    let current = || {
                        self.current()
                            && permit.result_is_current(&self.context.resolved, self.broker.now())
                    };
                    let acquire = || -> Result<CommandQueryFacts, ErrorCode> {
                        if !current() {
                            return Err(ErrorCode::Stale);
                        }
                        state.calls.fetch_add(1, Ordering::AcqRel);
                        match permit.request().capability {
                            Capability::Role => {
                                if self
                                    .case
                                    .button
                                    .role(current)
                                    .map_err(|_| ErrorCode::NativeFailure)?
                                    != 0x2b
                                {
                                    return Err(ErrorCode::Stale);
                                }
                                Ok(CommandQueryFacts::Role(ProviderFact {
                                    source: self.source,
                                    provider_kind: ProviderKind::Ia2,
                                    capability: Capability::Role,
                                    fact: Fact::Known(okur_core::Role::Button),
                                }))
                            }
                            Capability::Name => {
                                let units = BUTTON_NAME.encode_utf16().count();
                                let reply = self
                                    .case
                                    .button
                                    .fixture_button_name(units, current)
                                    .map_err(|_| ErrorCode::NativeFailure)?;
                                if !reply.iter().copied().eq(BUTTON_NAME.encode_utf16()) {
                                    return Err(ErrorCode::Stale);
                                }
                                let name = String::from_utf16(&reply)
                                    .map_err(|_| ErrorCode::InvalidBoundary)?;
                                Ok(CommandQueryFacts::Name(ProviderFact {
                                    source: self.source,
                                    provider_kind: ProviderKind::Ia2,
                                    capability: Capability::Name,
                                    fact: Fact::Known(name),
                                }))
                            }
                            _ => Err(ErrorCode::Unsupported),
                        }
                    };
                    let mut result = acquire();
                    let mut after = self.context;
                    if !current() {
                        result = Err(ErrorCode::Stale);
                        after.permission = Permission::Unknown;
                        after.sensitivity = Sensitivity::Unknown;
                    }
                    // Conservative fixture scalar charge; C1 independently measures
                    // owned facts. Opaque provider allocations are not qualified.
                    let usage = Usage {
                        items: 1,
                        bytes: 1024,
                        depth: 1,
                    };
                    let result = match result {
                        Ok(facts) => QueryResult::Complete {
                            facts,
                            revision: self.context.resolved.revision,
                        },
                        Err(code) => QueryResult::Error { code },
                    };
                    (after, usage, result)
                },
            )
            .map_err(error)?;
        Ok(true)
    }
}

fn native_owner_loop(
    sink: &EventSink,
    state: &Arc<State>,
    case: OwnedButton<'_>,
    ready: &SyncSender<Result<(), String>>,
) -> Result<(), String> {
    let (context, source) = fixture_context();
    let admission = sink
        .command_admission()
        .ok_or("shared command admission missing")?;
    let terminal_state = state.clone();
    admission
        .register_terminal_observer(Arc::new(move |record| {
            let count = terminal_state.terminals.fetch_add(1, Ordering::AcqRel);
            let role = record.scalar_queries.first().copied().flatten();
            let name = record.scalar_queries.get(1).copied().flatten();
            let role_complete = role.is_some_and(|step| {
                step.capability == Capability::Role
                    && step.source == Some(source)
                    && step.outcome == ScalarQueryOutcome::Complete
            });
            let expected = match terminal_state.scenario {
                Scenario::Complete => {
                    record.outcome == TerminalOutcome::Completed
                        && name.is_some_and(|step| {
                            step.capability == Capability::Name
                                && step.source == Some(source)
                                && step.outcome == ScalarQueryOutcome::Complete
                        })
                        && terminal_state.output.load(Ordering::Acquire) == 1
                }
                Scenario::RevokeBeforeName => {
                    terminal_state.revoked.load(Ordering::Acquire)
                        && record.outcome == TerminalOutcome::CancelledStale
                        && name.is_some_and(|step| {
                            step.capability == Capability::Name
                                && step.outcome == ScalarQueryOutcome::Rejected(ErrorCode::Stale)
                        })
                        && terminal_state.output.load(Ordering::Acquire) == 0
                }
            };
            if count != 0 || !role_complete || !expected {
                eprintln!("synthetic terminal mismatch: outcome={:?}, role={role:?}, name={name:?}, count={count}", record.outcome);
                terminal_state.fail();
            }
            // Publish terminal completion only after the structural evidence
            // and output witness above have been checked.
            terminal_state.terminal_seen.store(true, Ordering::Release);
        }))
        .map_err(error)?;

    let broker = sink.native_broker();
    let observed_at = broker.now();
    if !(case.current)() || case.button.role(case.current).map_err(error)? != 0x2b {
        return Err("original native button unavailable".into());
    }
    let generation = sink.publish_live_contexts(0, &[context]).map_err(error)?;
    sink.register_live_source(generation, source)
        .map_err(error)?;
    let owner = broker
        .register_owner(ProviderInstanceId::FIRST)
        .map_err(error)?;
    owner
        .register_command_waker(&Waker::from(Arc::new(OwnerWake(thread::current()))))
        .map_err(error)?;
    let epoch = sink.document_epoch().current();
    let mut focus = okur_core::FocusEvent::new(okur_core::Role::Button);
    focus.name = Some(BUTTON_NAME.into());
    let metadata = LiveMetadata {
        schema: LIVE_VERSION,
        source,
        source_seq: SourceSequence::FIRST,
        scope: context.resolved.scope,
        matching: ScopeMatch::ObjectRevision,
        observed_at,
        enqueued_at: broker.now(),
        causal: None,
        target: context.resolved.object,
        revision: context.resolved.revision,
        text_revision: None,
        sensitivity: Sensitivity::Ordinary,
    };
    let envelope = LiveEnvelope::new(
        generation,
        metadata,
        okur_core::AccessibilityEvent::Focus(focus),
    )
    .map_err(error)?;
    if !matches!(
        sink.send_live(envelope, &context.resolved, Some(epoch)),
        Admission::Accepted(_)
    ) {
        return Err("original synthetic focus observation rejected".into());
    }
    ready.send(Ok(())).map_err(error)?;
    let service = OwnerService {
        sink,
        broker,
        owner,
        context,
        source,
        generation,
        epoch,
        case: &case,
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    // Health refresh is allowed only before original commitment and while
    // the original fixture is independently current; never rearm a stale command.
    while !admission.ready_for_generation(generation) {
        if state.stop.load(Ordering::Acquire) || sink.is_closed() || Instant::now() >= deadline {
            return Err("fixture reducer readiness unavailable".into());
        }
        if !(case.current)() {
            return Err("fixture retired before commitment".into());
        }
        sink.publish_live_contexts(generation, &[context])
            .map_err(error)?;
        thread::park_timeout(Duration::from_millis(5));
    }
    let preparation = admission.begin_prepare().map_err(error)?;
    if !(case.current)() || case.button.role(case.current).map_err(error)? != 0x2b {
        return Err("original fixture lost before preparation".into());
    }
    sink.publish_live_contexts(generation, &[context])
        .map_err(error)?;
    let lease = sink
        .live_lease(ProviderInstanceId::FIRST)
        .ok_or("original lease unavailable")?;
    if lease.generation != generation || lease.context != context {
        return Err("original fixture lease changed".into());
    }
    admission
        .publish(
            preparation,
            Eligibility {
                observed_at: Instant::now(),
                lease,
                native: witness(),
                document_epoch: epoch,
                mode: ReaderMode::NativeFocus,
                composition: Composition::Idle,
                output: OutputAvailability::Usable,
                focus_read_supported: true,
                native_activate_supported: false,
                expires_at: lease.expires_at,
            },
        )
        .map_err(error)?;
    state.armed.store(true, Ordering::Release);

    // Existing broker only, one native owner; the waker merely unparks this
    // thread. No independent request queue or native action route.
    while !state.terminal_seen.load(Ordering::Acquire) {
        if state.stop.load(Ordering::Acquire)
            || state.failed.load(Ordering::Acquire)
            || sink.is_closed()
            || Instant::now() >= deadline
        {
            return Err("typed fixture command did not complete".into());
        }
        if !service.service_one(state)? {
            thread::park_timeout(Duration::from_millis(1));
        }
    }
    let expected_calls = if state.scenario == Scenario::Complete {
        2
    } else {
        1
    };
    let accounting = admission.accounting();
    if state.failed.load(Ordering::Acquire)
        || state.calls.load(Ordering::Acquire) != expected_calls
        || !accounting.balanced()
        || accounting.committed != 1
        || accounting.drained != 1
        || accounting.ready != 0
        || accounting.running != 0
        || accounting.terminal != 0
        || service
            .broker
            .outstanding(ProviderInstanceId::FIRST)
            .map_err(error)?
            != 0
        || service
            .broker
            .reserved_bytes(ProviderInstanceId::FIRST)
            .map_err(error)?
            != 0
    {
        return Err("typed native result/terminal accounting mismatch".into());
    }
    while !state.paired.load(Ordering::Acquire) {
        if state.failed.load(Ordering::Acquire)
            || state.stop.load(Ordering::Acquire)
            || Instant::now() >= deadline
        {
            return Err("fixture input releases did not drain".into());
        }
        thread::park_timeout(Duration::from_millis(1));
    }
    state.exit.send(ExitReason::Interrupted);
    // Retain the native owner until the host retires its original generation.
    while !state.stop.load(Ordering::Acquire) {
        if Instant::now() >= deadline {
            return Err("fixture host did not stop".into());
        }
        thread::park_timeout(Duration::from_millis(5));
    }
    if !sink.is_closed() {
        return Err("native owner stopped before host retirement".into());
    }
    Ok(())
}

fn join_fixture(worker: &mut Option<JoinHandle<Result<(), String>>>) -> Result<(), RuntimeError> {
    let deadline = Instant::now() + Duration::from_secs(2);
    while worker.as_ref().is_some_and(|worker| !worker.is_finished()) {
        if Instant::now() >= deadline {
            return Err(RuntimeError::EventSource(
                "fixture worker did not drain".into(),
            ));
        }
        thread::sleep(Duration::from_millis(5));
    }
    if let Some(worker) = worker.take() {
        worker
            .join()
            .map_err(|_| RuntimeError::EventSource("fixture worker panicked".into()))?
            .map_err(RuntimeError::EventSource)?;
    }
    Ok(())
}

struct FixtureSource {
    state: Arc<State>,
    worker: Option<JoinHandle<Result<(), String>>>,
}
impl EventSource for FixtureSource {
    fn start(&mut self, sink: EventSink) -> Result<(), RuntimeError> {
        let state = self.state.clone();
        let (ready_tx, ready_rx) = sync_channel(1);
        self.worker = Some(thread::spawn(move || {
            let result =
                with_owned_button(|case| native_owner_loop(&sink, &state, case, &ready_tx));
            match &result {
                Ok(()) => state.cleaned.store(true, Ordering::Release),
                Err(message) => {
                    eprintln!("owned native command fixture: {message}");
                    let _ = ready_tx.try_send(Err(message.clone()));
                    state.fail();
                }
            }
            result
        }));
        ready_rx
            .recv_timeout(Duration::from_secs(35))
            .map_err(|_| {
                RuntimeError::EventSource("owned native fixture startup timed out".into())
            })?
            .map_err(RuntimeError::EventSource)
    }
    fn stop(&mut self) -> Result<(), RuntimeError> {
        self.state.stop.store(true, Ordering::Release);
        join_fixture(&mut self.worker)
    }
    fn is_active(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|worker| !worker.is_finished())
    }
}

/// Test-only in-memory input owner. There is no OS hook, native injection,
/// keyboard capture, or actual input suppression. "Physical" is the
/// contract fixture's modeled origin, not native hardware evidence.
struct FixtureHook {
    state: Arc<State>,
    worker: Option<JoinHandle<Result<(), String>>>,
}
impl KeyboardHook for FixtureHook {
    fn start(&mut self, _: HookCallback) -> Result<(), RuntimeError> {
        Err(RuntimeError::Hook(
            "fixture must not enter legacy hook".into(),
        ))
    }
    fn supports_shared_admission(&self) -> bool {
        true
    }
    fn shared_hook_mode(&self) -> SharedHookMode {
        SharedHookMode::TypedFocus
    }
    fn start_shared(&mut self, mut owner: InputOwner) -> Result<(), RuntimeError> {
        use okur_core::input::{Key, KeyEvent, Modifiers};
        let state = self.state.clone();
        self.worker = Some(thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !state.armed.load(Ordering::Acquire) {
                if state.stop.load(Ordering::Acquire) || Instant::now() >= deadline {
                    state.fail();
                    return Err("fixture input readiness unavailable".into());
                }
                thread::sleep(Duration::from_millis(1));
            }
            let input = |key, code, down| NativeInput {
                physical: PhysicalKey {
                    device: Some(1),
                    code,
                    side: KeySide::Unspecified,
                },
                logical: KeyEvent::new(key, Modifiers::none(), down),
                authority: NativeAuthority::Current(witness()),
                origin: InputOrigin::Physical,
                system: SystemGesture::Eligible,
                composition: Composition::Idle,
                context_transition: false,
                modifier_local: true,
            };
            let result = (|| -> Result<(), String> {
                if !matches!(
                    owner.offer(&input(Key::Insert, 50, true)),
                    InputDecision::ConsumeLocal(_)
                ) {
                    return Err("synthetic modifier not accepted".into());
                }
                let mut down = input(Key::Tab, 1, true);
                down.logical.modifiers.insert = true;
                let InputDecision::ConsumeCommand { pair, .. } = owner.offer(&down) else {
                    return Err("synthetic focus command not committed".into());
                };
                if owner.offer(&input(Key::Tab, 1, false)) != InputDecision::ConsumeLocal(pair)
                    || !matches!(
                        owner.offer(&input(Key::Insert, 50, false)),
                        InputDecision::ConsumeLocal(_)
                    )
                {
                    return Err("synthetic pairing failed".into());
                }
                Ok(())
            })();
            if result.is_err() {
                state.fail();
            } else {
                state.paired.store(true, Ordering::Release);
            }
            // Keep exclusive input ownership until the host's actual stop.
            while !state.stop.load(Ordering::Acquire) && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(1));
            }
            result
        }));
        Ok(())
    }
    fn stop(&mut self) -> Result<(), RuntimeError> {
        self.state.stop.store(true, Ordering::Release);
        join_fixture(&mut self.worker)
    }
    fn is_active(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|worker| !worker.is_finished())
    }
}

struct FixtureOutput(Arc<State>);
impl SharedFocusOutput for FixtureOutput {
    fn attach(&mut self, admission: &CommandAdmission) -> Result<(), RuntimeError> {
        // Isolated synthetic output witness only. No production W2 route or
        // speech completion assertion follows from this fixture.
        admission
            .publish_output_state(OutputState {
                epoch: 1,
                availability: OutputAvailability::Usable,
            })
            .map_err(|_| RuntimeError::Speech("fixture output state rejected".into()))
    }
    fn submit(
        &mut self,
        origin: &CommandOutputOrigin,
        role: &ProviderFact<okur_core::Role>,
        name: &ProviderFact<String>,
    ) -> Result<(), ErrorCode> {
        if !origin.is_current()
            || origin.output_epoch() != 1
            || role.fact != Fact::Known(okur_core::Role::Button)
            || !matches!(&name.fact, Fact::Known(value) if value == BUTTON_NAME)
            || self.0.output.fetch_add(1, Ordering::AcqRel) != 0
        {
            self.0.fail();
            return Err(ErrorCode::Stale);
        }
        Ok(())
    }
}

struct NoUi;
impl UiSpawner for NoUi {
    fn spawn(&self, _: &Path) -> Option<UiProcess> {
        None
    }
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "isolated owned Chromium typed command fixture, no OS hook"]
async fn native_chromium_typed_role_name_through_host() -> Result<(), String> {
    run_fixture(Scenario::Complete).await
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "isolated owned Chromium typed command fixture, no OS hook"]
async fn native_chromium_revoked_before_name_dispatch() -> Result<(), String> {
    run_fixture(Scenario::RevokeBeforeName).await
}

async fn run_fixture(scenario: Scenario) -> Result<(), String> {
    use okur_core::settings::{Settings, Synthesizer};
    use okur_core::settings_layers::SettingsLayers;
    use okur_core::{AomNode, Role, VirtualBuffer};
    let exits = Exits::new();
    let state = Arc::new(State::new(exits.sender(), scenario));
    let mut settings = Settings::default();
    settings.voice.synthesizer = Synthesizer::NoSpeech;
    let platform = Platform {
        keyboard_hook: Box::new(FixtureHook {
            state: state.clone(),
            worker: None,
        }),
        event_source: Box::new(FixtureSource {
            state: state.clone(),
            worker: None,
        }),
        synthesizers: Arc::new(SilentSynthesizers),
        ui_spawner: Box::new(NoUi),
        actions: None,
        clock: None,
        sounds: None,
        start_options: None,
    };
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
    let outcome = okur_runtime::host::run_with_shared_focus_output(
        platform,
        config,
        exits,
        Box::new(FixtureOutput(state.clone())),
    )
    .await
    .map_err(error)?;
    assert_eq!(outcome, ExitReason::Interrupted);
    assert!(!state.failed.load(Ordering::Acquire));
    assert!(
        state.cleaned.load(Ordering::Acquire),
        "native provider cleanup not verified"
    );
    assert!(state.paired.load(Ordering::Acquire));
    let completed = scenario == Scenario::Complete;
    assert_eq!(state.revoked.load(Ordering::Acquire), !completed);
    assert_eq!(
        state.calls.load(Ordering::Acquire),
        if completed { 2 } else { 1 }
    );
    assert_eq!(state.output.load(Ordering::Acquire), usize::from(completed));
    assert_eq!(state.terminals.load(Ordering::Acquire), 1);
    Ok(())
}
