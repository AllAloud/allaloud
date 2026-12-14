//! The screen reader running: the engine with its speech, its keyboard hook and its
//! accessibility events, from start to exit, on any system ([`run`]). The system's own start
//! (one copy per desktop, its control pipe, the session's end) is the program's: it hands this
//! its ports ([`Platform`]) and every way out ([`Exits`]), and ends the process once [`run`]
//! returns.

use okur_core::actions::ApplicationActions;
use okur_core::settings::{Settings, StartOptions};
use okur_core::settings_layers::SettingsLayers;
use okur_core::{input::KeyAction, AccessibilityEvent, AomNode, ScreenReaderEngine, VirtualBuffer};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use self::committed_reading::HostReading;
use crate::command_admission::{
    CommandAdmission, CommandOutputOrigin, CommandReducer, CommandWork, FocusRead, FocusReadPoll,
    TerminalOutcome, TerminalRecord,
};
use crate::command_profile::CommandProfile;
use crate::events::document_publication::DocumentReadingBinding;
use crate::settings_file::{BackgroundStore, SettingsFolder};
use crate::speech::output_port::{FocusOutput, OutputConnection, OutputPort, Route};
use crate::ui_host::{ProcessUiHost, UiSpawner};
use crate::{
    EventSink, EventSource, KeyboardHook, RuntimeError, SpeechLog, SpeechThread,
    SynthesizerFactory, TtsManager,
};
use okur_core::semantic_contract::{DocumentAdmissionError, ErrorCode, SessionId};
use okur_core::settings::SayAllUnit;

/// What starts a system's application actions, given where their answers go.
pub type ActionsStart = Box<dyn FnOnce(EventSink) -> Box<dyn ApplicationActions> + Send>;

/// What a system gives the runtime: its ports, and what the engine acts and hears through.
pub struct Platform {
    pub keyboard_hook: Box<dyn KeyboardHook>,
    pub event_source: Box<dyn EventSource>,
    pub synthesizers: Arc<dyn SynthesizerFactory>,
    pub ui_spawner: Box<dyn UiSpawner>,
    /// What acts on applications for the engine (Enter on an edit focuses it, Enter or Space on
    /// a control activates it), started with where its answers go.
    pub actions: Option<ActionsStart>,
    /// Say System Time in the user's locale formats.
    pub clock: Option<Box<dyn okur_core::clock::Clock>>,
    /// A notification rule's sound.
    pub sounds: Option<Box<dyn okur_core::sound::SoundOutput>>,
    /// Settings Center's start options (Okur after sign-in, at the sign-in screen).
    pub start_options: Option<Box<dyn StartOptions>>,
}

/// W2-owned narrow semantic output integration. The host does not route
/// these facts into the old untagged SpeechThread. A successful submit
/// means W2 accepted bounded semantic output, never an acoustic effect.
pub trait SharedFocusOutput: Send {
    /// Register the shared output epoch publisher and independent stop
    /// observer before input may arm. Do not publish synthetic availability.
    fn attach(&mut self, admission: &CommandAdmission) -> Result<(), RuntimeError>;

    /// Must be bounded, nonblocking and original-origin fenced by W2.
    /// These scalar facts are partial focus information, not a complete
    /// state/value/hint announcement. Never retain borrowed data or log it.
    fn submit(
        &mut self,
        origin: &CommandOutputOrigin,
        role: &okur_core::semantic_contract::ProviderFact<okur_core::Role>,
        name: &okur_core::semantic_contract::ProviderFact<String>,
    ) -> Result<(), okur_core::semantic_contract::ErrorCode>;
}

/// Existing native document and selected output owner, explicitly supplied
/// for the shared-reading qualification entry. No access to C1 dequeue,
/// legacy speech, or a second scheduler. All methods must be bounded and
/// nonblocking; native operations stay on their existing registered owner.
pub trait SharedReadingOwner {
    /// Receive the one host-registered W2 port before the input hook starts.
    fn attach(&mut self, sink: &EventSink, port: &OutputPort) -> Result<(), RuntimeError>;
    /// Explicit opt-in only after actual initial verified selected profile
    /// and bounded catalog are attached to the original owner.
    fn selected_profile_control(
        &mut self,
    ) -> Option<Box<dyn okur_core::settings::selected_profile::SelectedProfileControl>> {
        None
    }
    /// Explicit native opt-in to the one-way private preview settings
    /// transition. A legacy or document-only owner cannot opt in merely
    /// by attaching an output port.
    fn supports_preview_settings(&self) -> bool {
        false
    }
    /// Called only after the original reading and shared output inventory
    /// have drained. The original owner independently verifies actual
    /// native release and that its selected endpoint can remain available
    /// while the private UI is foreground. No new document acquisition.
    /// Busy retains the same transition; never repeat an invoked action.
    fn preview_settings_ready(&mut self) -> Result<bool, ErrorCode> {
        Err(ErrorCode::Unsupported)
    }
    /// Supply the actual W3 identity pin for an installed original document.
    /// No guessed revision, generation, or reconstructed native context.
    fn ready_binding(&mut self) -> Result<Option<Arc<DocumentReadingBinding>>, ErrorCode>;
    /// Service original acquisition, exact native receipts and selected
    /// priority output. With a retired reading, withdraw its exact demand
    /// and drain the original native receipts before releasing ownership.
    /// This is invoked outside the engine/lifecycle locks. On Busy retain
    /// the exact original operation and do not repeat a native invocation.
    fn poll(&mut self, reading: Option<&mut HostReading>) -> Result<(), ErrorCode>;
    /// Independent native-owner drain observation, never a stop request.
    /// Some identifies the original retired reading only; unrelated
    /// focus/notification output must not delay its retirement. None is
    /// the entire owner during shutdown. Retain native acquisition credits
    /// and backing until actual release. Busy is not evidence of drain.
    fn native_drained(&mut self, reading: Option<&HostReading>) -> Result<bool, ErrorCode>;
}

struct ReadingRoute<O: SharedReadingOwner + ?Sized> {
    owner: Box<O>,
    connection: OutputConnection,
    ready: Option<Arc<DocumentReadingBinding>>,
    current: Option<HostReading>,
}

impl<O: SharedReadingOwner + ?Sized> ReadingRoute<O> {
    fn refresh_ready(
        &mut self,
        admission: &CommandAdmission,
        generation: u64,
        epoch: Option<u64>,
    ) -> bool {
        // Busy preserves the previously published exact pin. An explicit
        // replacement or unavailable binding does not: two transfers can
        // have identical document revisions and C0 generation.
        let replacement = match self.owner.ready_binding() {
            Ok(Some(binding)) => match binding.validate(admission) {
                Ok(()) => Some(Some(binding)),
                Err(DocumentAdmissionError::WouldBlock) => None,
                Err(_) => Some(None),
            },
            Err(ErrorCode::Busy) => None,
            _ => Some(None),
        };
        if let Some(next) = replacement {
            if self
                .ready
                .as_ref()
                .is_some_and(|old| next.as_ref().is_none_or(|new| !Arc::ptr_eq(old, new)))
            {
                admission.disarm();
            }
            self.ready = next;
        }
        if self.ready.as_ref().is_some_and(|binding| {
            let origin = binding.origin();
            origin.generation != generation || Some(origin.document_epoch) != epoch
        }) {
            admission.disarm();
            self.ready = None;
        }
        if let Some(reading) = self.current.as_mut() {
            if self
                .ready
                .as_ref()
                .is_none_or(|binding| !reading.matches_binding(binding))
            {
                // Retirement is logical only. The original owner retains
                // its transaction, demand and native receipts until drain.
                reading.retire();
            }
        }
        self.ready.is_some()
    }

    fn poll(&mut self, sink: &EventSink) {
        if let Some(reading) = self.current.as_mut() {
            match reading.check_current() {
                Ok(()) | Err(ErrorCode::Busy) => {}
                Err(ErrorCode::Stale | ErrorCode::Protected | ErrorCode::PermissionDenied) => {
                    reading.retire()
                }
                Err(_) => {
                    reading.retire();
                    sink.fault("shared reading authority check failed");
                }
            }
        }
        match self.owner.poll(self.current.as_mut()) {
            Ok(()) | Err(ErrorCode::Busy) => {}
            Err(
                ErrorCode::Stale
                | ErrorCode::Unsupported
                | ErrorCode::Partial
                | ErrorCode::Protected
                | ErrorCode::PermissionDenied,
            ) => {
                if let Some(reading) = self.current.as_mut() {
                    reading.retire();
                }
            }
            Err(_) => {
                if let Some(reading) = self.current.as_mut() {
                    reading.retire();
                }
                sink.fault("shared reading owner service failed");
            }
        }
        if let Some(reading) = self.current.as_mut() {
            if reading.retired() {
                match reading.reconcile_withdrawn_output() {
                    Ok(_) | Err(ErrorCode::Busy) => {}
                    Err(_) => sink.fault("exact retired reading inventory query failed"),
                }
            }
            // The native owner must preserve its exact original acquisition
            // or backing until independently drained. The host tag/request
            // fields alone do not prove that native resources are gone.
            if reading.drained() {
                match self.owner.native_drained(Some(reading)) {
                    Ok(true) => self.current = None,
                    Ok(false) | Err(ErrorCode::Busy) => {}
                    Err(_) => sink.fault("original native reading drain failed"),
                }
            }
        }
    }

    // Shared shutdown fence, including startup exits before the reducer
    // task is launched. No second executor or native owner.
    async fn retire_and_drain(&mut self, sink: &EventSink) -> bool {
        if let Some(reading) = self.current.as_mut() {
            reading.retire();
        }
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(40);
        loop {
            self.poll(sink);
            // Shutdown is a global output cut. Even with no active
            // reading, the selected owner can owe a focus/priority
            // receipt or backing drain. Never claim stop from an empty
            // reading slot alone.
            let output_drained = self.connection.port().is_some_and(|port| {
                port.accounting().is_ok_and(|counts| {
                    counts.entries == 0
                        && counts.rendering == 0
                        && counts.charged_bytes == 0
                        && counts.native_backing_bytes == 0
                })
            });
            if self.current.is_none()
                && output_drained
                && self.owner.native_drained(None).unwrap_or(false)
            {
                return true;
            }
            if tokio::time::Instant::now() >= deadline {
                tracing::warn!("shared reading native drain unresolved at shutdown");
                return false;
            }
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        }
    }

    fn preview_settings_ready(&mut self) -> Result<bool, ErrorCode> {
        if self.current.is_some() {
            return Ok(false);
        }
        let port = self.connection.port().ok_or(ErrorCode::Stale)?;
        let counts = port.accounting()?;
        if counts.entries != 0
            || counts.rendering != 0
            || counts.charged_bytes != 0
            || counts.native_backing_bytes != 0
        {
            return Ok(false);
        }
        if !self.owner.preview_settings_ready()? {
            return Ok(false);
        }
        match port.health_deadline() {
            Ok(_) => Ok(true),
            Err(ErrorCode::Stale | ErrorCode::Busy) => Ok(false),
            Err(error) => Err(error),
        }
    }

    fn begin(
        &mut self,
        work: CommandWork,
        admission: CommandAdmission,
        unit: SayAllUnit,
    ) -> Result<HostReading, ErrorCode> {
        let (Some(binding), Some(port)) = (self.ready.clone(), self.connection.port()) else {
            work.finish(TerminalOutcome::Unsupported)
                .map_err(|_| ErrorCode::Fault)?;
            return Err(ErrorCode::Unsupported);
        };
        HostReading::begin(work, binding, admission, port, unit)
    }
}

/// What a run starts with.
pub struct Config {
    /// The settings for this run: the saved ones, the run's options over them.
    pub settings: Settings,
    pub layers: SettingsLayers,
    /// Where the settings dialog, custom labels and the rest are kept, if anywhere.
    pub settings_folder: Option<SettingsFolder>,
    /// The first start for this user: the Startup Wizard opens.
    pub first_start: bool,
    pub speech_log: Option<SpeechLog>,
    /// The page read first, and whether it is a fixture (a snapshot) rather than the system.
    pub buffer: VirtualBuffer,
    pub is_fixture: bool,
    /// Print the banner and what is said (the console program).
    pub console: bool,
}

/// Why the screen reader stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitReason {
    /// Ctrl+C in the console.
    Interrupted,
    /// Insert+F4, answered (or not asked, with `confirm_exit` off).
    Command,
    /// The control pipe's `quit`: the installer, `okur quit`, a copy taking over.
    ControlPipe,
    /// The system is ending the session: out fast, nothing said.
    EndSession,
    /// A required runtime worker failed or a critical queue was exhausted.
    RuntimeFault,
    /// Independently requested stop; do not enqueue a farewell.
    EmergencyStop,
}

/// Every way out of the screen reader: [`run`] takes the first that comes.
pub struct Exits {
    sender: ExitSender,
    received: tokio::sync::mpsc::Receiver<ExitReason>,
}

impl Exits {
    pub fn new() -> Self {
        let (sender, received) = tokio::sync::mpsc::channel(1);
        Self {
            sender: ExitSender(sender),
            received,
        }
    }

    /// What tells the runtime to stop, and why.
    pub fn sender(&self) -> ExitSender {
        self.sender.clone()
    }

    /// Nonblocking startup cancellation; only the original exit receiver
    /// may consume this. The caller must stop rather than admit input.
    pub fn try_reason(&mut self) -> Option<ExitReason> {
        self.received.try_recv().ok()
    }
}

impl Default for Exits {
    fn default() -> Self {
        Self::new()
    }
}

/// Tells [`run`] to stop.
#[derive(Debug, Clone)]
pub struct ExitSender(tokio::sync::mpsc::Sender<ExitReason>);

impl ExitSender {
    pub fn send(&self, reason: ExitReason) {
        let _ = self.0.try_send(reason);
    }
}

/// Engine work longer than this, on a key or an event, is logged as slow: the keyboard hook
/// waits on the engine, and a key that waits 150 ms passes to the application unread.
const SLOW_ENGINE: std::time::Duration = std::time::Duration::from_millis(20);

/// Pages of at least this many nodes are built again off the engine after a control on them
/// changed: 5,032 nodes took 15-17 ms to build, 25,032 nodes 114-155 ms (performance review
/// P3, 2026-10-20).
const PAGE_BUILDS_ELSEWHERE_FROM: usize = 5_000;

/// Page parts spliced into a page that changed meanwhile are spliced into the page as it is,
/// off the engine, this many times in all; after that under it.
const PARTS_ATTEMPTS: u32 = 3;

/// Limits queued and running page builds together, including results not yet installed.
/// A count bound is not a byte bound: an individual provider tree can still be large.
const MAX_PAGE_BUILDS: usize = 4;
type BuildPermit = tokio::sync::OwnedSemaphorePermit;

fn build_permit(budget: &Arc<tokio::sync::Semaphore>) -> Option<BuildPermit> {
    budget.clone().try_acquire_owned().ok()
}

/// Page parts spliced and built off the engine.
struct BuiltParts {
    /// The page they were spliced into.
    base: std::sync::Arc<AomNode>,
    /// The page's buffer with them; `None` when a part was not found in the page.
    buffer: Option<VirtualBuffer>,
    parts: Vec<AomNode>,
    /// Which try this was, from 1.
    attempt: u32,
    document: u64,
    scope: Option<u64>,
    live_generation: Option<u64>,
    _permit: BuildPermit,
}

/// Splices `parts` into `base` and builds the buffer on the blocking pool, without the
/// engine, and sends the result to `built`.
fn splice_off_engine(
    base: std::sync::Arc<AomNode>,
    parts: Vec<AomNode>,
    attempt: u32,
    stamp: (u64, Option<u64>, Option<u64>),
    permit: BuildPermit,
    built: tokio::sync::mpsc::Sender<BuiltParts>,
    sink: EventSink,
) {
    let (document, scope, live_generation) = stamp;
    build_off_engine(sink, scope, move |sink| {
        let started = std::time::Instant::now();
        let buffer = VirtualBuffer::spliced(&base, &parts).map(VirtualBuffer::from_aom_owned);
        tracing::debug!(
            parts = parts.len(),
            attempt,
            lines = buffer.as_ref().map(|b| b.lines.len()),
            ms = started.elapsed().as_millis(),
            "page parts spliced"
        );
        publish_build(
            sink,
            scope,
            &built,
            BuiltParts {
                base,
                buffer,
                parts,
                attempt,
                document,
                scope,
                live_generation,
                _permit: permit,
            },
        );
    });
}

/// Keys waiting for the engine, which the event loop lets go first. A plain mutex takes no
/// turns: the loop took the engine again within microseconds for each queued event, and the
/// keyboard hook, trying every millisecond, could miss every gap until its 150 ms were over
/// and the key went to the application (responsiveness review, 2026-10-19).
static KEYS_WAITING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The keys acting as the Okur key, as the engine's keyboard settings last said ([`okur_keys`]):
/// the hook decides by them alone when the engine is busy.
static OKUR_KEYS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(OKUR_INSERT);
const OKUR_INSERT: u8 = 1;
const OKUR_CAPS_LOCK: u8 = 2;
const OKUR_SCROLL_LOCK: u8 = 4;

/// Which keys act as the Okur key under `keyboard`, as [`OKUR_KEYS`] keeps them.
fn okur_keys(keyboard: &okur_core::settings::KeyboardSettings) -> u8 {
    use okur_core::input::Key;
    [
        (Key::Insert, OKUR_INSERT),
        (Key::CapsLock, OKUR_CAPS_LOCK),
        (Key::ScrollLock, OKUR_SCROLL_LOCK),
    ]
    .into_iter()
    .filter(|(key, _)| keyboard.is_okur_key(*key))
    .fold(0, |keys, (_, bit)| keys | bit)
}

/// What becomes of a key the engine was too busy to take: the Okur key and every chord with it
/// are Okur's, never the application's, as the engine has them (Insert reaching Word toggled
/// its overtype, Insert+T typed "t"; performance review 2026-11-02, live path finding 5);
/// any other key goes on to the application.
fn busy_key_action(event: &okur_core::input::KeyEvent, okur: u8) -> KeyAction {
    use okur_core::input::Key;
    let held = |bit: u8, down: bool| down && okur & bit != 0;
    let okur_key = match event.key {
        Key::Insert => okur & OKUR_INSERT != 0,
        Key::CapsLock => okur & OKUR_CAPS_LOCK != 0,
        Key::ScrollLock => okur & OKUR_SCROLL_LOCK != 0,
        _ => false,
    };
    let m = &event.modifiers;
    if okur_key
        || held(OKUR_INSERT, m.insert)
        || held(OKUR_CAPS_LOCK, m.caps_lock)
        || held(OKUR_SCROLL_LOCK, m.scroll_lock)
    {
        KeyAction::Consume
    } else {
        KeyAction::PassThrough
    }
}

/// Takes `engine` for a key that arrived at `arrived`: at once, or as soon as the event loop
/// gives way, within 150 ms; `None` after that, and the key goes to the application.
fn take_for_key<T>(
    engine: &std::sync::Mutex<T>,
    arrived: std::time::Instant,
) -> Option<std::sync::MutexGuard<'_, T>> {
    use std::sync::TryLockError;
    let deadline = arrived + std::time::Duration::from_millis(150);
    let mut guard = engine.try_lock();
    if matches!(guard, Err(TryLockError::WouldBlock)) {
        KEYS_WAITING.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        while matches!(guard, Err(TryLockError::WouldBlock)) && std::time::Instant::now() < deadline
        {
            // A Windows sleep can last a timer tick (up to 15.6 ms): the first 2 ms only yield.
            if arrived.elapsed() < std::time::Duration::from_millis(2) {
                std::thread::yield_now();
            } else {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            guard = engine.try_lock();
        }
        KEYS_WAITING.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
    match guard {
        Ok(guard) => Some(guard),
        Err(TryLockError::Poisoned(poisoned)) => Some(recovered(engine, poisoned)),
        Err(TryLockError::WouldBlock) => None,
    }
}

/// The engine, also after a panic while it was held: a poisoned lock refused every later key
/// and event, and the reader went silent while it seemed to run (performance review
/// 2026-10-23, T8). The panic itself is logged where it happened ([`log_panics`]).
fn lock_engine<T>(engine: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    engine
        .lock()
        .unwrap_or_else(|poisoned| recovered(engine, poisoned))
}

/// A poisoned lock's guard, the lock cleared for the next taker.
fn recovered<'a, T>(
    engine: &'a Mutex<T>,
    poisoned: std::sync::PoisonError<std::sync::MutexGuard<'a, T>>,
) -> std::sync::MutexGuard<'a, T> {
    tracing::error!("the engine was held by a panic; it goes on");
    engine.clear_poison();
    poisoned.into_inner()
}

/// Logs each panic, with where it happened, before the default report (on stderr, which the
/// installed reader has none of).
pub fn log_panics() {
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!(%info, "panic");
        report(info);
    }));
}

/// Reduce an independently owner-attested pair without dropping state effects.
fn reduce_observation(
    engine: &mut ScreenReaderEngine,
    event: &AccessibilityEvent,
    paired: Option<&crate::events::PairedRegion>,
    scoped: bool,
) -> Option<String> {
    if let Some(pair) = paired {
        // Both reducer effects execute. Only the app notification owns
        // presentation, including history, user notification rules and urgency.
        engine.handle_live_region_event(&pair.region);
    }
    if scoped {
        engine.handle_scoped_accessibility_event(event)
    } else {
        engine.handle_accessibility_event(event)
    }
}

/// Catch an unwind at a live processing boundary. Continuing with a partially
/// updated engine is not a recovery strategy: disable interception before
/// reporting the failure, and do not run further work on the faulted session.
fn guard_live<R>(sink: &EventSink, what: &'static str, work: impl FnOnce() -> R) -> Option<R> {
    if sink.is_closed() {
        return None;
    }
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)) {
        Ok(result) => Some(result),
        Err(_) => {
            sink.fault(what);
            None
        }
    }
}

/// The engine mutex is already held. Typed reductions enter a logical
/// lifecycle transaction before *any* engine mutation. In-flight legacy
/// effects cannot be rolled back: overlapping invalidation retires the
/// engine/session and W2 must independently fence output publication.
fn guard_reduction<R>(
    sink: &EventSink,
    generation: Option<u64>,
    scope: Option<u64>,
    what: &'static str,
    work: impl FnOnce() -> R,
) -> Option<R> {
    let _entry = if let Some(generation) = generation {
        match sink.begin_reduction(generation, scope) {
            Ok(entry) => Some(entry),
            Err(okur_core::semantic_contract::ErrorCode::Stale) => return None,
            Err(_) => {
                sink.fault("semantic reduction entry failed");
                return None;
            }
        }
    } else {
        if !sink.document_epoch().accepts(scope) {
            return None;
        }
        None
    };
    let result = guard_live(sink, what, work);
    // Drop completes the logical transaction, including document-epoch
    // conflict detection. Do not return output from a retired transaction.
    drop(_entry);
    if sink.is_closed() {
        return None;
    }
    result
}

pub(crate) const COMMAND_BATCH_LIMIT: usize = 8;

/// A command batch cannot monopolize the existing reducer. Poll the
/// original observation receiver first, before any further batch.
pub(crate) async fn poll_ordinary_after_batch(
    serviced: usize,
    receiver: &mut crate::events::EventReceiver,
) -> Option<Option<crate::events::QueuedEvent>> {
    if serviced < COMMAND_BATCH_LIMIT {
        return None;
    }
    tokio::select! {
        biased;
        item = receiver.recv_scoped() => Some(item),
        _ = std::future::ready(()) => None,
    }
}

/// The existing reducer is the only command executor. This first slice is
/// limited to isolated read-only fixtures: never execute a legacy native
/// application action or claim that generated speech was physically heard.
/// Native action coordinators use CommandWork's C1 bridge instead.
pub(crate) fn service_fixture_commands(
    reducer: &mut CommandReducer,
    sink: &EventSink,
    engine: &Mutex<ScreenReaderEngine>,
    reduced: Option<(u64, Option<u64>)>,
) -> usize {
    service_fixture_commands_with(reducer, sink, engine, reduced, log_command_terminal)
}

fn log_command_terminal(terminal: TerminalRecord) {
    tracing::debug!(command_id = terminal.id.get(), ?terminal.outcome,
        native = ?terminal.native, scalar_queries = ?terminal.scalar_queries, "shared command terminal");
}

/// Terminal consumption is still in the one reducer. The callback lets the
/// synthetic tests verify the exact same inventory as the production drain,
/// without retaining a second queue or introducing a second reducer.
pub(crate) fn service_fixture_commands_with(
    reducer: &mut CommandReducer,
    sink: &EventSink,
    engine: &Mutex<ScreenReaderEngine>,
    reduced: Option<(u64, Option<u64>)>,
    mut record: impl FnMut(TerminalRecord),
) -> usize {
    let mut serviced = 0;
    for _ in 0..COMMAND_BATCH_LIMIT {
        let Some(work) = reducer.take_next() else {
            break;
        };
        serviced += 1;
        let intent = work.intent();
        let e = intent.snapshot.eligibility;
        let scope = Some(e.document_epoch);
        let queued_us = intent.accepted_at.elapsed().as_micros();
        let admission = reducer.admission_handle();
        let _pause = admission.pause_reduction();
        let mut eng = lock_engine(engine);
        let started = std::time::Instant::now();
        let outcome = if let Some(outcome) = work.stale_outcome() {
            outcome
        } else if reduced != Some((e.lease.generation, scope)) {
            TerminalOutcome::CancelledStale
        } else if !eng.shared_detached_route_ready(intent.command)
            || !crate::command_profile::fixture_read_command(intent.command)
        {
            TerminalOutcome::Unsupported
        } else if work
            .mark_phase(crate::command_admission::RunningPhase::SemanticExecuting)
            .is_err()
        {
            sink.fault("missing running shared command slot");
            TerminalOutcome::OutcomeUnknown
        } else {
            match guard_reduction(
                sink,
                Some(e.lease.generation),
                scope,
                "fixture command",
                || {
                    if let Some(outcome) = work.stale_outcome() {
                        return outcome;
                    }
                    eng.sync_source_document_epoch(e.document_epoch);
                    match eng.execute_shared_detached_document(intent.command) {
                        Ok(_) => TerminalOutcome::Completed,
                        Err(_) => TerminalOutcome::Unsupported,
                    }
                },
            ) {
                Some(outcome) => {
                    if outcome == TerminalOutcome::Completed && work.stale_outcome().is_some() {
                        // The C1 guard already quarantines overlapping
                        // lifecycle mutation. A subsequent disarm/resync
                        // can invalidate output without retiring a healthy
                        // detached engine; effects may already have occurred.
                        TerminalOutcome::OutcomeUnknown
                    } else {
                        outcome
                    }
                }
                None => TerminalOutcome::OutcomeUnknown,
            }
        };
        if !eng.shared_detached_controls_ready()
            || reduced != Some((e.lease.generation, scope))
            || !sink.live_is_current(Some(e.lease.generation))
            || !sink.document_epoch().accepts(scope)
        {
            reducer.revoke_readiness();
        } else {
            admission
                .publish_fixture_readiness(e.lease.generation, eng.shared_detached_browse_ready());
        }
        drop(eng);
        tracing::debug!(
            command_id = work.id().get(),
            queue_wait_us = queued_us,
            execution_us = started.elapsed().as_micros(),
            ?outcome,
            "shared fixture command"
        );
        if work.finish(outcome).is_err() {
            sink.fault("command terminal publication failed");
            break;
        }
    }
    // Structural, bounded drain. No input text, physical key, or speech.
    while let Some(terminal) = reducer.take_terminal() {
        record(terminal);
    }
    serviced
}

/// One in-flight native command route in the existing reducer. There is
/// no second work queue, concurrent semantic engine, or native dispatch
/// from here. Pending work yields to observations and C1 owner progress.
// Exactly one bounded inline route per reducer; avoid an allocation per command.
#[allow(clippy::large_enum_variant)]
enum ActiveNativeCommand {
    Focus(FocusRead),
    Activation(CommandWork),
    Reading(Option<HostReading>),
}

pub(crate) struct FocusRouteDriver<O: SharedReadingOwner + ?Sized = dyn SharedReadingOwner + Send> {
    active: Option<ActiveNativeCommand>,
    output: Box<dyn SharedFocusOutput>,
    reading: Option<ReadingRoute<O>>,
    settings_transition: Option<CommandWork>,
}

#[cfg(test)]
impl FocusRouteDriver {
    pub(crate) fn new(output: Box<dyn SharedFocusOutput>) -> Self {
        Self::with_reading(output, None)
    }

    pub(crate) fn new_reading_fixture(
        output: Box<dyn SharedFocusOutput>,
        connection: OutputConnection,
        owner: Box<dyn SharedReadingOwner + Send>,
    ) -> Self {
        Self::with_reading(
            output,
            Some(ReadingRoute {
                owner,
                connection,
                ready: None,
                current: None,
            }),
        )
    }
}

impl<O: SharedReadingOwner + ?Sized> FocusRouteDriver<O> {
    fn with_reading(output: Box<dyn SharedFocusOutput>, reading: Option<ReadingRoute<O>>) -> Self {
        Self {
            active: None,
            output,
            reading,
            settings_transition: None,
        }
    }

    fn pending(&self) -> bool {
        self.active.is_some() || self.reading.is_some()
    }

    pub(crate) fn take_settings_transition(&mut self) -> Option<CommandWork> {
        self.settings_transition.take()
    }

    pub(crate) fn preview_settings_ready(&mut self) -> Result<bool, ErrorCode> {
        self.reading
            .as_mut()
            .ok_or(ErrorCode::Stale)?
            .preview_settings_ready()
    }

    async fn retire_reading(&mut self, sink: &EventSink) -> bool {
        if let Some(ActiveNativeCommand::Reading(Some(mut pending))) = self.active.take() {
            pending.retire();
        }
        let Some(route) = self.reading.as_mut() else {
            return false;
        };
        route.retire_and_drain(sink).await
    }

    pub(crate) fn reading_ready(
        &mut self,
        admission: &CommandAdmission,
        generation: u64,
        epoch: Option<u64>,
    ) -> bool {
        self.reading
            .as_mut()
            .is_some_and(|reading| reading.refresh_ready(admission, generation, epoch))
    }

    pub(crate) fn service(
        &mut self,
        reducer: &mut CommandReducer,
        sink: &EventSink,
        engine: &Mutex<ScreenReaderEngine>,
        reduced_generation: Option<u64>,
        mut record: impl FnMut(TerminalRecord),
    ) -> usize {
        if let Some(reading) = self.reading.as_mut() {
            reading.poll(sink);
        }
        let mut serviced = 0;
        while serviced < COMMAND_BATCH_LIMIT {
            if let Some(active) = self.active.as_mut() {
                serviced += 1;
                match active {
                    ActiveNativeCommand::Focus(route) => {
                        let Some(origin) = route.output_origin() else {
                            self.active = None;
                            sink.fault("missing running focus output origin");
                            break;
                        };
                        let poll = route.poll(|role, name| {
                            if !origin.is_current() {
                                return Err(okur_core::semantic_contract::ErrorCode::Stale);
                            }
                            self.output.submit(&origin, role, name)
                        });
                        match poll {
                            Ok(FocusReadPoll::Pending | FocusReadPoll::Progress) => break,
                            Ok(FocusReadPoll::Finished(_)) => self.active = None,
                            Err(_) => {
                                self.active = None;
                                sink.fault("typed focus coordinator failed");
                                break;
                            }
                        }
                    }
                    ActiveNativeCommand::Reading(pending) => {
                        let Some(route) = self.reading.as_mut() else {
                            self.active = None;
                            sink.fault("missing shared reading route");
                            break;
                        };
                        if let Some(reading) = pending.as_mut() {
                            if route
                                .ready
                                .as_ref()
                                .is_none_or(|binding| !reading.matches_binding(binding))
                            {
                                reading.retire();
                            }
                            match reading.check_current() {
                                Ok(()) | Err(ErrorCode::Busy) => {}
                                Err(
                                    ErrorCode::Stale
                                    | ErrorCode::Protected
                                    | ErrorCode::PermissionDenied,
                                ) => reading.retire(),
                                Err(_) => {
                                    reading.retire();
                                    sink.fault("pending reading authority failed");
                                }
                            }
                            if reading.drained() {
                                self.active = None;
                                continue;
                            }
                        }
                        if route.current.is_some() {
                            break;
                        }
                        route.current = pending.take();
                        self.active = None;
                        break;
                    }
                    ActiveNativeCommand::Activation(work) => match work.poll_native() {
                        Ok(None) | Err(okur_core::semantic_contract::ErrorCode::Busy) => break,
                        Ok(Some(_)) => self.active = None,
                        Err(_) => {
                            self.active = None;
                            sink.fault("typed activation coordinator failed");
                            break;
                        }
                    },
                }
                continue;
            }
            let Some(work) = reducer.take_next() else {
                break;
            };
            serviced += 1;
            let e = work.intent().snapshot.eligibility;
            let terminal = if let Some(outcome) = work.stale_outcome() {
                Some(outcome)
            } else if reduced_generation != Some(e.lease.generation) {
                Some(TerminalOutcome::CancelledStale)
            } else if work.intent().command == &okur_core::command::Command::SettingsCenter {
                if reducer.admission_handle().typed_preview()
                    && self.reading.is_some()
                    && lock_engine(engine).selected_settings_transition_ready()
                {
                    None
                } else {
                    Some(TerminalOutcome::Unsupported)
                }
            } else if work.intent().command == &okur_core::command::Command::SayAll {
                if self.reading.is_some() {
                    None
                } else {
                    Some(TerminalOutcome::Unsupported)
                }
            } else if !lock_engine(engine).shared_native_focus_ready() {
                reducer.revoke_readiness();
                Some(TerminalOutcome::Unsupported)
            } else {
                None
            };
            if let Some(outcome) = terminal {
                if work.finish(outcome).is_err() {
                    sink.fault("focus command terminal publication failed");
                    break;
                }
                continue;
            }
            if work.intent().command == &okur_core::command::Command::SettingsCenter {
                let admission = reducer.admission_handle();
                let _pause = admission.pause_reduction();
                // Commit the one-way input cut inside the original C1
                // transaction, not after dropping its authority guard.
                // The CAS is against this exact original command token.
                let entered = guard_reduction(
                    sink,
                    Some(e.lease.generation),
                    Some(e.document_epoch),
                    "preview settings transition",
                    || {
                        work.mark_phase(crate::command_admission::RunningPhase::SemanticExecuting)
                            .map_err(|_| ErrorCode::Fault)?;
                        work.cut_preview_settings_input()
                    },
                );
                match entered {
                    Some(Ok(())) => {}
                    Some(Err(ErrorCode::Stale)) | None if !sink.is_closed() => {
                        if work.finish(TerminalOutcome::CancelledStale).is_err() {
                            sink.fault("preview settings stale terminal publication failed");
                            break;
                        }
                        continue;
                    }
                    _ => {
                        let _ = work.finish(TerminalOutcome::OutcomeUnknown);
                        sink.fault("preview settings original input cut unestablished");
                        break;
                    }
                }
                let Some(route) = self.reading.as_mut() else {
                    let _ = work.finish(TerminalOutcome::OutcomeUnknown);
                    sink.fault("preview settings reading owner missing");
                    break;
                };
                route.ready = None;
                if let Some(original) = route.current.as_mut() {
                    original.retire();
                }
                let cut = route
                    .connection
                    .port()
                    .ok_or(ErrorCode::Stale)
                    .and_then(|port| port.control().interrupt());
                if cut.is_err() {
                    let _ = work.finish(TerminalOutcome::OutcomeUnknown);
                    sink.fault("preview settings original output cut failed");
                    break;
                }
                self.settings_transition = Some(work);
                break;
            }
            if work.intent().command == &okur_core::command::Command::SayAll {
                let Some(route) = self.reading.as_mut() else {
                    let _ = work.finish(TerminalOutcome::Unsupported);
                    continue;
                };
                // Settings snapshot only. Never hold the engine while
                // attaching or servicing any native/document/output owner.
                let unit = lock_engine(engine).settings.say_all_unit;
                match route.begin(work, reducer.admission_handle(), unit) {
                    Ok(reading) => {
                        if let Some(original) = route.current.as_mut() {
                            original.retire();
                            self.active = Some(ActiveNativeCommand::Reading(Some(reading)));
                        } else {
                            route.current = Some(reading);
                        }
                        break;
                    }
                    Err(ErrorCode::Fault) => {
                        sink.fault("shared reading command attachment failed");
                        break;
                    }
                    Err(_) => continue,
                }
            }
            let active = if work.intent().command == &okur_core::command::Command::Activate {
                work.begin_native_activation()
                    .map(ActiveNativeCommand::Activation)
            } else {
                work.begin_focus_read().map(ActiveNativeCommand::Focus)
            };
            match active {
                Ok(active) => self.active = Some(active),
                Err(_) => continue,
            }
        }
        while let Some(terminal) = reducer.take_terminal() {
            record(terminal);
        }
        serviced
    }
}

/// Logical cancellation of a blocking build before it begins and before it
/// publishes. Rust cannot forcibly interrupt a running blocking closure.
fn build_off_engine(
    sink: EventSink,
    scope: Option<u64>,
    work: impl FnOnce(&EventSink) + Send + 'static,
) {
    tokio::task::spawn_blocking(move || {
        if sink.is_closed() || !sink.document_epoch().accepts(scope) {
            return;
        }
        let watch = sink.watch_worker("page build deadline", std::time::Duration::from_secs(15));
        let _work = watch.as_ref().map(|watch| watch.begin());
        guard_live(&sink, "page build panic", || work(&sink));
    });
}

fn publish_build<T>(
    sink: &EventSink,
    scope: Option<u64>,
    tx: &tokio::sync::mpsc::Sender<T>,
    result: T,
) {
    if sink.is_closed() || !sink.document_epoch().accepts(scope) {
        return;
    }
    if matches!(
        tx.try_send(result),
        Err(tokio::sync::mpsc::error::TrySendError::Full(_))
    ) {
        sink.fault("page build result queue exhausted");
    }
}

/// How long Okur's exit waits for the engine before it goes without it.
const EXIT_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// `engine`, taken within `wait`, as it is after a panic too; `None` where it stays held.
fn take_within<T>(
    engine: &std::sync::Mutex<T>,
    wait: std::time::Duration,
) -> Option<std::sync::MutexGuard<'_, T>> {
    use std::sync::TryLockError;
    let until = std::time::Instant::now() + wait;
    loop {
        match engine.try_lock() {
            Ok(guard) => return Some(guard),
            Err(TryLockError::Poisoned(poisoned)) => return Some(recovered(engine, poisoned)),
            Err(TryLockError::WouldBlock) if std::time::Instant::now() >= until => return None,
            Err(TryLockError::WouldBlock) => {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
    }
}

/// Waits while a key waits for the engine: at most 200 ms, in case a key never takes it.
fn give_way_to_keys() {
    let until = std::time::Instant::now() + std::time::Duration::from_millis(200);
    while KEYS_WAITING.load(std::sync::atomic::Ordering::SeqCst) > 0
        && std::time::Instant::now() < until
    {
        std::thread::yield_now();
    }
}

/// A short name for an event, for logs (a page's tree is too big to print).
fn event_kind(event: Option<&AccessibilityEvent>) -> &'static str {
    event.map_or("idle", crate::logging::event_kind)
}

/// Prints utterances from a thread of its own: a console paused in QuickEdit selection
/// blocks writes, and the event loop must not wait on it.
fn spawn_console() -> std::sync::mpsc::SyncSender<String> {
    let (tx, rx) = std::sync::mpsc::sync_channel::<String>(256);
    let spawned = std::thread::Builder::new()
        .name("okur-console".to_owned())
        .spawn(move || {
            for line in rx {
                println!("{line}");
            }
        });
    if let Err(e) = spawned {
        tracing::warn!("no console thread, utterances are not printed: {e}");
    }
    tx
}

/// Prints a line in the console program; logs it either way.
pub fn say_to_console(console: bool, line: &str) {
    if console {
        println!("{line}");
    }
    tracing::info!("{line}");
}

/// Runs the screen reader until a way out comes ([`Exits`]), and returns why, its last words
/// said: the program then ends the process. An error is a keyboard hook that did not start.
pub async fn run(
    platform: Platform,
    config: Config,
    exits: Exits,
) -> Result<ExitReason, RuntimeError> {
    run_inner(
        platform,
        config,
        exits,
        None,
        None,
        HostLane::Ordinary,
        spawn_worker_event,
    )
    .await
}

/// Portable product entry with native selected-profile startup readiness.
pub async fn run_portable(
    platform: Platform,
    config: Config,
    exits: Exits,
) -> Result<ExitReason, RuntimeError> {
    run_inner(
        platform,
        config,
        exits,
        None,
        None,
        HostLane::Portable,
        spawn_worker_event,
    )
    .await
}

/// Explicit shared pilot entry for the native and W2 integration owners.
/// This enables only the bounded scalar native-focus route, explicitly
/// bound and attested activation, and local bypass; other gestures pass. It does not qualify native providers, OS hooks,
/// or W2's final publication and acoustic path on their behalf.
pub async fn run_with_shared_focus_output(
    platform: Platform,
    config: Config,
    exits: Exits,
    output: Box<dyn SharedFocusOutput>,
) -> Result<ExitReason, RuntimeError> {
    run_inner(
        platform,
        config,
        exits,
        Some(output),
        None,
        HostLane::Ordinary,
        spawn_worker_event,
    )
    .await
}

/// Explicit executable qualification entry for the existing registered
/// native document and output owner. No production caller is enabled.
/// The inherited speech engine is silent here; W2 is the sole native
/// output owner. Unsupported gestures still pass through C1.
pub async fn run_with_shared_reading(
    platform: Platform,
    config: Config,
    exits: Exits,
    session: SessionId,
    route: Route,
    owner: Box<dyn SharedReadingOwner + Send>,
) -> Result<ExitReason, RuntimeError> {
    let (focus, connection) = FocusOutput::new(session, route);
    let reading = ReadingRoute {
        owner,
        connection,
        ready: None,
        current: None,
    };
    run_inner(
        platform,
        config,
        exits,
        Some(Box::new(focus)),
        Some(reading),
        HostLane::Ordinary,
        spawn_worker_event,
    )
    .await
}

/// Private, explicitly scoped reader preview with a one-way settings
/// transition. The native hook/owner must still independently establish
/// original physical authority; this entry does not grant global hooks.
pub async fn run_with_shared_preview(
    platform: Platform,
    config: Config,
    exits: Exits,
    session: SessionId,
    route: Route,
    owner: Box<dyn SharedReadingOwner + Send>,
) -> Result<ExitReason, RuntimeError> {
    validate_selected_settings_config(&config)?;
    if !owner.supports_preview_settings()
        || platform.keyboard_hook.shared_hook_mode() != crate::hook::SharedHookMode::TypedFocus
        || platform.actions.is_some()
        || platform.clock.is_some()
        || platform.sounds.is_some()
        || platform.start_options.is_some()
    {
        return Err(RuntimeError::Hook(
            "Unsupported private shared preview owner".into(),
        ));
    }
    let (focus, connection) = FocusOutput::new(session, route);
    let reading = ReadingRoute {
        owner,
        connection,
        ready: None,
        current: None,
    };
    run_inner(
        platform,
        config,
        exits,
        Some(Box::new(focus)),
        Some(reading),
        HostLane::SelectedPreview,
        spawn_worker_event,
    )
    .await
}

/// Validate before native construction (the platform must do this before
/// its own preflight) and again at the host boundary. Private global
/// configuration only; never enable ordinary reader input or actions.
pub fn validate_selected_settings_config(config: &Config) -> Result<(), RuntimeError> {
    use okur_core::settings::{selected_profile::SelectedProfile, SpeechMode};
    if config.first_start
        || config.is_fixture
        || config.console
        || config.speech_log.is_some()
        || config.settings_folder.is_none()
        || !config.layers.applications.is_empty()
        || !config.layers.sites.is_empty()
        || !config.layers.session.is_empty()
        || !config.layers.until_focus_moves.is_empty()
        || config.settings != config.layers.resolve(None, None)
        || config.settings.speech_mode != SpeechMode::Full
        || SelectedProfile::from_voice(&config.settings.voice).is_err()
    {
        return Err(RuntimeError::Speech(
            "Unsupported private selected settings configuration".into(),
        ));
    }
    Ok(())
}

/// Private settings-only qualification on the existing host. The supplied
/// keyboard hook is never started, stopped, queried or given input
/// authority. No document binding, command reducer or global gestures.
pub async fn run_with_selected_settings(
    platform: Platform,
    config: Config,
    exits: Exits,
    session: SessionId,
    route: Route,
    owner: Box<dyn SharedReadingOwner + Send>,
) -> Result<ExitReason, RuntimeError> {
    validate_selected_settings_config(&config)?;
    if platform.actions.is_some()
        || platform.clock.is_some()
        || platform.sounds.is_some()
        || platform.start_options.is_some()
    {
        return Err(RuntimeError::Hook(
            "Selected settings excludes application actions".into(),
        ));
    }
    let (focus, connection) = FocusOutput::new(session, route);
    let reading = ReadingRoute {
        owner,
        connection,
        ready: None,
        current: None,
    };
    run_inner(
        platform,
        config,
        exits,
        Some(Box::new(focus)),
        Some(reading),
        HostLane::SelectedSettings,
        spawn_worker_event,
    )
    .await
}

/// Explicit thread-affine qualification entry. The original owner may
/// borrow non-Send native handles from the actual calling thread. The
/// same host event future is polled in the existing supervisor select,
/// not spawned on a worker, LocalSet, or additional runtime. The caller
/// must run this future on the original OS owner thread and service its
/// native callback loop in bounded owner polls. No default activation.
pub async fn run_with_shared_reading_on_current_thread<'a>(
    platform: Platform,
    config: Config,
    exits: Exits,
    session: SessionId,
    route: Route,
    owner: Box<dyn SharedReadingOwner + 'a>,
) -> Result<ExitReason, RuntimeError> {
    let (focus, connection) = FocusOutput::new(session, route);
    let reading = ReadingRoute {
        owner,
        connection,
        ready: None,
        current: None,
    };
    run_inner(
        platform,
        config,
        exits,
        Some(Box::new(focus)),
        Some(reading),
        HostLane::Ordinary,
        |mut event| {
            event.local_placement = true;
            EventTask::Local(Box::pin(event.run()))
        },
    )
    .await
}

/// The original private UI request remains charged until the actual
/// current dialog reports it was shown. The intentional one-way cut
/// revoked the old command authority; it does not revoke this receipt.
pub(crate) fn finish_preview_settings_open(
    work: &mut Option<CommandWork>,
    engine: &ScreenReaderEngine,
) -> Result<(), crate::command_lane::LaneError> {
    if !engine.selected_settings_shown() {
        return Ok(());
    }
    if let Some(work) = work.take() {
        work.finish(TerminalOutcome::Completed)?;
    }
    Ok(())
}

/// One existing host event future, with either the established worker
/// placement or a scoped local placement. No new command/output queue.
enum EventTask<F> {
    Worker(tokio::task::JoinHandle<()>),
    Local(Pin<Box<F>>),
    Finished,
}

impl<F> EventTask<F> {
    fn is_local(&self) -> bool {
        matches!(self, Self::Local(_))
    }

    fn is_finished(&self) -> bool {
        match self {
            Self::Worker(task) => task.is_finished(),
            Self::Local(_) => false,
            Self::Finished => true,
        }
    }

    fn abort(&mut self) {
        match self {
            Self::Worker(task) => task.abort(),
            Self::Local(_) => *self = Self::Finished,
            Self::Finished => {}
        }
    }
}

impl<F: Future<Output = ()>> Future for EventTask<F> {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let task = self.get_mut();
        let result = match task {
            Self::Worker(worker) => Pin::new(worker).poll(cx).map(|_| ()),
            Self::Local(local) => {
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    local.as_mut().poll(cx)
                })) {
                    Ok(result) => result,
                    Err(_) => {
                        // The worker placement already catches a task panic.
                        // Preserve fail-closed outer shutdown for a scoped
                        // local task, rather than unwinding across the hook.
                        tracing::error!("thread-affine host event task panicked");
                        Poll::Ready(())
                    }
                }
            }
            Self::Finished => Poll::Ready(()),
        };
        if result.is_ready() {
            *task = Self::Finished;
        }
        result
    }
}

fn spawn_worker_event(
    event: EventLoop<dyn SharedReadingOwner + Send>,
) -> EventTask<std::future::Ready<()>> {
    EventTask::Worker(tokio::spawn(event.run()))
}

/// State already owned by the single existing runtime event loop.
/// Extraction only changes placement, not the reducer, queues or policy.
struct EventLoop<O: SharedReadingOwner + ?Sized> {
    engine_events: Arc<Mutex<ScreenReaderEngine>>,
    commands: Option<CommandAdmission>,
    command_reducer: Option<CommandReducer>,
    focus_route: Option<FocusRouteDriver<O>>,
    console_lines: Option<std::sync::mpsc::SyncSender<String>>,
    event_health: Arc<std::sync::atomic::AtomicBool>,
    event_fault: EventSink,
    engine_watch: Option<crate::watchdog::WorkerWatch>,
    source_document: crate::events::DocumentEpoch,
    event_rx: crate::events::EventReceiver,
    marks_rx: tokio::sync::mpsc::Receiver<u64>,
    reading_pilot: bool,
    settings_exit: Option<ExitSender>,
    preview_exit: Option<ExitSender>,
    local_placement: bool,
    drain_confirmed: Arc<std::sync::atomic::AtomicBool>,
}

impl<O: SharedReadingOwner + ?Sized> EventLoop<O> {
    async fn run(self) {
        let Self {
            engine_events,
            commands,
            mut command_reducer,
            mut focus_route,
            console_lines,
            event_health,
            event_fault,
            engine_watch,
            source_document,
            mut event_rx,
            mut marks_rx,
            reading_pilot,
            mut settings_exit,
            preview_exit,
            local_placement,
            drain_confirmed,
        } = self;
        let build_budget = Arc::new(tokio::sync::Semaphore::new(MAX_PAGE_BUILDS));
        let overload = || event_fault.fault("page build budget exhausted");
        let idle = std::time::Duration::from_millis(150);
        // Since when no event but the mouse's has come: the mouse moving, up to 20 times
        // a second, put off the idle work (speech deferred until no event supersedes it,
        // a page to apply, live regions gone quiet) for as long as it moved (performance
        // review 2026-10-23, T6).
        let mut quiet_since = tokio::time::Instant::now();
        // Captures of the page already read are built on threads of their own
        // (an IA2 capture after the quick one, a refresh after changes: 69-275 ms
        // on a page of 25,000 nodes, during which typing echo and focus events
        // waited; responsiveness review, 2026-10-19). They come back numbered, and
        // one finished after a newer one is dropped.
        let (built_tx, mut built_rx) = tokio::sync::mpsc::channel::<(
            u64,
            Option<u64>,
            Option<u64>,
            String,
            VirtualBuffer,
            BuildPermit,
        )>(MAX_PAGE_BUILDS);
        let mut document = 0_u64;
        let mut document_scope = None;
        let mut document_live_generation = None;
        let mut last_reduced_live: Option<(u64, Option<u64>)> = None;
        // Page parts read again are spliced into the page and built on a thread of
        // their own too (135-175 ms on a page of 25,000 nodes, during which every
        // event waited; performance review, 2026-10-20, P8).
        let (parts_tx, mut parts_rx) = tokio::sync::mpsc::channel::<BuiltParts>(MAX_PAGE_BUILDS);
        // A page built again after one of its controls changed, with the change's
        // generation: installed unless another change came meanwhile.
        let (rebuilt_tx, mut rebuilt_rx) = tokio::sync::mpsc::channel::<(
            u64,
            Option<u64>,
            Option<u64>,
            u64,
            VirtualBuffer,
            BuildPermit,
        )>(MAX_PAGE_BUILDS);
        // Every engine call is guarded: a panic releases the keyboard and
        // ends this session, rather than continuing with inconsistent state.
        let mut settings_start_deadline =
            tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        // The original C1 work stays charged until real DialogShown.
        // A transition failure is not a successful command terminal.
        let mut settings_work: Option<CommandWork> = None;
        let mut settings_opened = settings_exit.is_some();
        let mut settings_only_shown_reported = false;
        while event_health.load(std::sync::atomic::Ordering::Acquire) {
            let _work = engine_watch.as_ref().map(|watch| watch.begin());
            if let Some(exit) = settings_exit.as_ref() {
                // Same host event task and original native owner. Never
                // enter ordinary command, document, mark or focus paths.
                if let Some(reading) = focus_route
                    .as_mut()
                    .and_then(|driver| driver.reading.as_mut())
                {
                    reading.poll(&event_fault);
                } else {
                    event_fault.fault("selected settings owner missing");
                    break;
                }
                if event_fault.is_closed() {
                    break;
                }
                if let (Some(admission), Some(reducer)) =
                    (commands.as_ref(), command_reducer.as_mut())
                {
                    // Keep old paired releases on the input owner, but
                    // consume all stale queued command terminals here.
                    admission.cancel_queued();
                    while let Some(terminal) = reducer.take_terminal() {
                        log_command_terminal(terminal);
                    }
                }
                if !settings_opened {
                    let readiness = focus_route
                        .as_mut()
                        .map(FocusRouteDriver::preview_settings_ready);
                    match readiness {
                        Some(Ok(true)) => {
                            let opened = guard_live(&event_fault, "preview settings open", || {
                                let mut engine = lock_engine(&engine_events);
                                if !engine.selected_settings_transition_ready() {
                                    return Err(ErrorCode::Unsupported);
                                }
                                engine.open_selected_settings()
                            });
                            if !matches!(opened, Some(Ok(()))) {
                                event_fault.fault("preview settings opening failed");
                                break;
                            }
                            settings_opened = true;
                            settings_start_deadline =
                                tokio::time::Instant::now() + std::time::Duration::from_secs(10);
                        }
                        Some(Ok(false) | Err(ErrorCode::Busy))
                            if tokio::time::Instant::now() < settings_start_deadline => {}
                        _ => {
                            event_fault.fault(
                                "preview settings original native drainage or readiness failed",
                            );
                            break;
                        }
                    }
                }
                match tokio::time::timeout(
                    std::time::Duration::from_millis(20),
                    event_rx.recv_scoped(),
                )
                .await
                {
                    Ok(Some(item)) => match item.event {
                        AccessibilityEvent::Ui(message) if settings_opened => {
                            let mut engine = lock_engine(&engine_events);
                            guard_live(&event_fault, "selected settings UI", || {
                                engine.selected_settings_ui(&message);
                            });
                        }
                        // The existing native source may still report
                        // observations while retiring its document. Never
                        // reduce them or turn them into new output here.
                        _ if preview_exit.is_some() => {}
                        _ => {
                            event_fault.fault("non-UI ingress in selected settings");
                            break;
                        }
                    },
                    Ok(None) => break,
                    Err(_) => {}
                }
                if settings_opened && !event_fault.is_closed() {
                    let mut engine = lock_engine(&engine_events);
                    if finish_preview_settings_open(&mut settings_work, &engine).is_err() {
                        event_fault.fault("preview settings original terminal failed");
                        break;
                    }
                    if preview_exit.is_none()
                        && engine.selected_settings_shown()
                        && !settings_only_shown_reported
                    {
                        settings_only_shown_reported = true;
                        eprintln!("private settings-only actual Settings Center DialogShown");
                    }
                    if !engine.selected_settings_shown()
                        && tokio::time::Instant::now() >= settings_start_deadline
                    {
                        event_fault.fault("selected settings UI readiness deadline");
                        break;
                    }
                    if guard_live(&event_fault, "selected settings receipt", || {
                        engine.selected_settings_tick()
                    }) == Some(true)
                    {
                        exit.send(ExitReason::Command);
                    }
                }
                continue;
            }
            let serviced = if let (Some(admission), Some(reducer)) =
                (commands.as_ref(), command_reducer.as_mut())
            {
                // Reducer readiness is a separate gate from native
                // authority and W2 output. No unscoped cached focus.
                if let Some(driver) = focus_route.as_mut() {
                    let (ready_generation, browse) = match last_reduced_live {
                        Some((generation, scope))
                            if source_document.accepts(scope)
                                && event_fault.live_is_current(Some(generation)) =>
                        {
                            let browse = driver.reading_ready(admission, generation, scope);
                            let focus = lock_engine(&engine_events).shared_native_focus_ready();
                            (if focus || browse { generation } else { 0 }, browse)
                        }
                        _ => (0, false),
                    };
                    if reading_pilot {
                        admission.publish_fixture_readiness(ready_generation, browse);
                    } else {
                        admission.fixture_ready(ready_generation);
                    }
                    driver.service(
                        reducer,
                        &event_fault,
                        &engine_events,
                        (ready_generation != 0).then_some(ready_generation),
                        log_command_terminal,
                    )
                } else {
                    let (ready_generation, browse) = match last_reduced_live {
                        Some((generation, Some(epoch)))
                            if document_live_generation == Some(generation)
                                && source_document.accepts(Some(epoch)) =>
                        {
                            let eng = lock_engine(&engine_events);
                            if eng.shared_detached_controls_ready() {
                                (generation, eng.shared_detached_browse_ready())
                            } else {
                                (0, false)
                            }
                        }
                        _ => (0, false),
                    };
                    admission.publish_fixture_readiness(ready_generation, browse);
                    service_fixture_commands(
                        reducer,
                        &event_fault,
                        &engine_events,
                        last_reduced_live,
                    )
                }
            } else {
                0
            };
            if let Some(work) = focus_route
                .as_mut()
                .and_then(FocusRouteDriver::take_settings_transition)
            {
                let Some(exit) = preview_exit.as_ref() else {
                    event_fault.fault("unexpected preview settings transition");
                    break;
                };
                settings_work = Some(work);
                settings_exit = Some(exit.clone());
                settings_opened = false;
                settings_start_deadline =
                    tokio::time::Instant::now() + std::time::Duration::from_secs(10);
                continue;
            }
            // The scoped local future shares its supervisor task. Yield
            // after the same bounded service batch even under continuous
            // ready ingress so independent stop/health branches are polled.
            if local_placement {
                tokio::task::yield_now().await;
            }
            // Force an ordinary observation poll after at most eight
            // commands, even if another async result or timer is ready.
            let ordinary = poll_ordinary_after_batch(serviced, &mut event_rx)
                .await
                .map(Ok);
            let received = if let Some(ordinary) = ordinary {
                ordinary
            } else {
                tokio::select! {
                    biased;
                    Some(mark) = marks_rx.recv() => {
                        // W2 must carry original output/utterance and scope
                        // tickets. An untagged legacy mark cannot safely move
                        // a cursor once typed authority has been published.
                        if event_fault.live_generation() != Some(0) {
                            continue;
                        }
                        give_way_to_keys();
                        let mut eng = lock_engine(&engine_events);
                        guard_live(&event_fault, "speech mark", || {
                            if event_fault.live_generation() != Some(0) { return; }
                            eng.sync_source_document_epoch(source_document.current());
                            eng.speech_reached(mark);
                        });
                        continue;
                    }
                    Some((number, scope, live_generation, title, buffer, _permit)) = built_rx.recv() => {
                        if number == document && source_document.accepts(scope) {
                            if let Some(admission) = commands.as_ref() { admission.fixture_ready(0); }
                            give_way_to_keys();
                            let mut eng = lock_engine(&engine_events);
                            if !source_document.accepts(scope) { continue; }
                            let installed = guard_reduction(&event_fault, live_generation, scope, "page refreshed", || {
                                eng.sync_source_document_epoch(scope.unwrap_or_else(|| source_document.current()));
                                if source_document.accepts(scope) {
                                    eng.handle_page_refreshed(&title, buffer);
                                }
                            });
                            if installed.is_some() {
                                document_scope = scope;
                                document_live_generation = live_generation;
                                if let Some(generation) = live_generation {
                                    last_reduced_live = Some((generation, scope));
                                }
                            }
                        }
                        continue;
                    }
                    Some((number, scope, live_generation, generation, buffer, _permit)) = rebuilt_rx.recv() => {
                        if number != document || !source_document.accepts(scope) {
                            continue;
                        }
                        if let Some(admission) = commands.as_ref() { admission.fixture_ready(0); }
                        give_way_to_keys();
                        let mut eng = lock_engine(&engine_events);
                        if !source_document.accepts(scope) { continue; }
                        guard_reduction(&event_fault, live_generation, scope, "page rebuilt", || {
                            eng.sync_source_document_epoch(scope.unwrap_or_else(|| source_document.current()));
                            if source_document.accepts(scope) {
                                eng.install_page_build(generation, buffer);
                            }
                        });
                        continue;
                    }
                    // Installed if the page is still the one they were spliced into;
                    // else the parts go into the page as it is now, under the lock.
                    Some(BuiltParts { base, buffer, parts, attempt, document: number, scope, live_generation, _permit }) = parts_rx.recv() => {
                        if number != document || !source_document.accepts(scope) {
                            continue;
                        }
                        if let Some(admission) = commands.as_ref() { admission.fixture_ready(0); }
                        give_way_to_keys();
                        let mut eng = lock_engine(&engine_events);
                        if !source_document.accepts(scope) { continue; }
                        let taken = guard_reduction(&event_fault, live_generation, scope, "page parts", || {
                            eng.sync_source_document_epoch(scope.unwrap_or_else(|| source_document.current()));
                            if !source_document.accepts(scope) {
                                return true;
                            }
                            match buffer {
                                Some(buffer) => eng.install_page_parts(&base, buffer),
                                None => eng.page_parts_not_found(&base),
                            }
                        })
                        .unwrap_or(true);
                        if taken {
                            continue;
                        }
                        // The page is another by now: the parts go into it as it is, off
                        // the engine again (performance review P3 step 3); after a few
                        // tries, under it.
                        if attempt >= PARTS_ATTEMPTS {
                            guard_reduction(&event_fault, live_generation, scope, "page parts", || {
                                eng.sync_source_document_epoch(scope.unwrap_or_else(|| source_document.current()));
                                if !source_document.accepts(scope) { return None; }
                                eng.handle_accessibility_event(
                                    &AccessibilityEvent::PagePartsLoaded(parts),
                                )
                            });
                            continue;
                        }
                        let base = guard_reduction(&event_fault, live_generation, scope, "page parts", || {
                            eng.sync_source_document_epoch(scope.unwrap_or_else(|| source_document.current()));
                            source_document.accepts(scope).then(|| eng.page_for_parts()).flatten()
                        }).flatten();
                        drop(eng);
                        if let Some(base) = base {
                            splice_off_engine(base, parts, attempt + 1, (document, scope, live_generation), _permit, parts_tx.clone(), event_fault.clone());
                        }
                        continue;
                    }
                    received = tokio::time::timeout_at(quiet_since + idle, event_rx.recv_scoped()) => {
                        received
                    }
                    _ = std::future::ready(()), if serviced == COMMAND_BATCH_LIMIT => { continue; }
                    _ = tokio::time::sleep(std::time::Duration::from_millis(2)),
                        if focus_route.as_ref().is_some_and(FocusRouteDriver::pending) => { continue; }
                    _ = async {
                        if let Some(admission) = commands.as_ref() {
                            admission.wait_for_commands().await;
                        }
                    }, if commands.is_some() => { continue; }
                }
            };
            let (event, scope, live_generation, paired_region) = match received {
                Ok(Some(item)) => (
                    Some(item.event),
                    item.scope,
                    item.live_generation,
                    item.paired_region,
                ),
                Ok(None) => break,
                // Quiet for a moment: speech JAWS defers until no event supersedes it.
                Err(_) => match event_fault.live_generation() {
                    Some(0) => (None, None, None, None),
                    Some(current) => {
                        let Some((generation, scope)) = last_reduced_live else {
                            quiet_since = tokio::time::Instant::now();
                            continue;
                        };
                        if generation != current {
                            quiet_since = tokio::time::Instant::now();
                            continue;
                        }
                        (None, scope, Some(generation), None)
                    }
                    None => {
                        quiet_since = tokio::time::Instant::now();
                        continue;
                    }
                },
            };
            if !source_document.accepts(scope) || event_fault.is_closed() {
                continue;
            }
            if preview_exit.is_some() && matches!(&event, Some(AccessibilityEvent::Ui(_))) {
                continue;
            }
            if reading_pilot
                && matches!(
                    event,
                    Some(
                        AccessibilityEvent::DocumentLoaded { .. }
                            | AccessibilityEvent::PagePartsLoaded(_)
                            | AccessibilityEvent::PageElements(_)
                    )
                )
            {
                // A shared-reading owner must publish through original
                // W3 bounded acquisition/install. A legacy whole-page
                // tree cannot become a second buffer/cursor or silently
                // stand in for failed W3 qualification.
                event_fault.fault("legacy document payload in shared reading pilot");
                break;
            }
            if !matches!(event, Some(AccessibilityEvent::MouseMoved { .. })) {
                quiet_since = tokio::time::Instant::now();
            }
            // A page's buffer is built before the engine is taken: on a big page
            // that takes long, and the keyboard hook waits on the engine. The
            // buffer keeps the page the event brought, without a copy.
            let mut event = event;
            let page = match &mut event {
                Some(AccessibilityEvent::DocumentLoaded { title, root }) => {
                    // Even a new load of the same URL invalidates older asynchronous builds.
                    let url = root.attributes.get("url").cloned();
                    // A page the platform read again, unloaded, is the held one's refresh
                    // wherever the focus is (okur_core::aom::READ_AGAIN_ATTR).
                    let read_again = root
                        .attributes
                        .contains_key(okur_core::aom::READ_AGAIN_ATTR);
                    let refresh_only = root
                        .attributes
                        .contains_key(okur_core::aom::REFRESH_ONLY_ATTR);
                    give_way_to_keys();
                    let read = {
                        let eng = lock_engine(&engine_events);
                        guard_live(&event_fault, "page loaded", || {
                            (
                                eng.is_refresh(title, url.as_deref(), read_again || refresh_only),
                                eng.reading_marks(),
                            )
                        })
                    };
                    let Some((refresh, marks)) = read else {
                        continue;
                    };
                    if refresh_only && !refresh {
                        tracing::debug!("background refresh does not match the held page");
                        continue;
                    }
                    let Some(next_document) = document.checked_add(1) else {
                        event_fault.fault("document build generation exhausted");
                        break;
                    };
                    document = next_document;
                    let mut root = std::mem::replace(
                        root,
                        okur_core::AomNode::new(0, okur_core::Role::Document),
                    );
                    // Built as the reading choices read it, so the engine need not build
                    // it again.
                    if guard_live(&event_fault, "page marked", || marks.mark(&mut root)).is_none() {
                        continue;
                    }
                    if refresh {
                        let Some(permit) = build_permit(&build_budget) else {
                            overload();
                            break;
                        };
                        let (number, title) = (document, std::mem::take(title));
                        let built = built_tx.clone();
                        build_off_engine(event_fault.clone(), scope, move |sink| {
                            let started = std::time::Instant::now();
                            let buffer = VirtualBuffer::from_aom_owned(root);
                            tracing::debug!(
                                lines = buffer.lines.len(),
                                ms = started.elapsed().as_millis(),
                                "page refresh built"
                            );
                            publish_build(
                                sink,
                                scope,
                                &built,
                                (number, scope, live_generation, title, buffer, permit),
                            );
                        });
                        continue;
                    }
                    let started = std::time::Instant::now();
                    let Some(buffer) = guard_live(&event_fault, "page built", || {
                        VirtualBuffer::from_aom_owned(root)
                    }) else {
                        continue;
                    };
                    tracing::debug!(
                        lines = buffer.lines.len(),
                        ms = started.elapsed().as_millis(),
                        "page buffer built"
                    );
                    Some((std::mem::take(title), buffer))
                }
                _ => None,
            };
            // Page parts read again are spliced into the page and built on the
            // blocking pool, the engine taken only a moment to share its page.
            if let Some(AccessibilityEvent::PagePartsLoaded(parts)) = &mut event {
                if scope.is_some() && scope != document_scope {
                    tracing::debug!("page parts not for the installed document");
                    continue;
                }
                give_way_to_keys();
                let base = {
                    let mut eng = lock_engine(&engine_events);
                    guard_reduction(&event_fault, live_generation, scope, "page parts", || {
                        eng.sync_source_document_epoch(
                            scope.unwrap_or_else(|| source_document.current()),
                        );
                        source_document
                            .accepts(scope)
                            .then(|| eng.page_for_parts())
                            .flatten()
                    })
                    .flatten()
                };
                if let Some(base) = base {
                    let Some(permit) = build_permit(&build_budget) else {
                        overload();
                        break;
                    };
                    splice_off_engine(
                        base,
                        std::mem::take(parts),
                        1,
                        (
                            document,
                            scope.or(document_scope),
                            live_generation.or(document_live_generation),
                        ),
                        permit,
                        parts_tx.clone(),
                        event_fault.clone(),
                    );
                    continue;
                }
            }
            let spoken = {
                let _pause = commands.as_ref().map(CommandAdmission::pause_reduction);
                give_way_to_keys();
                let mut eng = lock_engine(&engine_events);
                let started = std::time::Instant::now();
                let reduced = guard_reduction(
                    &event_fault,
                    live_generation,
                    scope,
                    event_kind(event.as_ref()),
                    || {
                        // The original epoch, rather than a newly observed
                        // one, belongs to a scoped transaction.
                        eng.sync_source_document_epoch(
                            scope.unwrap_or_else(|| source_document.current()),
                        );
                        match (&event, page) {
                            (_, Some((title, buffer))) => {
                                document_scope = scope;
                                document_live_generation = live_generation;
                                eng.handle_document_loaded(&title, buffer)
                            }
                            (Some(event), None) => reduce_observation(
                                &mut eng,
                                event,
                                paired_region.as_deref(),
                                live_generation.is_some(),
                            ),
                            (None, None) => eng.on_idle(),
                        }
                    },
                );
                if reduced.is_some() && event.is_some() {
                    if let Some(generation) = live_generation {
                        last_reduced_live = Some((generation, scope));
                    }
                }
                if let Some(admission) = commands.as_ref() {
                    let ready = if focus_route.is_some() {
                        eng.shared_native_focus_ready()
                    } else {
                        eng.shared_detached_controls_ready()
                    };
                    if !ready && !reading_pilot {
                        admission.fixture_ready(0);
                    } else if focus_route.is_none() {
                        let generation = last_reduced_live
                            .and_then(|(generation, epoch)| {
                                (document_live_generation == Some(generation)
                                    && source_document.accepts(epoch))
                                .then_some(generation)
                            })
                            .unwrap_or(0);
                        admission.publish_fixture_readiness(
                            generation,
                            generation != 0 && eng.shared_detached_browse_ready(),
                        );
                    }
                }
                let spoken = reduced.flatten();
                let held = started.elapsed();
                if held > SLOW_ENGINE {
                    tracing::warn!(
                        event = event_kind(event.as_ref()),
                        ms = held.as_millis(),
                        "slow event handling"
                    );
                }
                // Idle ticks come every 150 ms of quiet; only events are timed, the
                // mouse's many moves aside.
                if event.is_some() && !matches!(event, Some(AccessibilityEvent::MouseMoved { .. }))
                {
                    tracing::debug!(
                        event = event_kind(event.as_ref()),
                        us = held.as_micros(),
                        "event handled"
                    );
                }
                // A control the event changed: its page is built again off the engine.
                // The page is copied first and let go, so that a change meanwhile does
                // not copy it under the lock.
                if event_fault.is_closed() {
                    break;
                }
                if let Some((generation, page)) =
                    guard_reduction(&event_fault, live_generation, scope, "page build", || {
                        eng.take_page_build()
                    })
                    .flatten()
                {
                    let Some(permit) = build_permit(&build_budget) else {
                        overload();
                        break;
                    };
                    let rebuilt = rebuilt_tx.clone();
                    let number = document;
                    let scope = document_scope;
                    let live_generation = document_live_generation;
                    build_off_engine(event_fault.clone(), scope, move |sink| {
                        let started = std::time::Instant::now();
                        let root = okur_core::AomNode::clone(&page);
                        drop(page);
                        let buffer = VirtualBuffer::from_aom_owned(root);
                        tracing::debug!(
                            generation,
                            lines = buffer.lines.len(),
                            ms = started.elapsed().as_millis(),
                            "page built after a change"
                        );
                        publish_build(
                            sink,
                            scope,
                            &rebuilt,
                            (number, scope, live_generation, generation, buffer, permit),
                        );
                    });
                }
                spoken
            };
            // Copied for the log and the console only when one of them takes it
            // (performance review 2026-10-23, T19).
            let shown = live_generation.is_none()
                && (console_lines.is_some() || tracing::enabled!(tracing::Level::DEBUG));
            if let Some(msg) = spoken.filter(|_| shown) {
                // One line per utterance, so the debug log stays line-oriented.
                let msg = msg
                    .replace(['\u{001d}', '\u{001e}'], "")
                    .replace('\n', " | ");
                tracing::debug!(%msg, "spoken for event");
                if let Some(console) = &console_lines {
                    let _ = console.try_send(format!("[Event Spoken] {msg}"));
                }
            }
        }
        if let Some(work) = settings_work.take() {
            let _ = work.finish(TerminalOutcome::OutcomeUnknown);
        }
        if let Some(reducer) = command_reducer.as_mut().filter(|_| preview_exit.is_some()) {
            while let Some(terminal) = reducer.take_terminal() {
                log_command_terminal(terminal);
            }
        }
        if reading_pilot {
            if let Some(driver) = focus_route.as_mut() {
                let drained = driver.retire_reading(&event_fault).await;
                drain_confirmed.store(drained, std::sync::atomic::Ordering::Release);
            }
        }
    }
}

// Startup can already have attached a selected native owner, even though
// no hook or reducer task exists yet. Use the same drain fence as ordinary
// shutdown, leaving the source alive to service original native receipts.
async fn stop_startup<O: SharedReadingOwner + ?Sized>(
    admission: Option<&CommandAdmission>,
    reading: &mut Option<ReadingRoute<O>>,
    sink: &EventSink,
    hook: Option<&mut dyn KeyboardHook>,
    source: &mut dyn EventSource,
) -> bool {
    if reading.is_some() {
        if let Some(admission) = admission {
            admission.emergency_stop();
        }
    }
    sink.retire_on_shutdown();
    let hook_stopped = hook.is_none_or(|hook| hook.stop().is_ok());
    let drained = match reading {
        Some(route) => route.retire_and_drain(sink).await,
        None => true,
    };
    let source_stopped = source.stop().is_ok();
    let complete = hook_stopped && drained && source_stopped;
    if !complete && reading.is_some() {
        tracing::error!("shared reading startup ended without independent native drain or stop");
    }
    complete
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HostLane {
    Ordinary,
    Portable,
    SelectedSettings,
    SelectedPreview,
}

async fn run_inner<O, F>(
    platform: Platform,
    config: Config,
    exits: Exits,
    mut shared_output: Option<Box<dyn SharedFocusOutput>>,
    mut shared_reading: Option<ReadingRoute<O>>,
    lane: HostLane,
    launch: impl FnOnce(EventLoop<O>) -> EventTask<F>,
) -> Result<ExitReason, RuntimeError>
where
    O: SharedReadingOwner + ?Sized,
    F: Future<Output = ()>,
{
    let settings_only = lane == HostLane::SelectedSettings;
    let preview = lane == HostLane::SelectedPreview;
    let portable = lane == HostLane::Portable;
    let Platform {
        keyboard_hook: mut hook,
        event_source: mut event_listener,
        synthesizers,
        ui_spawner,
        actions,
        clock,
        sounds,
        start_options,
    } = platform;
    let Config {
        settings,
        layers,
        settings_folder,
        first_start,
        speech_log,
        buffer,
        is_fixture,
        console,
    } = config;
    let Exits {
        sender: exit_tx,
        received: mut exit_rx,
    } = exits;
    if portable {
        if let Ok(reason) = exit_rx.try_recv() {
            return Ok(reason);
        }
    }
    // Speech on its own thread, which makes the synthesizer it calls: the keyboard hook never
    // waits for a synthesizer.
    let reading_pilot = shared_reading.is_some();
    let synthesizer = settings.voice.synthesizer;
    let mut speech = if reading_pilot {
        // Existing compatibility engine only, with no physical speech
        // backend and no speech log. The native owner uses only W2.
        SpeechThread::start_shared_compatibility()
    } else if portable {
        let voice = settings.voice.clone();
        SpeechThread::start(speech_log, move || {
            match TtsManager::verified_startup(synthesizers, &voice) {
                Ok(manager) => manager,
                Err(_) => {
                    // Do not expose private IDs or start a fallback owner.
                    tracing::error!("verified portable speech startup refused");
                    TtsManager::silent()
                }
            }
        })
    } else {
        SpeechThread::start(speech_log, move || {
            TtsManager::starting(synthesizers, synthesizer)
        })
    };
    if !speech.is_healthy()
        || (portable && speech.engine_name() == "No Speech")
        || (!reading_pilot
            && synthesizer != okur_core::settings::Synthesizer::NoSpeech
            && speech.engine_name() == "No Speech")
    {
        return Err(RuntimeError::Speech(
            "No usable synthesizer; keyboard hook not installed".into(),
        ));
    }
    if !portable {
        okur_core::speech::SpeechOutput::configure(&mut speech, &settings.voice);
    }

    if console {
        println!("============================================================");
        println!("  Okur, an open screen reader");
        println!("  TTS Driver: {}", speech.engine_name());
        println!("============================================================");
    }

    let mut cursor = okur_core::VirtualCursor::new(buffer);
    cursor.move_to_start();

    // OS accessibility events and caret text both reach the engine through this channel.
    let healthy = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let fault_health = healthy.clone();
    let fault_exit = exit_tx.clone();
    let (event_tx, event_rx) = EventSink::bounded(256, move || {
        fault_health.store(false, std::sync::atomic::Ordering::Release);
        fault_exit.send(ExitReason::RuntimeFault);
    });
    // Deliberate fail-closed gate until all live command effects use typed
    // ports and W2's output fencing is available. No native adapter in the
    // baseline opts in. The fixture path exercises the real single reducer.
    let hook_mode = if settings_only {
        crate::hook::SharedHookMode::Legacy
    } else {
        hook.shared_hook_mode()
    };
    if !settings_only
        && (hook_mode == crate::hook::SharedHookMode::TypedFocus) != shared_output.is_some()
    {
        return Err(RuntimeError::Hook(
            "Typed focus requires explicit native and W2 opt-in".into(),
        ));
    }
    if hook_mode == crate::hook::SharedHookMode::TypedFocus && (actions.is_some() || is_fixture) {
        return Err(RuntimeError::Hook(
            "Typed native focus excludes legacy actions and detached fixtures".into(),
        ));
    }
    let shared_admission = match hook_mode {
        crate::hook::SharedHookMode::Legacy if !settings_only => None,
        mode => {
            if mode == crate::hook::SharedHookMode::DetachedFixture
                && (!is_fixture || actions.is_some())
            {
                return Err(RuntimeError::Hook(
                    "Live shared command execution not yet qualified".into(),
                ));
            }
            let profile = CommandProfile::inherited(1, settings.keyboard)
                .map_err(|_| RuntimeError::Hook("Invalid shared command profile".into()))?;
            let admission = match mode {
                crate::hook::SharedHookMode::DetachedFixture => {
                    CommandAdmission::new_fixture(event_tx.clone(), profile)
                }
                crate::hook::SharedHookMode::TypedFocus if preview => {
                    CommandAdmission::new_typed_preview(event_tx.clone(), profile)
                }
                crate::hook::SharedHookMode::TypedFocus if reading_pilot => {
                    CommandAdmission::new_typed_reading(event_tx.clone(), profile)
                }
                crate::hook::SharedHookMode::TypedFocus => {
                    CommandAdmission::new_typed_focus(event_tx.clone(), profile)
                }
                _ => CommandAdmission::new(event_tx.clone(), profile),
            }
            .map_err(|_| RuntimeError::Hook("Cannot allocate shared command lane".into()))?;
            Some(admission)
        }
    };
    if let Some(admission) = &shared_admission {
        admission.connect_emergency_exit(exit_tx.clone());
        admission.set_fixture_clock_ready(is_fixture && clock.is_some());
        if let Some(output) = shared_output.as_mut() {
            output.attach(admission)?;
        }
        if let Some(reading) = shared_reading.as_mut() {
            let port = reading
                .connection
                .port()
                .ok_or_else(|| RuntimeError::Speech("shared reading port not attached".into()))?;
            if let Err(error) = reading.owner.attach(&event_tx, &port) {
                if settings_only || preview {
                    stop_startup(
                        Some(admission),
                        &mut shared_reading,
                        &event_tx,
                        None,
                        event_listener.as_mut(),
                    )
                    .await;
                }
                return Err(error);
            }
        }
    }
    let command_reducer = shared_admission
        .as_ref()
        .filter(|_| !settings_only)
        .map(CommandAdmission::claim_reducer)
        .transpose()
        .map_err(|_| RuntimeError::Hook("Cannot claim shared command reducer".into()))?;
    let source_document = event_tx.document_epoch();
    // What tells the exit path that Okur's last words were said.
    let speech_idle = speech.idle();
    let _supervisor = event_tx.supervise(speech_idle.clone()).map_err(|error| {
        RuntimeError::EventSource(format!("Cannot start runtime supervisor: {error}"))
    })?;
    let key_watch = event_tx.watch_worker(
        "keyboard handling deadline",
        std::time::Duration::from_millis(750),
    );
    let engine_watch = event_tx.watch_worker(
        "engine event handling deadline",
        std::time::Duration::from_secs(15),
    );
    // Say All's progress: the mark of each part the synthesizer starts comes back to
    // the event loop, which moves the virtual cursor to its line.
    let (marks_tx, marks_rx) = tokio::sync::mpsc::channel::<u64>(64);
    let marks_health = healthy.clone();
    let marks_exit = exit_tx.clone();
    speech.report_marks(Box::new(move |mark| {
        if let Err(tokio::sync::mpsc::error::TrySendError::Full(_)) = marks_tx.try_send(mark) {
            if marks_health.swap(false, std::sync::atomic::Ordering::AcqRel) {
                marks_exit.send(ExitReason::RuntimeFault);
                tracing::error!("speech progress queue exhausted; releasing keyboard");
            }
        }
    }));
    let mut engine = ScreenReaderEngine::new(cursor, Box::new(speech));
    // Enter on an edit focuses it in the page, Enter/Space on a control activates it.
    if let Some(start) = actions {
        engine.set_actions(start(event_tx.clone()));
    }
    // Okur's own windows (the Virtual Viewer on screen), drawn by okur-ui.
    let mut ui_closer = None;
    let ui = if settings_only || preview {
        ProcessUiHost::start_selected_settings(event_tx.clone(), ui_spawner)
    } else if portable {
        ProcessUiHost::start_portable(event_tx.clone(), ui_spawner)
    } else {
        ProcessUiHost::start(event_tx.clone(), ui_spawner)
    };
    if portable && ui.is_none() {
        event_tx.retire_on_shutdown();
        return Err(RuntimeError::EventSource(
            "Required portable UI helper unavailable; keyboard hook not installed".into(),
        ));
    }
    if let Some(ui) = ui {
        ui_closer = Some(ui.closer());
        engine.set_ui(Box::new(ui));
    }
    engine.set_settings_layers(layers);
    // A big page whose control changed is built again off the engine, which the keyboard
    // hook waits on (performance review P3); a smaller one at once, in a few milliseconds.
    engine.set_page_builds_elsewhere(PAGE_BUILDS_ELSEWHERE_FROM);
    engine.sync_source_document_epoch(source_document.current());
    // The settings dialog keeps what it changes in the settings folder, and so do custom
    // labels.
    if let Some(folder) = settings_folder {
        // Written on a thread of its own, off the engine's, which the keyboard hook waits on
        // (performance review 2026-10-25, finding 7; 2026-11-02, speech finding 9).
        let store = BackgroundStore::new(folder.clone());
        engine.set_custom_labels(folder.load_labels(), Some(Box::new(store.clone())));
        engine.set_placemarkers(folder.load_placemarkers(), Some(Box::new(store.clone())));
        engine.set_kept_titles(folder.load_excel_titles(), Some(Box::new(store.clone())));
        engine.set_flexible_web_rules(
            folder.load_flexible_web_rules(),
            Some(Box::new(store.clone())),
        );
        engine.set_notification_rules(
            folder.load_notification_rules(),
            Some(Box::new(store.clone())),
        );
        engine.set_settings_history(&folder.load_settings_history());
        if let Some(options) = start_options {
            engine.set_start_options(options);
        }
        if first_start {
            if let Err(e) = std::fs::create_dir_all(folder.folder()) {
                tracing::warn!(folder = ?folder.folder(), error = %e, "settings folder not made");
            }
            engine.open_startup_wizard();
        }
        engine.set_settings_store(Box::new(store));
    }
    let profile_control = shared_reading
        .as_mut()
        .and_then(|reading| reading.owner.selected_profile_control());
    if (settings_only || preview) && profile_control.is_none() {
        stop_startup(
            shared_admission.as_ref(),
            &mut shared_reading,
            &event_tx,
            None,
            event_listener.as_mut(),
        )
        .await;
        return Err(RuntimeError::Speech(
            "Selected settings requires an exact profile owner".into(),
        ));
    }
    if let Some(control) = profile_control {
        if engine.set_selected_profile_control(control).is_err() {
            stop_startup(
                shared_admission.as_ref(),
                &mut shared_reading,
                &event_tx,
                None,
                event_listener.as_mut(),
            )
            .await;
            return Err(RuntimeError::Speech(
                "Selected profile settings workflow unavailable".into(),
            ));
        }
    }
    if preview {
        engine.defer_selected_settings_notices();
    }
    // Say System Time (Insert+F12) in the user's locale formats; a notification rule's sound.
    if let Some(clock) = clock {
        engine.set_clock(clock);
    }
    if let Some(sounds) = sounds {
        engine.set_sounds(sounds);
    }
    // Insert+F4: the engine asks; the runtime stops.
    let command_exit = exit_tx.clone();
    engine.set_exit(Box::new(move || command_exit.send(ExitReason::Command)));
    OKUR_KEYS.store(
        okur_keys(&engine.settings.keyboard),
        std::sync::atomic::Ordering::Relaxed,
    );
    let engine = Arc::new(Mutex::new(engine));

    // Announce startup
    {
        let mut eng = lock_engine(&engine);
        if is_fixture {
            eng.app_mode = okur_core::engine::AppMode::VirtualBuffer;
            let doc_name = eng.cursor.buffer.document_title().unwrap_or("Document");
            let welcome = format!("{}  \u{001d} Virtual PC Cursor \u{001e}", doc_name);
            say_to_console(
                console,
                &format!("[Okur] {}", welcome.replace(['\u{001d}', '\u{001e}'], "")),
            );
            eng.speech.speak(&welcome, true);
        } else {
            eng.app_mode = okur_core::engine::AppMode::NativeControl;
            tracing::debug!("initial native navigation mode");
        }
    }

    // Never take over the keyboard before a required event source has started.
    if let Err(error) = event_listener.start(event_tx.clone()) {
        healthy.store(false, std::sync::atomic::Ordering::Release);
        stop_startup(
            shared_admission.as_ref(),
            &mut shared_reading,
            &event_tx,
            None,
            event_listener.as_mut(),
        )
        .await;
        return Err(error);
    }
    if !healthy.load(std::sync::atomic::Ordering::Acquire) {
        stop_startup(
            shared_admission.as_ref(),
            &mut shared_reading,
            &event_tx,
            None,
            event_listener.as_mut(),
        )
        .await;
        return Err(RuntimeError::EventSource(
            "Accessibility ingress faulted during startup".into(),
        ));
    }

    if let Ok(reason) = exit_rx.try_recv() {
        healthy.store(false, std::sync::atomic::Ordering::Release);
        let complete = stop_startup(
            shared_admission.as_ref(),
            &mut shared_reading,
            &event_tx,
            None,
            event_listener.as_mut(),
        )
        .await;
        return Ok(if reading_pilot && !complete {
            ExitReason::RuntimeFault
        } else {
            reason
        });
    }

    if preview
        && !shared_reading
            .as_ref()
            .and_then(|reading| reading.connection.port())
            .is_some_and(|port| port.health_deadline().is_ok())
    {
        stop_startup(
            shared_admission.as_ref(),
            &mut shared_reading,
            &event_tx,
            None,
            event_listener.as_mut(),
        )
        .await;
        return Err(RuntimeError::Speech(
            "Private preview initial selected output unavailable".into(),
        ));
    }

    if settings_only {
        let ready = shared_reading
            .as_ref()
            .and_then(|reading| reading.connection.port())
            .is_some_and(|port| port.health_deadline().is_ok());
        let opened = ready && lock_engine(&engine).open_selected_settings().is_ok();
        if !opened {
            stop_startup(
                shared_admission.as_ref(),
                &mut shared_reading,
                &event_tx,
                None,
                event_listener.as_mut(),
            )
            .await;
            return Err(RuntimeError::Speech(
                "Selected settings initial health or UI unavailable".into(),
            ));
        }
    }

    // Install low-level keyboard hook
    let engine_cb = Arc::clone(&engine);

    let hook_health = healthy.clone();
    let hook_fault = event_tx.clone();
    let hook_document = source_document.clone();
    let hook_speech = speech_idle.clone();
    let hook_result = if settings_only {
        Ok(())
    } else if let Some(admission) = &shared_admission {
        match admission.claim_input_owner() {
            Ok(owner) => hook.start_shared(owner),
            Err(_) => Err(RuntimeError::Hook(
                "Shared input owner already claimed".into(),
            )),
        }
    } else {
        hook.start(Box::new(move |event| {
            let _work = key_watch.as_ref().map(|watch| watch.begin());
            if !hook_health.load(std::sync::atomic::Ordering::Acquire) || !hook_speech.is_healthy()
            {
                return KeyAction::PassThrough;
            }
            // Windows silently removes a low-level keyboard hook that once exceeds
            // LowLevelHooksTimeout, so the hook never waits long for the engine: a key
            // that finds it busy for 150 ms passes to the application, unless it is Okur's.
            let arrived = std::time::Instant::now();
            let guard = take_for_key(&engine_cb, arrived);
            let Some(mut eng) = guard else {
                if !hook_health.load(std::sync::atomic::Ordering::Acquire)
                    || !hook_speech.is_healthy()
                {
                    return KeyAction::PassThrough;
                }
                let action =
                    busy_key_action(&event, OKUR_KEYS.load(std::sync::atomic::Ordering::Relaxed));
                tracing::warn!(?action, "engine busy: key not handled");
                return action;
            };
            {
                if !hook_health.load(std::sync::atomic::Ordering::Acquire)
                    || !hook_speech.is_healthy()
                {
                    return KeyAction::PassThrough;
                }
                let waited = arrived.elapsed();
                let started = std::time::Instant::now();
                let action = guard_live(&hook_fault, "key handling panic", || {
                    eng.sync_source_document_epoch(hook_document.current());
                    eng.handle_key_event(&event)
                })
                .unwrap_or(KeyAction::PassThrough);
                OKUR_KEYS.store(
                    okur_keys(&eng.settings.keyboard),
                    std::sync::atomic::Ordering::Relaxed,
                );
                let held = started.elapsed();
                if waited > SLOW_ENGINE || held > SLOW_ENGINE {
                    tracing::warn!(
                        waited_ms = waited.as_millis(),
                        held_ms = held.as_millis(),
                        "slow key handling"
                    );
                }
                if event.is_down {
                    tracing::debug!(
                        ctrl = event.modifiers.ctrl,
                        shift = event.modifiers.shift,
                        alt = event.modifiers.alt,
                        insert = event.modifiers.insert,
                        ?action,
                        mode = ?eng.app_mode,
                        forms = eng.forms_mode,
                        waited_us = waited.as_micros(),
                        held_us = held.as_micros(),
                        "key"
                    );
                }
                if hook_health.load(std::sync::atomic::Ordering::Acquire) {
                    action
                } else {
                    KeyAction::PassThrough
                }
            }
        }))
    };
    if let Err(error) = hook_result {
        healthy.store(false, std::sync::atomic::Ordering::Release);
        stop_startup(
            shared_admission.as_ref(),
            &mut shared_reading,
            &event_tx,
            Some(hook.as_mut()),
            event_listener.as_mut(),
        )
        .await;
        return Err(error);
    }

    let drain_confirmed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut event_task = launch(EventLoop {
        engine_events: engine.clone(),
        commands: shared_admission.clone(),
        command_reducer,
        focus_route: shared_output
            .map(|output| FocusRouteDriver::with_reading(output, shared_reading)),
        console_lines: console.then(spawn_console),
        event_health: healthy.clone(),
        event_fault: event_tx.clone(),
        engine_watch,
        source_document,
        event_rx,
        marks_rx,
        reading_pilot,
        settings_exit: settings_only.then(|| exit_tx.clone()),
        preview_exit: preview.then(|| exit_tx.clone()),
        local_placement: false,
        drain_confirmed: drain_confirmed.clone(),
    });

    if portable && exit_rx.is_empty() {
        if healthy.load(std::sync::atomic::Ordering::Acquire)
            && hook.is_active()
            && event_listener.is_active()
            && speech_idle.is_healthy()
            && !event_task.is_finished()
            && ui_closer.is_some()
        {
            // Fixed content-free admission receipt, not an acoustic claim.
            // The package verifier also retains the original reader/helper.
            println!("ALLALOUD_PORTABLE_READY");
        } else {
            healthy.store(false, std::sync::atomic::Ordering::Release);
            exit_tx.send(ExitReason::RuntimeFault);
        }
    }
    if !is_fixture {
        say_to_console(console, "[Okur] Ready in live native navigation mode.");
    }

    if console {
        println!("\nOkur is running.");
        println!("Navigation shortcuts active:");
        println!("  - Arrow keys: Navigate lines / characters");
        println!("  - Ctrl+Left/Right: Navigate words");
        println!("  - Ctrl+Home / Ctrl+End: Document start / end");
        println!("  - H / Shift+H: Next / prior heading");
        println!("  - 1..6: Next heading by level");
        println!("  - U / Shift+U: Next / prior link");
        println!("  - T / Shift+T: Next / prior table");
        println!("  - Tab / Shift+Tab: Interactive controls");
        println!("  - Enter: Forms mode on edits");
        println!("  - Esc: Exit forms mode to Virtual PC Cursor");
        println!("  - Ctrl: Silence speech");
        println!("Press Ctrl+C to stop Okur.\n");
    }

    // Ctrl+C in the console, or a reason from the exit channel. A program without a console
    // never hears Ctrl+C.
    let interrupted = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    tokio::pin!(interrupted);
    let mut health_tick = tokio::time::interval(std::time::Duration::from_millis(250));
    let mut reason = loop {
        tokio::select! {
            biased;
            () = &mut interrupted => break ExitReason::Interrupted,
            Some(reason) = exit_rx.recv() => break reason,
            // Only the local placement needs polling here. The worker
            // continues on its existing Tokio task exactly as before.
            () = &mut event_task, if event_task.is_local() => break ExitReason::RuntimeFault,
            _ = health_tick.tick() => {
                if (!settings_only && !hook.is_active()) || !event_listener.is_active() || !speech_idle.is_healthy()
                    || event_task.is_finished()
                {
                    healthy.store(false, std::sync::atomic::Ordering::Release);
                    tracing::error!("required runtime worker stopped; releasing keyboard");
                    break ExitReason::RuntimeFault;
                }
            }
        }
    };
    healthy.store(false, std::sync::atomic::Ordering::Release);
    // Publish selected-modal retirement before emergency_stop invalidates
    // its shared output epoch. A concurrent idle health renewal must not
    // mistake normal closure for loss of the original native voice.
    if settings_only || preview {
        event_tx.retire_on_shutdown();
    }
    if let Some(admission) = &shared_admission {
        admission.emergency_stop();
    }
    if !settings_only && !preview {
        event_tx.retire_on_shutdown();
    }
    tracing::info!(?reason, "Okur stops");
    if console {
        println!("\nShutting down Okur...");
    }

    // The keyboard first, so that no key is held back while Okur goes; then nothing more
    // is read or said but Okur's last words.
    if !reading_pilot {
        event_task.abort();
    }
    if let Err(error) = if settings_only { Ok(()) } else { hook.stop() } {
        tracing::error!(%error, "keyboard hook stop failed");
        if reading_pilot || portable {
            reason = ExitReason::RuntimeFault;
        }
    }
    let mut shared_task_joined = false;
    if reading_pilot {
        // Wake the existing reducer after independent retirement. No new
        // scheduler; the existing two-ms poll also observes shutdown.
        shared_task_joined =
            tokio::time::timeout(std::time::Duration::from_millis(50), &mut event_task)
                .await
                .is_ok();
        if !shared_task_joined {
            event_task.abort();
            tracing::warn!("shared reading shutdown exceeded bounded owner service");
        }
    }
    if let Err(error) = event_listener.stop() {
        tracing::error!(%error, "event listener stop failed");
        if reading_pilot || portable {
            reason = ExitReason::RuntimeFault;
        }
    }
    // A completed task or elapsed drain deadline is not a native
    // release receipt. Fail qualification explicitly on missing proof.
    if reading_pilot
        && (!shared_task_joined || !drain_confirmed.load(std::sync::atomic::Ordering::Acquire))
    {
        tracing::error!("shared reading ended without independent native drain");
        reason = ExitReason::RuntimeFault;
    }
    if let Some(admission) = &shared_admission {
        // Native hook removal is deliberately first. Give an aborted reducer
        // a bounded opportunity to drop its in-flight token before draining.
        if !shared_task_joined
            && tokio::time::timeout(std::time::Duration::from_millis(50), &mut event_task)
                .await
                .is_err()
        {
            tracing::error!("shared reducer did not retire within shutdown bound");
        }
        for unresolved in admission.shutdown_inventory() {
            tracing::warn!(command_id = unresolved.id.get(), ?unresolved.phase, ?unresolved.native,
                "shared command unresolved at shutdown; not a terminal");
        }
    }
    // The engine, within a while: a handler stuck holding it left a process with no keyboard
    // and no speech that held the desktop's lock, until a new start ended it (performance
    // review 2026-11-02, speech finding 11).
    let said = match take_within(&engine, EXIT_WAIT) {
        Some(mut eng) => {
            eng.shutdown_actions();
            // The settings applied last are kept before Okur goes.
            eng.flush_settings();
            if settings_only
                || preview
                || matches!(reason, ExitReason::EndSession | ExitReason::EmergencyStop)
            {
                eng.speech.stop();
                false
            } else {
                let words = if reason == ExitReason::RuntimeFault {
                    "Screen reader runtime failed. Restart the reader or use another screen reader."
                        .to_owned()
                } else {
                    eng.exit_words()
                };
                eng.speech.speak(&words, true);
                true
            }
        }
        None => {
            tracing::error!("the engine is held: Okur goes without its last words");
            if portable {
                reason = ExitReason::RuntimeFault;
            }
            false
        }
    };
    if said || portable {
        let idle = speech_idle.wait(std::time::Duration::from_millis(1500));
        if portable
            && (!idle || !speech_idle.verify_native_drain(std::time::Duration::from_millis(1000)))
        {
            tracing::error!("portable original speech completion unestablished before exit");
            reason = ExitReason::RuntimeFault;
        }
    }
    if let Some(ui) = ui_closer {
        let clean = ui.close(std::time::Duration::from_millis(500));
        if (settings_only || preview || portable) && !clean {
            tracing::error!("original required UI helper exit/pipe drain unestablished");
            reason = ExitReason::RuntimeFault;
        }
    }
    Ok(reason)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    struct BarrierSpeech(Arc<Mutex<Vec<String>>>);
    impl okur_core::speech::SpeechOutput for BarrierSpeech {
        fn speak(&mut self, text: &str, _: bool) {
            if let Ok(mut history) = self.0.lock() {
                history.push(text.to_owned());
            }
        }
        fn stop(&mut self) {}
    }

    fn barrier_engine() -> (Mutex<ScreenReaderEngine>, Arc<Mutex<Vec<String>>>) {
        let history = Arc::new(Mutex::new(Vec::new()));
        let engine = ScreenReaderEngine::new(
            okur_core::VirtualCursor::new(VirtualBuffer::from_aom(&AomNode::new(
                0,
                okur_core::Role::Document,
            ))),
            Box::new(BarrierSpeech(history.clone())),
        );
        (Mutex::new(engine), history)
    }

    fn barrier_observation() -> AccessibilityEvent {
        AccessibilityEvent::AppNotification {
            text: "synthetic lifecycle barrier".into(),
            politeness: okur_core::event::Politeness::Assertive,
            app: Some("fixture".into()),
        }
    }

    #[test]
    fn lifecycle_winning_before_entry_prevents_engine_mutation(
    ) -> Result<(), okur_core::semantic_contract::ErrorCode> {
        use crate::events::{LiveContext, ProviderHealth};
        use okur_core::semantic_contract::*;
        use std::sync::Barrier;
        let (sink, _rx) = EventSink::bounded(8, || {});
        let provider = ProviderInstanceId::FIRST;
        let context = LiveContext {
            resolved: ScopeState {
                scope: Scope {
                    provider: Some(provider),
                    process: Some(ProcessIncarnation::FIRST),
                    window: Some(WindowIncarnation::FIRST),
                    focus: Some(FocusGeneration::FIRST),
                    ..Scope::session(SessionId::FIRST)
                },
                object: None,
                revision: None,
                text_revision: None,
            },
            permission: Permission::Granted,
            sensitivity: Sensitivity::Ordinary,
            editable: Fact::Known(false),
            health: ProviderHealth::Healthy,
        };
        let generation = sink.publish_live_contexts(0, &[context])?;
        let epoch = Some(sink.document_epoch().current());
        let before = Barrier::new(2);
        let after = Barrier::new(2);
        let mut next = context;
        next.resolved.scope.focus = FocusGeneration::FIRST.checked_next();
        let (engine, history) = barrier_engine();
        let event = barrier_observation();
        std::thread::scope(|threads| {
            threads.spawn(|| {
                before.wait();
                let transition = sink.publish_live_contexts(generation, &[next]);
                after.wait();
                assert!(transition.is_ok());
            });
            let mut engine = lock_engine(&engine);
            before.wait();
            after.wait();
            let result = guard_reduction(&sink, Some(generation), epoch, "test reducer", || {
                reduce_observation(&mut engine, &event, None, true)
            });
            assert_eq!(result, None);
            assert!(history.lock().is_ok_and(|history| history.is_empty()));
        });
        assert!(!sink.is_closed());
        Ok(())
    }

    #[test]
    fn invalidation_after_logical_entry_quarantines_legacy_engine(
    ) -> Result<(), okur_core::semantic_contract::ErrorCode> {
        use crate::events::{LiveContext, LiveInvalidation, ProviderHealth};
        use okur_core::semantic_contract::*;
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::sync::Barrier;
        // Run normal foreground change, emergency and protected transition.
        for transition in 0..3 {
            let count = Arc::new(AtomicU64::new(0));
            let faults = count.clone();
            let (sink, _rx) = EventSink::bounded(8, move || {
                faults.fetch_add(1, Ordering::AcqRel);
            });
            let provider = ProviderInstanceId::FIRST;
            let context = LiveContext {
                resolved: ScopeState {
                    scope: Scope {
                        provider: Some(provider),
                        process: Some(ProcessIncarnation::FIRST),
                        window: Some(WindowIncarnation::FIRST),
                        focus: Some(FocusGeneration::FIRST),
                        ..Scope::session(SessionId::FIRST)
                    },
                    object: None,
                    revision: None,
                    text_revision: None,
                },
                permission: Permission::Granted,
                sensitivity: Sensitivity::Ordinary,
                editable: Fact::Known(false),
                health: ProviderHealth::Healthy,
            };
            let generation = sink.publish_live_contexts(0, &[context])?;
            let epoch = Some(sink.document_epoch().current());
            let entered = Barrier::new(2);
            let invalidated = Barrier::new(2);
            let mut next = context;
            next.resolved.scope.focus = FocusGeneration::FIRST.checked_next();
            let (engine, history) = barrier_engine();
            let event = barrier_observation();
            std::thread::scope(|threads| {
                threads.spawn(|| {
                    entered.wait();
                    let result = match transition {
                        0 => sink.publish_live_contexts(generation, &[next]).map(|_| ()),
                        1 => {
                            sink.invalidate_live(LiveInvalidation::EmergencyStop);
                            Err(ErrorCode::Fault)
                        }
                        _ => {
                            next.sensitivity = Sensitivity::Protected;
                            sink.publish_live_contexts(generation, &[next]).map(|_| ())
                        }
                    };
                    // Release the barrier before asserting to avoid a test hang.
                    invalidated.wait();
                    assert_eq!(
                        result,
                        Err(if transition == 2 {
                            ErrorCode::Protected
                        } else {
                            ErrorCode::Fault
                        })
                    );
                    assert!(sink.is_closed());
                    assert!(sink.live_lease(provider).is_none());
                });
                let mut engine = lock_engine(&engine);
                let result =
                    guard_reduction(&sink, Some(generation), epoch, "test reducer", || {
                        entered.wait();
                        invalidated.wait();
                        // An already-entered legacy call cannot be rolled back.
                        reduce_observation(&mut engine, &event, None, true)
                    });
                assert_eq!(result, None);
                // The actual legacy reducer DID submit speech. C1 retires
                // this session and discards its return, not its direct output.
                assert!(history
                    .lock()
                    .is_ok_and(|history| history.as_slice() == ["synthetic lifecycle barrier"]));
                assert_eq!(
                    guard_reduction(
                        &sink,
                        Some(generation),
                        epoch,
                        "test retired reducer",
                        || {
                            reduce_observation(&mut engine, &event, None, true);
                        }
                    ),
                    None
                );
                assert!(history.lock().is_ok_and(|history| history.len() == 1));
            });
            assert_eq!(count.load(Ordering::Acquire), 1);
        }
        Ok(())
    }

    #[test]
    fn unchanged_heartbeat_during_reduction_is_not_a_conflict(
    ) -> Result<(), okur_core::semantic_contract::ErrorCode> {
        use crate::events::{LiveContext, ProviderHealth};
        use okur_core::semantic_contract::*;
        use std::sync::Barrier;
        let (sink, _rx) = EventSink::bounded(8, || {});
        let context = LiveContext {
            resolved: ScopeState {
                scope: Scope {
                    provider: Some(ProviderInstanceId::FIRST),
                    process: Some(ProcessIncarnation::FIRST),
                    window: Some(WindowIncarnation::FIRST),
                    focus: Some(FocusGeneration::FIRST),
                    ..Scope::session(SessionId::FIRST)
                },
                object: None,
                revision: None,
                text_revision: None,
            },
            permission: Permission::Granted,
            sensitivity: Sensitivity::Ordinary,
            editable: Fact::Known(false),
            health: ProviderHealth::Healthy,
        };
        let generation = sink.publish_live_contexts(0, &[context])?;
        let epoch = Some(sink.document_epoch().current());
        let entered = Barrier::new(2);
        let renewed = Barrier::new(2);
        let (engine, history) = barrier_engine();
        let event = barrier_observation();
        std::thread::scope(|threads| {
            threads.spawn(|| {
                entered.wait();
                let result = sink.publish_live_contexts(generation, &[context]);
                renewed.wait();
                assert_eq!(result, Ok(generation));
            });
            let mut engine = lock_engine(&engine);
            let result = guard_reduction(&sink, Some(generation), epoch, "test heartbeat", || {
                entered.wait();
                renewed.wait();
                reduce_observation(&mut engine, &event, None, true)
            });
            assert_eq!(
                result.flatten().as_deref(),
                Some("synthetic lifecycle barrier")
            );
        });
        assert!(!sink.is_closed());
        assert!(history.lock().is_ok_and(|history| history.len() == 1));
        Ok(())
    }

    #[tokio::test]
    async fn proven_atomic_pairs_preserve_rules_and_independent_repeats(
    ) -> Result<(), okur_core::semantic_contract::ErrorCode> {
        use crate::events::{LiveContext, LiveEnvelope, ProviderHealth};
        use okur_core::event::{LiveRegionEvent, Politeness};
        use okur_core::semantic_contract::*;
        use okur_core::speech::SpeechOutput;
        use okur_core::ui::notifications::{NotificationRules, Rule, RuleType, SpeechAction};

        struct Recording(Arc<Mutex<Vec<String>>>);
        impl SpeechOutput for Recording {
            fn speak(&mut self, text: &str, _: bool) {
                if let Ok(mut history) = self.0.lock() {
                    history.push(text.to_owned());
                }
            }
            fn stop(&mut self) {}
        }

        let (sink, mut rx) = EventSink::bounded(8, || {});
        let provider = ProviderInstanceId::FIRST;
        let scope = Scope {
            provider: Some(provider),
            process: Some(ProcessIncarnation::FIRST),
            window: Some(WindowIncarnation::FIRST),
            focus: Some(FocusGeneration::FIRST),
            ..Scope::session(SessionId::FIRST)
        };
        let target = ObjectRef {
            scope: ObjectScope {
                session: scope.session,
                provider,
                process: ProcessIncarnation::FIRST,
                window: WindowIncarnation::FIRST,
                root: None,
                generation: ObjectGeneration::FIRST,
            },
            token: ObjectToken::FIRST,
        };
        let revision = RevisionRef {
            object: target,
            revision: Revision::FIRST,
        };
        let current = ScopeState {
            scope,
            object: Some(target),
            revision: Some(revision),
            text_revision: None,
        };
        let context = LiveContext {
            resolved: current,
            permission: Permission::Granted,
            sensitivity: Sensitivity::Ordinary,
            editable: Fact::Known(false),
            health: ProviderHealth::Healthy,
        };
        let generation = sink.publish_live_contexts(0, &[context])?;
        let source = SourceRef {
            session: scope.session,
            provider: Some(provider),
            source: SourceId::FIRST,
        };
        sink.register_live_source(generation, source)?;
        let broker = sink.native_broker();
        let owner = broker.register_owner(provider)?;
        let mut sequence = SourceSequence::FIRST;
        let mut envelope = |event, causal| {
            let timestamp = MonoInstant {
                clock: ClockId::FIRST,
                nanos: sequence.get(),
            };
            let metadata = LiveMetadata {
                schema: LIVE_VERSION,
                source,
                source_seq: sequence,
                scope,
                matching: ScopeMatch::ObjectRevision,
                observed_at: timestamp,
                enqueued_at: timestamp,
                causal: Some(causal),
                target: Some(target),
                revision: Some(revision),
                text_revision: None,
                sensitivity: Sensitivity::Ordinary,
            };
            sequence = sequence.checked_next().ok_or(ErrorCode::Fault)?;
            LiveEnvelope::new(generation, metadata, event)
        };
        let text = "Knight f3";
        let mut region = LiveRegionEvent::new(text, Politeness::Assertive);
        region.atomic = true;
        region.region_id = Some("synthetic-blindbase-notation".into());
        let alert = AccessibilityEvent::AppNotification {
            text: text.into(),
            politeness: Politeness::Assertive,
            app: Some("BlindBase synthetic".into()),
        };
        let history = Arc::new(Mutex::new(Vec::new()));
        let mut engine = ScreenReaderEngine::new(
            okur_core::VirtualCursor::new(VirtualBuffer::from_aom(&AomNode::new(
                0,
                okur_core::Role::Document,
            ))),
            Box::new(Recording(history.clone())),
        );
        let mut causal = CausalId::FIRST;
        // Both orders, with the same content but distinct semantic transitions.
        for reversed in [false, true] {
            let events = if reversed {
                (
                    alert.clone(),
                    AccessibilityEvent::LiveRegion(region.clone()),
                )
            } else {
                (
                    AccessibilityEvent::LiveRegion(region.clone()),
                    alert.clone(),
                )
            };
            let pair = owner
                .pair_atomic_presentation(envelope(events.0, causal)?, envelope(events.1, causal)?)
                .map_err(|_| ErrorCode::Fault)?;
            assert!(matches!(
                sink.send_live(pair, &current, None),
                Admission::Accepted(_)
            ));
            let item = rx.recv_scoped().await.ok_or(ErrorCode::Fault)?;
            assert!(item.paired_region.is_some());
            assert_eq!(
                reduce_observation(
                    &mut engine,
                    &item.event,
                    item.paired_region.as_deref(),
                    true
                )
                .as_deref(),
                Some(text)
            );
            causal = causal.checked_next().ok_or(ErrorCode::Fault)?;
        }
        assert_eq!(
            history.lock().map_err(|_| ErrorCode::Fault)?.as_slice(),
            &[text, text]
        );
        // A later non-atomic unchanged region must not repeat the text:
        // both state-only region reductions were actually applied.
        let mut unchanged = region.clone();
        unchanged.atomic = false;
        assert_eq!(engine.handle_live_region_event(&unchanged), None);

        // Equal strings without explicit proven pairing remain independent.
        for _ in 0..2 {
            assert!(matches!(
                sink.send_live(envelope(alert.clone(), causal)?, &current, None),
                Admission::Accepted(_)
            ));
            let item = rx.recv_scoped().await.ok_or(ErrorCode::Fault)?;
            assert!(item.paired_region.is_none());
            assert_eq!(
                reduce_observation(&mut engine, &item.event, None, true).as_deref(),
                Some(text)
            );
            causal = causal.checked_next().ok_or(ErrorCode::Fault)?;
        }
        assert_eq!(history.lock().map_err(|_| ErrorCode::Fault)?.len(), 4);

        // Mismatched causal anchors cannot be bundled and retain both payloads.
        let wrong = causal.checked_next().ok_or(ErrorCode::Fault)?;
        let originals = owner.pair_atomic_presentation(
            envelope(alert.clone(), causal)?,
            envelope(AccessibilityEvent::LiveRegion(region.clone()), wrong)?,
        );
        assert!(originals.is_err());
        let (first, second) = *originals.err().ok_or(ErrorCode::Fault)?;
        assert_eq!(first.metadata().causal, Some(causal));
        assert_eq!(second.metadata().causal, Some(wrong));
        // An adapter can offer both independently rather than dropping either.
        for original in [first, second] {
            assert!(matches!(
                sink.send_live(original, &current, None),
                Admission::Accepted(_)
            ));
            let item = rx.recv_scoped().await.ok_or(ErrorCode::Fault)?;
            assert!(item.paired_region.is_none());
        }
        causal = wrong.checked_next().ok_or(ErrorCode::Fault)?;

        // Notification rules apply to the canonical presentation; the live
        // region cannot circumvent a user's mute rule.
        engine.set_notification_rules(
            NotificationRules {
                enabled: true,
                rules: vec![Rule {
                    name: "synthetic mute".into(),
                    kind: RuleType::Contains,
                    text: text.into(),
                    sender: None,
                    speech: SpeechAction::Mute,
                    braille: 0,
                    hidden: false,
                    shortened: String::new(),
                    sound: String::new(),
                    enabled: true,
                }],
            },
            None,
        );
        let pair = owner
            .pair_atomic_presentation(
                envelope(alert, causal)?,
                envelope(AccessibilityEvent::LiveRegion(region), causal)?,
            )
            .map_err(|_| ErrorCode::Fault)?;
        assert!(matches!(
            sink.send_live(pair, &current, None),
            Admission::Accepted(_)
        ));
        let item = rx.recv_scoped().await.ok_or(ErrorCode::Fault)?;
        assert_eq!(
            reduce_observation(
                &mut engine,
                &item.event,
                item.paired_region.as_deref(),
                true
            ),
            None
        );
        assert_eq!(history.lock().map_err(|_| ErrorCode::Fault)?.len(), 4);
        drop(item);
        assert_eq!(sink.ingress_bytes().ok_or(ErrorCode::Fault)?.0, 0);
        Ok(())
    }

    #[derive(Clone, Default)]
    struct TestHook {
        active: Arc<std::sync::atomic::AtomicBool>,
        started: Arc<std::sync::atomic::AtomicBool>,
        callback: Arc<Mutex<Option<crate::HookCallback>>>,
        fail: bool,
    }

    impl KeyboardHook for TestHook {
        fn start(&mut self, callback: crate::HookCallback) -> Result<(), RuntimeError> {
            use std::sync::atomic::Ordering;
            self.started.store(true, Ordering::SeqCst);
            if self.fail {
                return Err(RuntimeError::Hook(
                    "synthetic hook initialization failure".into(),
                ));
            }
            if let Ok(mut current) = self.callback.lock() {
                *current = Some(callback);
            }
            self.active.store(true, Ordering::SeqCst);
            Ok(())
        }

        fn stop(&mut self) -> Result<(), RuntimeError> {
            self.active
                .store(false, std::sync::atomic::Ordering::SeqCst);
            // Keep a reference to the callback to simulate an in-flight native
            // callback observing shutdown even after the hook has been removed.
            Ok(())
        }

        fn is_active(&self) -> bool {
            self.active.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    struct NoUi;
    impl UiSpawner for NoUi {
        fn spawn(&self, _: &std::path::Path) -> Option<crate::ui_host::UiProcess> {
            None
        }
    }

    fn synthetic_platform(hook: TestHook, source: Box<dyn EventSource>) -> Platform {
        Platform {
            keyboard_hook: Box::new(hook),
            event_source: source,
            synthesizers: Arc::new(crate::SilentSynthesizers),
            ui_spawner: Box::new(NoUi),
            actions: None,
            clock: None,
            sounds: None,
            start_options: None,
        }
    }

    fn synthetic_config() -> Config {
        let mut settings = Settings::default();
        settings.voice.synthesizer = okur_core::settings::Synthesizer::NoSpeech;
        Config {
            layers: SettingsLayers::with_global(&settings),
            settings,
            settings_folder: None,
            first_start: false,
            speech_log: None,
            buffer: VirtualBuffer::from_aom(&AomNode::new(0, okur_core::Role::Document)),
            is_fixture: false,
            console: false,
        }
    }

    #[test]
    fn selected_profile_settings_host_refuses_non_full_and_detached_layers() -> Result<(), String> {
        use okur_core::settings::{SpeechMode, Synthesizer};
        let root = tempfile::tempdir().map_err(|error| error.to_string())?;
        let mut config = synthetic_config();
        config.settings.voice.synthesizer = Synthesizer::Sapi5;
        config.settings_folder = Some(SettingsFolder::at(root.path()));
        config.layers = SettingsLayers::with_global(&config.settings);
        assert!(validate_selected_settings_config(&config).is_ok());
        config.settings.speech_mode = SpeechMode::Less;
        config.layers = SettingsLayers::with_global(&config.settings);
        assert!(validate_selected_settings_config(&config).is_err());
        config.settings.speech_mode = SpeechMode::Full;
        config.layers = SettingsLayers::with_global(&config.settings);
        config
            .layers
            .set_for_session(&["speech_mode"], serde_json::json!("less"));
        assert!(validate_selected_settings_config(&config).is_err());
        Ok(())
    }

    #[tokio::test]
    async fn selected_profile_settings_host_partial_attach_drains_without_input_hook(
    ) -> Result<(), String> {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        struct UntouchedHook(Arc<AtomicUsize>);
        impl KeyboardHook for UntouchedHook {
            fn start(&mut self, _: crate::HookCallback) -> Result<(), RuntimeError> {
                self.0.fetch_add(1, Ordering::Relaxed);
                Err(RuntimeError::Hook("unexpected hook".into()))
            }
            fn shared_hook_mode(&self) -> crate::hook::SharedHookMode {
                self.0.fetch_add(1, Ordering::Relaxed);
                crate::hook::SharedHookMode::Legacy
            }
            fn start_shared(
                &mut self,
                _: crate::command_admission::InputOwner,
            ) -> Result<(), RuntimeError> {
                self.0.fetch_add(1, Ordering::Relaxed);
                Err(RuntimeError::Hook("unexpected input owner".into()))
            }
            fn stop(&mut self) -> Result<(), RuntimeError> {
                self.0.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }
            fn is_active(&self) -> bool {
                self.0.fetch_add(1, Ordering::Relaxed);
                false
            }
        }
        struct PartialOwner {
            sink: Option<EventSink>,
            drained: Arc<AtomicBool>,
            passive: Arc<AtomicBool>,
        }
        impl SharedReadingOwner for PartialOwner {
            fn attach(&mut self, sink: &EventSink, _: &OutputPort) -> Result<(), RuntimeError> {
                self.passive.store(
                    sink.command_admission().is_some_and(|a| !a.typed_focus()),
                    Ordering::Release,
                );
                self.sink = Some(sink.clone());
                Err(RuntimeError::Speech(
                    "controlled partial settings attachment".into(),
                ))
            }
            fn ready_binding(&mut self) -> Result<Option<Arc<DocumentReadingBinding>>, ErrorCode> {
                Err(ErrorCode::Fault)
            }
            fn poll(&mut self, reading: Option<&mut HostReading>) -> Result<(), ErrorCode> {
                if reading.is_some() {
                    return Err(ErrorCode::Fault);
                }
                self.drained.store(
                    self.sink.as_ref().is_some_and(EventSink::is_closed),
                    Ordering::Release,
                );
                Ok(())
            }
            fn native_drained(&mut self, _: Option<&HostReading>) -> Result<bool, ErrorCode> {
                Ok(self.drained.load(Ordering::Acquire))
            }
        }
        let root = tempfile::tempdir().map_err(|e| e.to_string())?;
        let mut config = synthetic_config();
        config.settings.voice.synthesizer = okur_core::settings::Synthesizer::Sapi5;
        config.settings_folder = Some(SettingsFolder::at(root.path()));
        config.layers = SettingsLayers::with_global(&config.settings);
        let exits = Exits::new();
        let active = Arc::new(AtomicBool::new(true));
        let source = StartupExitSource {
            case: StartupCase::ExitBeforeHook,
            active: active.clone(),
            exit: exits.sender(),
        };
        let mut platform = synthetic_platform(TestHook::default(), Box::new(source));
        let touches = Arc::new(AtomicUsize::new(0));
        platform.keyboard_hook = Box::new(UntouchedHook(touches.clone()));
        let drained = Arc::new(AtomicBool::new(false));
        let passive = Arc::new(AtomicBool::new(false));
        let owner = PartialOwner {
            sink: None,
            drained: drained.clone(),
            passive: passive.clone(),
        };
        let result = tokio::time::timeout(
            Duration::from_secs(3),
            run_with_selected_settings(
                platform,
                config,
                exits,
                SessionId::FIRST,
                Route {
                    backend_revision: 1,
                    settings_revision: 1,
                },
                Box::new(owner),
            ),
        )
        .await;
        assert!(matches!(result, Ok(Err(RuntimeError::Speech(_)))));
        assert!(passive.load(Ordering::Acquire));
        assert!(drained.load(Ordering::Acquire));
        assert!(!active.load(Ordering::Acquire));
        assert_eq!(touches.load(Ordering::Relaxed), 0);
        Ok(())
    }

    struct LocalPlacementHook {
        fail_after_start: bool,
        active: Arc<std::sync::atomic::AtomicBool>,
        owner: Mutex<Option<crate::command_admission::InputOwner>>,
    }

    impl KeyboardHook for LocalPlacementHook {
        fn start(&mut self, _: crate::HookCallback) -> Result<(), RuntimeError> {
            Err(RuntimeError::Hook(
                "legacy route forbidden in local qualification".into(),
            ))
        }

        fn shared_hook_mode(&self) -> crate::hook::SharedHookMode {
            crate::hook::SharedHookMode::TypedFocus
        }

        fn start_shared(
            &mut self,
            owner: crate::command_admission::InputOwner,
        ) -> Result<(), RuntimeError> {
            *self
                .owner
                .get_mut()
                .map_err(|_| RuntimeError::Hook("local fixture owner".into()))? = Some(owner);
            self.active
                .store(true, std::sync::atomic::Ordering::Release);
            if self.fail_after_start {
                return Err(RuntimeError::Hook("controlled partial hook startup".into()));
            }
            Ok(())
        }

        fn stop(&mut self) -> Result<(), RuntimeError> {
            self.active
                .store(false, std::sync::atomic::Ordering::Release);
            drop(
                self.owner
                    .get_mut()
                    .map_err(|_| RuntimeError::Hook("local fixture owner".into()))?
                    .take(),
            );
            Ok(())
        }

        fn is_active(&self) -> bool {
            self.active.load(std::sync::atomic::Ordering::Acquire)
        }
    }

    /// Cell borrows deliberately make this owner non-Send and non-static.
    /// It exercises the actual runtime entry, not a separate local executor.
    struct LocalPlacementOwner<'a> {
        thread: std::thread::ThreadId,
        polls: &'a std::cell::Cell<usize>,
        drained: &'a std::cell::Cell<bool>,
        allow_drain: bool,
        startup_source_active: Option<Arc<std::sync::atomic::AtomicBool>>,
        hook_active: Arc<std::sync::atomic::AtomicBool>,
        exit: ExitSender,
        sink: Option<EventSink>,
    }

    impl SharedReadingOwner for LocalPlacementOwner<'_> {
        fn attach(&mut self, sink: &EventSink, _: &OutputPort) -> Result<(), RuntimeError> {
            assert_eq!(std::thread::current().id(), self.thread);
            assert!(!self.hook_active.load(std::sync::atomic::Ordering::Acquire));
            self.sink = Some(sink.clone());
            Ok(())
        }

        fn ready_binding(&mut self) -> Result<Option<Arc<DocumentReadingBinding>>, ErrorCode> {
            assert_eq!(std::thread::current().id(), self.thread);
            Ok(None)
        }

        fn poll(&mut self, reading: Option<&mut HostReading>) -> Result<(), ErrorCode> {
            assert_eq!(std::thread::current().id(), self.thread);
            assert!(reading.is_none());
            self.polls.set(self.polls.get() + 1);
            if !self.sink.as_ref().ok_or(ErrorCode::Fault)?.is_closed() {
                assert!(self.hook_active.load(std::sync::atomic::Ordering::Acquire));
                self.exit.send(ExitReason::EmergencyStop);
            }
            Ok(())
        }

        fn native_drained(&mut self, reading: Option<&HostReading>) -> Result<bool, ErrorCode> {
            assert_eq!(std::thread::current().id(), self.thread);
            assert!(reading.is_none());
            assert!(!self.hook_active.load(std::sync::atomic::Ordering::Acquire));
            assert!(self.sink.as_ref().ok_or(ErrorCode::Fault)?.is_closed());
            if let Some(active) = &self.startup_source_active {
                assert!(active.load(std::sync::atomic::Ordering::Acquire));
            }
            self.drained.set(self.allow_drain);
            Ok(self.allow_drain)
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn actual_host_local_entry_retains_borrowed_owner_and_drains_on_calling_thread() {
        exercise_local_owner_drain(true, okur_core::settings::Synthesizer::NoSpeech).await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn actual_host_local_entry_does_not_report_success_without_native_drain() {
        exercise_local_owner_drain(false, okur_core::settings::Synthesizer::NoSpeech).await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn shared_compatibility_actual_host_with_sapi_profile_drains() {
        exercise_local_owner_drain(true, okur_core::settings::Synthesizer::Sapi5).await;
    }

    async fn exercise_local_owner_drain(allow_drain: bool, kind: okur_core::settings::Synthesizer) {
        let polls = std::cell::Cell::new(0);
        let drained = std::cell::Cell::new(false);
        let active = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let exits = Exits::new();
        let source = crate::MockEventSource::new();
        let mut platform = synthetic_platform(TestHook::default(), Box::new(source.clone()));
        platform.keyboard_hook = Box::new(LocalPlacementHook {
            fail_after_start: false,
            active: active.clone(),
            owner: Mutex::new(None),
        });
        let owner = LocalPlacementOwner {
            thread: std::thread::current().id(),
            polls: &polls,
            drained: &drained,
            allow_drain,
            startup_source_active: None,
            hook_active: active.clone(),
            exit: exits.sender(),
            sink: None,
        };
        let mut config = synthetic_config();
        config.settings.voice.synthesizer = kind;
        config.layers = SettingsLayers::with_global(&config.settings);
        let result = tokio::time::timeout(
            Duration::from_secs(3),
            run_with_shared_reading_on_current_thread(
                platform,
                config,
                exits,
                SessionId::FIRST,
                Route {
                    backend_revision: 1,
                    settings_revision: 1,
                },
                Box::new(owner),
            ),
        )
        .await;
        let expected = if allow_drain {
            ExitReason::EmergencyStop
        } else {
            ExitReason::RuntimeFault
        };
        assert!(
            matches!(result, Ok(Ok(reason)) if reason == expected),
            "{result:?}"
        );
        assert!(polls.get() >= 2);
        assert_eq!(drained.get(), allow_drain);
        assert!(!active.load(std::sync::atomic::Ordering::Acquire));
        assert!(!source.is_active());
    }

    #[derive(Clone, Copy)]
    enum StartupCase {
        ExitBeforeHook,
        PartialSourceFailure,
        PartialHookFailure,
    }

    struct StartupExitSource {
        case: StartupCase,
        active: Arc<std::sync::atomic::AtomicBool>,
        exit: ExitSender,
    }

    impl EventSource for StartupExitSource {
        fn start(&mut self, _: EventSink) -> Result<(), RuntimeError> {
            self.active
                .store(true, std::sync::atomic::Ordering::Release);
            match self.case {
                StartupCase::ExitBeforeHook => {
                    self.exit.send(ExitReason::Interrupted);
                }
                StartupCase::PartialSourceFailure => {
                    return Err(RuntimeError::EventSource(
                        "controlled partial source startup".into(),
                    ));
                }
                StartupCase::PartialHookFailure => {}
            }
            Ok(())
        }

        fn stop(&mut self) -> Result<(), RuntimeError> {
            self.active
                .store(false, std::sync::atomic::Ordering::Release);
            Ok(())
        }

        fn is_active(&self) -> bool {
            self.active.load(std::sync::atomic::Ordering::Acquire)
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn actual_host_startup_exit_requires_original_native_drain_before_source_stop() {
        for case in [
            StartupCase::ExitBeforeHook,
            StartupCase::PartialSourceFailure,
            StartupCase::PartialHookFailure,
        ] {
            for allow_drain in [true, false] {
                let polls = std::cell::Cell::new(0);
                let drained = std::cell::Cell::new(false);
                let hook_active = Arc::new(std::sync::atomic::AtomicBool::new(false));
                let source_active = Arc::new(std::sync::atomic::AtomicBool::new(false));
                let exits = Exits::new();
                let source = StartupExitSource {
                    case,
                    active: source_active.clone(),
                    exit: exits.sender(),
                };
                let mut platform = synthetic_platform(TestHook::default(), Box::new(source));
                platform.keyboard_hook = Box::new(LocalPlacementHook {
                    fail_after_start: matches!(case, StartupCase::PartialHookFailure),
                    active: hook_active.clone(),
                    owner: Mutex::new(None),
                });
                let owner = LocalPlacementOwner {
                    thread: std::thread::current().id(),
                    polls: &polls,
                    drained: &drained,
                    allow_drain,
                    startup_source_active: Some(source_active.clone()),
                    hook_active: hook_active.clone(),
                    exit: exits.sender(),
                    sink: None,
                };
                let result = tokio::time::timeout(
                    Duration::from_secs(3),
                    run_with_shared_reading_on_current_thread(
                        platform,
                        synthetic_config(),
                        exits,
                        SessionId::FIRST,
                        Route {
                            backend_revision: 1,
                            settings_revision: 1,
                        },
                        Box::new(owner),
                    ),
                )
                .await;
                match case {
                    StartupCase::ExitBeforeHook => {
                        let expected = if allow_drain {
                            ExitReason::Interrupted
                        } else {
                            ExitReason::RuntimeFault
                        };
                        assert!(
                            matches!(result, Ok(Ok(reason)) if reason == expected),
                            "{result:?}"
                        );
                    }
                    StartupCase::PartialSourceFailure => {
                        assert!(
                            matches!(result, Ok(Err(RuntimeError::EventSource(_)))),
                            "{result:?}"
                        );
                    }
                    StartupCase::PartialHookFailure => {
                        assert!(
                            matches!(result, Ok(Err(RuntimeError::Hook(_)))),
                            "{result:?}"
                        );
                    }
                }
                assert!(polls.get() > 0);
                assert_eq!(drained.get(), allow_drain);
                assert!(!hook_active.load(std::sync::atomic::Ordering::Acquire));
                assert!(!source_active.load(std::sync::atomic::Ordering::Acquire));
            }
        }
    }

    #[tokio::test]
    async fn listener_termination_disables_keyboard_and_exits() {
        let hook = TestHook::default();
        let mut source = crate::MockEventSource::new();
        let platform = synthetic_platform(hook.clone(), Box::new(source.clone()));
        let inject = async {
            let ready = tokio::time::timeout(Duration::from_secs(2), async {
                while !hook.is_active() {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            })
            .await;
            assert!(ready.is_ok());
            assert!(source.stop().is_ok());
        };
        let (result, ()) = tokio::join!(
            tokio::time::timeout(
                Duration::from_secs(4),
                run(platform, synthetic_config(), Exits::new())
            ),
            inject
        );
        assert!(
            matches!(result, Ok(Ok(ExitReason::RuntimeFault))),
            "{result:?}"
        );
        assert!(!hook.is_active());
        let mut callback = hook.callback.lock().ok();
        let event = okur_core::input::KeyEvent::new(
            okur_core::input::Key::Insert,
            okur_core::input::Modifiers::none(),
            true,
        );
        assert_eq!(
            callback
                .as_mut()
                .and_then(|current| current.as_mut())
                .map(|callback| callback(event)),
            Some(KeyAction::PassThrough)
        );
    }

    #[tokio::test]
    async fn hook_initialization_failure_stops_the_started_listener() {
        let hook = TestHook {
            fail: true,
            ..TestHook::default()
        };
        let source = crate::MockEventSource::new();
        let platform = synthetic_platform(hook.clone(), Box::new(source.clone()));
        let result = tokio::time::timeout(
            Duration::from_secs(3),
            run(platform, synthetic_config(), Exits::new()),
        )
        .await;
        assert!(matches!(result, Ok(Err(RuntimeError::Hook(_)))));
        assert!(!source.is_active());
        assert!(!hook.is_active());
    }

    struct FloodSource;
    impl EventSource for FloodSource {
        fn start(&mut self, sink: EventSink) -> Result<(), RuntimeError> {
            for _ in 0..10_000 {
                let _ = sink.send(AccessibilityEvent::Focus(
                    okur_core::event::FocusEvent::new(okur_core::Role::Edit),
                ));
            }
            Ok(())
        }
        fn stop(&mut self) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn is_active(&self) -> bool {
            true
        }
    }

    #[tokio::test]
    async fn startup_event_overflow_never_installs_a_keyboard_hook() {
        let hook = TestHook::default();
        let platform = synthetic_platform(hook.clone(), Box::new(FloodSource));
        let result = tokio::time::timeout(
            Duration::from_secs(3),
            run(platform, synthetic_config(), Exits::new()),
        )
        .await;
        assert!(matches!(result, Ok(Err(RuntimeError::EventSource(_)))));
        assert!(!hook.started.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn page_build_budget_includes_completed_but_unconsumed_results() {
        let budget = Arc::new(tokio::sync::Semaphore::new(MAX_PAGE_BUILDS));
        let held: Vec<_> = (0..MAX_PAGE_BUILDS)
            .filter_map(|_| build_permit(&budget))
            .collect();
        assert_eq!(held.len(), MAX_PAGE_BUILDS);
        assert!(build_permit(&budget).is_none());
        drop(held);
        assert!(build_permit(&budget).is_some());
    }

    #[tokio::test]
    async fn repeated_shutdown_requests_preserve_the_first_reason() {
        let mut exits = Exits::new();
        let sender = exits.sender();
        sender.send(ExitReason::ControlPipe);
        for _ in 0..10_000 {
            sender.send(ExitReason::Command);
        }
        assert_eq!(exits.received.recv().await, Some(ExitReason::ControlPipe));
        assert!(exits.received.try_recv().is_err());
    }

    /// The engine left poisoned by a panic while it was held: the next key and the next event
    /// still take it, as they find it (performance review 2026-10-23, T8).
    #[test]
    fn the_engine_is_taken_after_a_panic_while_it_was_held() {
        let engine = Arc::new(Mutex::new(7_u32));
        let holder = Arc::clone(&engine);
        let _ = std::thread::spawn(move || {
            let _held = holder.lock();
            std::panic::resume_unwind(Box::new("a bug while the engine was held"));
        })
        .join();
        assert!(engine.is_poisoned());
        assert_eq!(take_for_key(&engine, Instant::now()).map(|e| *e), Some(7));
        assert_eq!(*lock_engine(&engine), 7);
        assert!(!engine.is_poisoned());
    }

    /// Okur's exit takes the engine when it is free, and goes without it when a handler holds
    /// it past the wait.
    #[test]
    fn the_exit_does_not_wait_for_a_held_engine_for_good() {
        let engine = Arc::new(Mutex::new(7_u32));
        assert_eq!(
            take_within(&engine, Duration::from_millis(50)).map(|e| *e),
            Some(7)
        );
        let held = engine.lock();
        let started = Instant::now();
        let other = Arc::clone(&engine);
        let taken =
            std::thread::spawn(move || take_within(&other, Duration::from_millis(50)).is_some())
                .join();
        assert_eq!(taken.ok(), Some(false));
        assert!(started.elapsed() < Duration::from_secs(2));
        drop(held);
    }

    #[test]
    fn a_panic_in_handling_faults_the_session_and_prevents_further_work() {
        let faults = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let observed = faults.clone();
        let (sink, _rx) = EventSink::bounded(4, move || {
            observed.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        });
        assert_eq!(guard_live(&sink, "fixture", || 3), Some(3));
        let handled = guard_live(&sink, "fixture", || -> u32 {
            std::panic::resume_unwind(Box::new("synthetic handler failure"))
        });
        assert_eq!(handled, None);
        assert!(sink.is_closed());
        assert_eq!(guard_live(&sink, "fixture", || 4), None);
        assert_eq!(faults.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn stale_page_build_results_are_not_published() {
        let (sink, _rx) = EventSink::bounded(4, || {});
        let epoch = sink.document_epoch();
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        let old = epoch.current();
        let current = epoch.advance();
        publish_build(&sink, Some(old), &tx, 1);
        assert!(rx.try_recv().is_err());
        publish_build(&sink, Some(current), &tx, 2);
        assert_eq!(rx.try_recv().ok(), Some(2));
        assert!(!sink.is_closed());
    }

    #[tokio::test]
    async fn a_full_build_result_queue_faults() {
        let (sink, _rx) = EventSink::bounded(4, || {});
        let (tx, _results) = tokio::sync::mpsc::channel(1);
        publish_build(&sink, None, &tx, 1);
        publish_build(&sink, None, &tx, 2);
        assert!(sink.is_closed());
    }

    /// A key takes the engine quickly while the event loop takes it again and again, as it does
    /// for a stream of events, each held 1 ms: the loop gives way to a waiting key.
    #[test]
    fn a_key_gets_the_engine_between_a_stream_of_events() {
        let engine = Arc::new(Mutex::new(0_u32));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let events = {
            let (engine, stop) = (Arc::clone(&engine), Arc::clone(&stop));
            std::thread::spawn(move || {
                while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                    give_way_to_keys();
                    if let Ok(mut count) = engine.lock() {
                        *count += 1;
                        std::thread::sleep(Duration::from_millis(1));
                    }
                }
            })
        };
        std::thread::sleep(Duration::from_millis(20));
        let mut longest = Duration::ZERO;
        for _ in 0..20 {
            let arrived = Instant::now();
            let taken = take_for_key(&engine, arrived).is_some();
            assert!(taken, "the key went to the application");
            longest = longest.max(arrived.elapsed());
            std::thread::sleep(Duration::from_millis(5));
        }
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = events.join();
        assert!(longest < Duration::from_millis(100), "{longest:?}");
    }

    /// A key the busy engine could not take: the Okur key and its chords stay Okur's, with the
    /// keys that act as it in each layout; other keys go to the application.
    #[test]
    fn a_busy_engine_keeps_the_okur_keys_from_the_application() {
        use okur_core::input::{Key, KeyEvent, Modifiers};
        use okur_core::settings::{KeyboardLayout, KeyboardSettings, OkurKey};
        let key = |key: Key, modifiers: Modifiers| KeyEvent {
            key,
            modifiers,
            is_down: true,
            is_repeat: false,
            text: None,
            time_ms: 0,
            caps_lock_on: None,
            native: 0,
        };
        let insert = Modifiers {
            insert: true,
            ..Modifiers::none()
        };
        let caps = Modifiers {
            caps_lock: true,
            ..Modifiers::none()
        };
        let desktop = okur_keys(&KeyboardSettings::default());
        assert_eq!(desktop, OKUR_INSERT);
        let consumed = |event: &KeyEvent, okur| busy_key_action(event, okur) == KeyAction::Consume;
        assert!(consumed(&key(Key::Insert, Modifiers::none()), desktop));
        assert!(consumed(&key(Key::Alpha('t'), insert), desktop));
        assert!(consumed(&key(Key::DownArrow, insert), desktop));
        assert!(!consumed(&key(Key::Alpha('t'), Modifiers::none()), desktop));
        assert!(!consumed(&key(Key::CapsLock, Modifiers::none()), desktop));
        assert!(!consumed(&key(Key::Alpha('t'), caps), desktop));
        // The laptop layout: CapsLock is the Okur key, Insert still one.
        let laptop = okur_keys(&KeyboardSettings {
            layout: KeyboardLayout::Laptop,
            okur_key: OkurKey::CapsLock,
        });
        assert!(consumed(&key(Key::Alpha('t'), caps), laptop));
        assert!(consumed(&key(Key::CapsLock, Modifiers::none()), laptop));
        assert!(consumed(&key(Key::Alpha('t'), insert), laptop));
    }
}

/// Existing-reducer reading attachment and continuation; explicit owner
/// integration only. Does not enable live command interception.
pub mod committed_reading;

/// Explicit modeled input for native executable qualification, never an OS hook.
pub mod reading_qualification;
