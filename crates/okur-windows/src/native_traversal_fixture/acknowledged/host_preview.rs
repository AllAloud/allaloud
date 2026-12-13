//! Explicit executable composition. The browser worker owns all COM calls;
//! the existing host reducer owns reading and the W2 port owns selection.
//! Modeled input and an owned immutable page are qualification only.
use super::*;

// Explicit settings-only host wiring, not an activated product route.
mod preview_handoff;
mod private_ui;
pub(crate) mod settings_host;
use crate::tts::sapi5::tagged::selected_owner::{
    NativeSelectedRoute, OriginalReadingManager, WindowsProfileOwner,
};
use crate::tts::sapi5::tagged::{StreamObservation, TaggedSapiFactory, BACKING_BYTES};
use okur_core::semantic_contract::*;
use okur_core::{
    settings::{Settings, Synthesizer},
    settings_layers::SettingsLayers,
    AomNode, Role, VirtualBuffer,
};
use okur_runtime::command_admission::{
    Composition, Eligibility, InputDecision, InputOrigin, InputOwner, KeySide, NativeAuthority,
    NativeInput, NativeWitness, OutputAvailability, PhysicalKey, ReaderMode, SystemGesture,
};
use okur_runtime::events::{
    document_publication::{DocumentReadingBinding, DocumentReadingOrigin},
    LiveEnvelope,
};
use okur_runtime::hook::SharedHookMode;
use okur_runtime::host::{
    committed_reading::{HostReading, ReadingService},
    ExitReason, ExitSender, SharedReadingOwner,
};
use okur_runtime::speech::{output_port::*, TtsManager};
use preview_handoff::ModalHandoff;
use std::{
    sync::{
        atomic::AtomicUsize,
        mpsc::{sync_channel, Receiver, SyncSender},
        Mutex,
    },
    task::{Wake, Waker},
    thread::{self, JoinHandle, Thread},
    time::Duration,
};

const ROUTE: Route = Route {
    backend_revision: 1,
    settings_revision: 1,
};
const PAUSE: Duration = Duration::from_millis(2);
const BODY: &str =
    "<p>Alpha e&#x301; document</p><p>Beta native &#x1f600; text</p><p>Gamma final paragraph</p>";

fn rejected(e: DocumentAdmissionError) -> ErrorCode {
    if e == DocumentAdmissionError::WouldBlock {
        ErrorCode::Busy
    } else {
        ErrorCode::Stale
    }
}
// Distinct, one-shot modeled preparations in this private fixture only.
// The ordinary native input owner must establish its own witness.
fn witness(settings_phase: bool) -> NativeWitness {
    NativeWitness {
        input_epoch: if settings_phase { 2 } else { 1 },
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

struct State {
    preview: Option<ModalHandoff>,
    slot: Mutex<Option<Session>>,
    attached: Mutex<Option<(EventSink, OutputPort)>>,
    exit: ExitSender,
    armed: AtomicBool,
    paired: AtomicBool,
    ended: AtomicBool,
    interrupt_after_start: bool,
    interrupt_requested: AtomicBool,
    stop: AtomicBool,
    failed: AtomicBool,
    acquisitions: AtomicUsize,
    native_completed: AtomicUsize,
    native_cancelled: AtomicUsize,
    active_stop_observed: AtomicUsize,
    anchors_completed: AtomicUsize,
    command_completed: AtomicUsize,
    cleaned: AtomicBool,
    // Published once, only after original native document and output
    // ownership have been released. Not an actual worker/cleanup receipt.
    post_drain_cleanup: AtomicBool,
}
impl State {
    fn fail(&self) {
        self.failed.store(true, Ordering::Release);
        self.exit.send(ExitReason::RuntimeFault);
    }
}
// The host may close its sink between the loop's initial retirement
// check and the native context observation. A deliberate retirement
// must not be reported as a fresh context fault or grant new authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ContextDisposition {
    Current,
    Retiring,
    Lost,
}
fn original_context_disposition(
    current: bool,
    interrupt_requested: bool,
    sink_closed: bool,
) -> ContextDisposition {
    if interrupt_requested || sink_closed {
        ContextDisposition::Retiring
    } else if current {
        ContextDisposition::Current
    } else {
        ContextDisposition::Lost
    }
}

enum ReadingManager {
    Fixture(TtsManager),
    Selected(OriginalReadingManager),
}
impl std::ops::Deref for ReadingManager {
    type Target = TtsManager;

    fn deref(&self) -> &Self::Target {
        match self {
            Self::Fixture(manager) => manager,
            Self::Selected(manager) => manager.manager(),
        }
    }
}

impl std::ops::DerefMut for ReadingManager {
    fn deref_mut(&mut self) -> &mut Self::Target {
        match self {
            Self::Fixture(manager) => manager,
            Self::Selected(manager) => manager.manager_mut(),
        }
    }
}

struct Session {
    publication: HostPublication,
    binding: Arc<DocumentReadingBinding>,
    manager: ReadingManager,
    port: OutputPort,
    demand: Option<ClosedRefetchRequest>,
    fetching: bool,
    prepared: Option<PreparedDispatch>,
    dispatch: Option<NativeDispatch>,
    backing: Option<NativeBackingReservation>,
    observed: Option<StreamObservation>,
    progress: Option<(NativeProgressReceipt, bool)>,
    mark_due: bool,
    terminal: Option<ReleasedNativeDispatch>,
    terminal_completed: bool,
    anchor_pending: Option<OutputTag>,
    last_anchor: Option<(u64, u64)>,
    cancel_sent: bool,
}
impl Session {
    fn output_tag(&self) -> Option<OutputTag> {
        self.dispatch
            .as_ref()
            .map(NativeDispatch::tag)
            .or_else(|| self.prepared.as_ref().map(PreparedDispatch::tag))
            .or_else(|| self.terminal.as_ref().map(ReleasedNativeDispatch::tag))
    }
    fn drained(&self) -> bool {
        self.output_tag().is_none()
            && self.backing.is_none()
            && self.progress.is_none()
            && self.observed.is_none()
            && !self.mark_due
            && self.anchor_pending.is_none()
    }
    fn host_step(
        &mut self,
        reading: Option<&mut HostReading>,
        state: &State,
    ) -> Result<(), ErrorCode> {
        let mut reading = reading;
        let tx = &self.publication.transaction;
        if let Some((receipt, mark)) = self.progress.as_mut() {
            let disposition = if *mark
                && reading
                    .as_ref()
                    .is_some_and(|r| r.pending_tag() == Some(receipt.tag()))
            {
                reading
                    .as_deref_mut()
                    .ok_or(ErrorCode::Fault)?
                    .acknowledge_mark(tx, receipt)?
            } else {
                receipt.acknowledge(&self.port)?
            };
            if disposition == CallbackDisposition::InvalidOrder {
                return Err(ErrorCode::Fault);
            }
            // This variant requests real cooperative host shutdown
            // only after the exact original native START was reduced,
            // before granting another semantic mark or consuming END.
            let interrupt = state.interrupt_after_start
                && !*mark
                && disposition == CallbackDisposition::Current
                && reading
                    .as_ref()
                    .is_some_and(|r| r.pending_tag() == Some(receipt.tag()))
                && self.backing.is_some()
                && !state.interrupt_requested.swap(true, Ordering::AcqRel);
            self.progress = None;
            if interrupt {
                self.mark_due = false;
                state.exit.send(ExitReason::Interrupted);
                return Ok(());
            }
        }
        if let Some(receipt) = self.terminal.as_mut() {
            let tag = receipt.tag();
            let for_reading = reading
                .as_ref()
                .is_some_and(|r| r.pending_tag() == Some(tag));
            let disposition = if for_reading {
                reading
                    .as_deref_mut()
                    .ok_or(ErrorCode::Fault)?
                    .acknowledge_terminal(tx, receipt)?
            } else {
                receipt.acknowledge(&self.port)?
            };
            if disposition == CallbackDisposition::InvalidOrder {
                return Err(ErrorCode::Fault);
            }
            self.terminal = None;
            if for_reading && self.terminal_completed && disposition == CallbackDisposition::Current
            {
                self.anchor_pending = Some(tag);
            }
            self.terminal_completed = false;
        }
        let Some(r) = reading else {
            return Ok(());
        };
        let doc = &mut self.publication.handoff;
        if let Some(tag) = self.anchor_pending {
            if r.retired() || state.failed.load(Ordering::Acquire) {
                // A retired or failed reading cannot publish a new coordinate.
                self.anchor_pending = None;
            } else {
                let parts = doc.host_parts(tx).map_err(rejected)?;
                parts.check_original().map_err(rejected)?;
                let anchor = r
                    .completed_window_anchor(tx, tag)?
                    .ok_or(ErrorCode::Fault)?;
                if anchor.key != self.publication.key
                    || self.last_anchor.is_some_and(|(line, utf8)| {
                        anchor.global_line <= line || anchor.global_utf8 <= utf8
                    })
                    || anchor.original.occurrence < anchor.range.logical_start
                    || anchor.original.occurrence >= anchor.range.logical_end
                {
                    return Err(ErrorCode::Fault);
                }
                parts.check_original().map_err(rejected)?;
                self.last_anchor = Some((anchor.global_line, anchor.global_utf8));
                self.anchor_pending = None;
                state.anchors_completed.fetch_add(1, Ordering::AcqRel);
                eprintln!(
                    "native terminal anchor: line={} utf8={}",
                    anchor.global_line, anchor.global_utf8
                );
            }
        }
        if r.retired() {
            if self.fetching {
                match doc.withdraw_pending_refetch(tx) {
                    Ok(()) => {}
                    Err(DocumentAdmissionError::WouldBlock) => return Err(ErrorCode::Busy),
                    Err(_) => doc.retire_pending_refetch(),
                }
            }
            self.fetching = false;
            self.demand = None;
            doc.withdraw_host_reading(tx, r);
            r.reconcile_withdrawn_output()?;
            return Ok(());
        }
        if state.failed.load(Ordering::Acquire)
            || state.interrupt_requested.load(Ordering::Acquire)
            || self.fetching
        {
            return Ok(());
        }
        if let Some(request) = self.demand {
            {
                let parts = doc.host_parts(tx).map_err(rejected)?;
                parts.check_original().map_err(rejected)?;
                r.validate_native_demand(tx, parts.directory, request)?;
                parts
                    .directory
                    .validate_unclaimed_closed_refetch(tx, request)
                    .map_err(rejected)?;
            }
            doc.start_refetch(tx, request).map_err(rejected)?;
            self.fetching = true;
            return Ok(());
        }
        let parts = doc.host_parts(tx).map_err(rejected)?;
        parts.check_original().map_err(rejected)?;
        let result = r.service(
            tx,
            parts.directory,
            &self.manager,
            ROUTE,
            512,
            Some(parts.end),
        )?;
        parts.check_original().map_err(rejected)?;
        match result {
            ReadingService::Demand(request) => self.demand = Some(request),
            ReadingService::End => {
                state.ended.store(true, Ordering::Release);
            }
            ReadingService::Unknown { .. } => return Err(ErrorCode::Fault),
            _ => {}
        }
        Ok(())
    }
    fn native_output(
        &mut self,
        factory: &TaggedSapiFactory,
        state: &State,
        retiring: bool,
    ) -> Result<(), ErrorCode> {
        if self.progress.is_some() || self.terminal.is_some() || self.anchor_pending.is_some() {
            return Ok(());
        }
        if self.dispatch.is_none() {
            if retiring {
                // Prepared owns no native payload. W2 reaps the exact token.
                self.prepared = None;
                return Ok(());
            }
            if self.prepared.is_none() {
                self.prepared = self.port.take_dispatch()?;
            }
            if let Some(prepared) = &self.prepared {
                match self.port.begin_native_call(prepared) {
                    Ok(dispatch) => {
                        self.dispatch = Some(dispatch);
                        self.prepared = None;
                    }
                    Err(ErrorCode::CancelledBeforeDispatch) => {
                        self.prepared = None;
                        return Ok(());
                    }
                    Err(e) => return Err(e),
                }
            }
            return Ok(());
        }
        let dispatch = self.dispatch.as_mut().ok_or(ErrorCode::Fault)?;
        let cancelled = self.port.control().cancellation_requested(dispatch.tag());
        if !dispatch.manager_invocation_committed() {
            if retiring && !cancelled {
                // Wait for the existing C1/W2 retirement fence.
                return Ok(());
            }
            if cancelled {
                if let Some(backing) = self.backing.as_mut() {
                    backing.release_after_drain(backing.identity())?;
                    self.backing = None;
                }
                let d = self.dispatch.take().ok_or(ErrorCode::Fault)?;
                self.terminal = Some(d.release(NativeTerminal::Cancelled));
                return Ok(());
            }
            if self.backing.is_none() {
                self.backing = Some(self.manager.reserve_fenced_native_backing(
                    &self.port,
                    ROUTE,
                    dispatch,
                    BACKING_BYTES,
                )?);
            }
            match self
                .manager
                .invoke_fenced_speech(&self.port, ROUTE, dispatch)
            {
                Ok(()) | Err(ErrorCode::CancelledBeforeDispatch) => return Ok(()),
                Err(e) => {
                    eprintln!(
                        "original W2 tagged invocation failed: {e:?}; native_attempt_committed={}",
                        dispatch.manager_invocation_committed()
                    );
                    return Err(e);
                }
            }
        }
        if cancelled && !self.cancel_sent && self.observed.is_none() {
            self.manager
                .cancel_fenced_speech(&self.port, ROUTE, dispatch)?;
            self.cancel_sent = true;
        }
        if self.mark_due {
            if cancelled || retiring || state.interrupt_requested.load(Ordering::Acquire) {
                self.mark_due = false;
                return Ok(());
            }
            if let Some(mark) = dispatch.logical_start_mark(dispatch.tag().id()) {
                self.progress = Some((dispatch.retain_progress(NativeProgress::Mark(mark))?, true));
            }
            self.mark_due = false;
            return Ok(());
        }
        if self.observed.is_none() {
            self.observed = factory.observe().map_err(|error| {
                eprintln!("original SAPI observation failed; no native drain inferred: {error}");
                ErrorCode::Fault
            })?;
        }
        let Some(observation) = self.observed else {
            return Ok(());
        };
        let backing = self.backing.as_mut().ok_or(ErrorCode::Fault)?;
        match observation {
            StreamObservation::Started(identity) => {
                if identity != backing.identity() {
                    return Err(ErrorCode::Fault);
                }
                self.progress = Some((dispatch.retain_progress(NativeProgress::Started)?, false));
                self.mark_due = true;
            }
            StreamObservation::Drained {
                identity,
                outcome,
                active_stop_observed,
            } => {
                if identity != backing.identity() {
                    return Err(ErrorCode::Fault);
                }
                backing.release_after_drain(identity)?;
                self.backing = None;
                let d = self.dispatch.take().ok_or(ErrorCode::Fault)?;
                self.terminal = Some(d.release(outcome));
                self.terminal_completed = outcome == NativeTerminal::Completed;
                self.cancel_sent = false;
                if outcome == NativeTerminal::Completed {
                    state.native_completed.fetch_add(1, Ordering::AcqRel);
                } else if outcome == NativeTerminal::Cancelled {
                    state.native_cancelled.fetch_add(1, Ordering::AcqRel);
                    if active_stop_observed {
                        state.active_stop_observed.fetch_add(1, Ordering::AcqRel);
                    }
                }
            }
        }
        self.observed = None;
        Ok(())
    }
}

struct SharedOwner(Arc<State>);
impl SharedReadingOwner for SharedOwner {
    fn attach(&mut self, sink: &EventSink, port: &OutputPort) -> Result<(), RuntimeError> {
        let mut attached = self
            .0
            .attached
            .lock()
            .map_err(|_| RuntimeError::EventSource("attachment poisoned".into()))?;
        if attached.is_some() {
            return Err(RuntimeError::EventSource("duplicate attachment".into()));
        }
        if let Some(preview) = self.0.preview.as_ref() {
            preview.attach(port)?;
        }
        *attached = Some((sink.clone(), port.clone()));
        Ok(())
    }
    fn supports_preview_settings(&self) -> bool {
        self.0.preview.is_some()
    }
    fn selected_profile_control(
        &mut self,
    ) -> Option<Box<dyn okur_core::settings::selected_profile::SelectedProfileControl>> {
        self.0.preview.as_ref()?.control()
    }
    fn preview_settings_ready(&mut self) -> Result<bool, ErrorCode> {
        if self.0.failed.load(Ordering::Acquire) || self.0.stop.load(Ordering::Acquire) {
            return Err(ErrorCode::Stale);
        }
        self.0
            .preview
            .as_ref()
            .ok_or(ErrorCode::Unsupported)?
            .request()
    }
    fn ready_binding(&mut self) -> Result<Option<Arc<DocumentReadingBinding>>, ErrorCode> {
        if self.0.preview.as_ref().is_some_and(ModalHandoff::requested) {
            return Ok(None);
        }
        let slot = self.0.slot.try_lock().map_err(|_| ErrorCode::Busy)?;
        let session = slot.as_ref().ok_or(ErrorCode::Busy)?;
        if session.publication.transaction.terminal().is_some() {
            return Ok(None);
        }
        Ok(Some(session.binding.clone()))
    }
    fn poll(&mut self, reading: Option<&mut HostReading>) -> Result<(), ErrorCode> {
        if self.0.preview.as_ref().is_some_and(ModalHandoff::requested) {
            return if reading.is_none() && !self.0.failed.load(Ordering::Acquire) {
                Ok(())
            } else {
                Err(ErrorCode::Fault)
            };
        }
        let mut slot = self.0.slot.try_lock().map_err(|_| ErrorCode::Busy)?;
        slot.as_mut()
            .ok_or(ErrorCode::Busy)?
            .host_step(reading, &self.0)
    }
    fn native_drained(&mut self, reading: Option<&HostReading>) -> Result<bool, ErrorCode> {
        if let Some(preview) = self.0.preview.as_ref().filter(|p| p.requested()) {
            return if reading.is_none() {
                Ok(preview.drained.load(Ordering::Acquire))
            } else {
                Err(ErrorCode::Fault)
            };
        }
        let slot = self.0.slot.try_lock().map_err(|_| ErrorCode::Busy)?;
        let s = slot.as_ref().ok_or(ErrorCode::Busy)?;
        if s.fetching || s.demand.is_some() || s.anchor_pending.is_some() {
            return Ok(false);
        }
        // Only one native operation owner exists in this executable.
        // An empty host tag is NOT evidence that prepared/native backing
        // and retained callbacks have drained, even after retirement.
        Ok(s.drained())
    }
}

struct SelectedSpeech {
    factory: Arc<TaggedSapiFactory>,
    manager: ReadingManager,
}

fn native_loop(
    case: &OwnedStructureOrigin<'_>,
    publication: HostPublication,
    sink: &EventSink,
    port: OutputPort,
    state: &Arc<State>,
    ready: &SyncSender<Result<(), String>>,
    speech: SelectedSpeech,
) -> Result<Option<OriginalReadingManager>, String> {
    let admission = sink.command_admission().ok_or("missing registered C1")?;
    let SelectedSpeech { factory, manager } = speech;
    let diagnostics = state.clone();
    admission
        .register_terminal_observer(Arc::new(move |record| {
            use okur_core::command::Command;
            use okur_runtime::command_admission::TerminalOutcome;
            let valid = record.outcome == TerminalOutcome::Completed
                && match &record.intent.command {
                    Command::SayAll => {
                        diagnostics.command_completed.fetch_add(1, Ordering::AcqRel) == 0
                    }
                    Command::SettingsCenter => {
                        diagnostics.preview.as_ref().is_some_and(|preview| {
                            let completed = preview.requested()
                                && !preview.command_completed.swap(true, Ordering::AcqRel);
                            if completed {
                                eprintln!(
                                    "private preview actual Settings Center DialogShown terminal"
                                );
                            }
                            completed
                        })
                    }
                    _ => false,
                };
            if !valid {
                diagnostics.fail();
            }
        }))
        .map_err(failure)?;
    let key = publication.key;
    let context = publication.context;
    let generation = publication.generation;
    let epoch = publication.epoch;
    // The handoff already owns the original negative receipt. Do not mint a replacement.
    let current = || (case.current)() && (case.foreground)() && !sink.is_closed();
    if !(case.current)() {
        return Err("original native document identity unavailable before binding".into());
    }
    if sink.is_closed() {
        return Err("original native sink closed before binding".into());
    }
    if !(case.foreground)() {
        return Err("original native foreground lost before binding".into());
    }
    let mut renewal_deadline = sink
        .renew_original_live_contexts(generation, epoch, &[context])
        .map_err(failure)?;
    let broker = sink.native_broker();
    let mut owner = broker
        .register_owner(ProviderInstanceId::FIRST)
        .map_err(failure)?;
    owner
        .register_command_waker(&Waker::from(Arc::new(OwnerWake(thread::current()))))
        .map_err(failure)?;
    let binding = Arc::new(
        publication
            .transaction
            .bind_reading(
                &admission,
                DocumentReadingOrigin {
                    root: key.root,
                    scope: key.scope,
                    generation,
                    document_epoch: epoch,
                },
            )
            .map_err(failure)?,
    );
    let mut focus = okur_core::FocusEvent::new(Role::Document);
    focus.name = Some(case.expected_title.into());
    let metadata = LiveMetadata {
        schema: LIVE_VERSION,
        source: key.source,
        source_seq: key
            .source_sequence
            .checked_next()
            .ok_or("source sequence exhausted")?,
        scope: key.scope,
        matching: ScopeMatch::ObjectRevision,
        observed_at: broker.now(),
        enqueued_at: broker.now(),
        causal: None,
        target: context.resolved.object,
        revision: context.resolved.revision,
        text_revision: None,
        sensitivity: context.sensitivity,
    };
    let envelope = LiveEnvelope::new(
        generation,
        metadata,
        okur_core::AccessibilityEvent::Focus(focus),
    )
    .map_err(failure)?;
    if !matches!(
        sink.send_live(envelope, &context.resolved, Some(epoch)),
        Admission::Accepted(_)
    ) {
        return Err("original native focus rejected".into());
    }
    let baseline_cache = publication.baseline_cache;
    let baseline_ingress = publication.baseline_ingress;
    *state.slot.lock().map_err(failure)? = Some(Session {
        publication,
        binding,
        manager,
        port: port.clone(),
        demand: None,
        fetching: false,
        prepared: None,
        dispatch: None,
        backing: None,
        observed: None,
        progress: None,
        mark_due: false,
        terminal: None,
        terminal_completed: false,
        anchor_pending: None,
        last_anchor: None,
        cancel_sent: false,
    });
    let mut startup_ready = state.preview.is_none();
    if startup_ready {
        ready.send(Ok(())).map_err(failure)?;
    }
    let deadline = Instant::now() + Duration::from_secs(25);
    let mut renewed = Instant::now();
    let mut health_renewed: Option<Instant> = None;
    // One original route observation, not another queue. Retain its
    // exact W2 ticket and timestamp across output-ledger contention.
    let mut pending_health: Option<(HealthTicket, HealthEvidence)> = None;
    // Retain the first independent failure. Neither context loss nor
    // output health loss may reopen/reacquire an original authority.
    let mut shutdown_failure: Option<(&'static str, String)> = None;
    let mut exiting = false;
    while !state.stop.load(Ordering::Acquire) {
        if Instant::now() >= deadline {
            return Err("native host deadline".into());
        }
        if state.interrupt_requested.load(Ordering::Acquire)
            || state.failed.load(Ordering::Acquire)
            || sink.is_closed()
        {
            exiting = true;
        }
        if !exiting
            && !sink.is_closed()
            && state.preview.as_ref().is_some_and(ModalHandoff::requested)
        {
            // A shared host request is not a native release receipt.
            let empty = match settings_host::empty_inventory(&port) {
                Ok(empty) => empty,
                Err(ErrorCode::Busy) => {
                    thread::park_timeout(PAUSE);
                    continue;
                }
                Err(error) => return Err(failure(error)),
            };
            if !current() || !empty {
                return Err(
                    "original document/selected output no longer eligible for modal handoff".into(),
                );
            }
            let session = state
                .slot
                .lock()
                .map_err(failure)?
                .take()
                .ok_or("original modal session absent")?;
            if !session.drained() || session.fetching || session.demand.is_some() {
                return Err("original native document inventory remains at modal handoff".into());
            }
            factory.retire_synthetic_transcript().map_err(failure)?;
            let Session {
                manager,
                publication,
                binding,
                ..
            } = session;
            drop(publication);
            drop(binding);
            if sink.document_cache_usage().map(|x| x.0) != Some(baseline_cache)
                || sink.ingress_bytes().map(|x| x.0) != Some(baseline_ingress)
            {
                return Err("original document charge remains at modal handoff".into());
            }
            let ReadingManager::Selected(manager) = manager else {
                return Err("private preview attempted to transfer a non-selected manager".into());
            };
            // The last document provider's ordinary Drop is fatal. The
            // exact shared one-way cut permits explicit retirement only
            // after all original document and native request charges are
            // released. Busy never renews the old authority or deadline.
            loop {
                if Instant::now() >= renewal_deadline || !current() {
                    return Err("original modal provider retirement authority expired".into());
                }
                match owner.retire_for_preview_settings(generation, epoch, context) {
                    Ok(()) => break,
                    Err(ErrorCode::Busy) => thread::park_timeout(PAUSE),
                    Err(error) => {
                        return Err(format!(
                            "original modal provider retirement refused: {error:?}"
                        ))
                    }
                }
            }
            drop(owner);
            eprintln!("private preview original reading owner released; original selected manager retained");
            return Ok(Some(manager));
        }
        if !sink.is_closed() && !exiting {
            let mut renewal_busy = false;
            let observed = current();
            let disposition = original_context_disposition(
                observed,
                state.interrupt_requested.load(Ordering::Acquire),
                sink.is_closed(),
            );
            if disposition == ContextDisposition::Retiring {
                exiting = true;
                pending_health = None;
            } else if disposition == ContextDisposition::Lost {
                shutdown_failure = Some(("context", "original native context lost".into()));
            } else if state
                .preview
                .as_ref()
                .is_some_and(|preview| preview.command_armed.load(Ordering::Acquire))
            {
                // The original reading is fully drained. After the sole
                // settings preparation, do not renew old positive leases.
                // Wait for the shared host's exact one-way cut and request.
                thread::park_timeout(PAUSE);
                continue;
            } else if Instant::now() >= renewal_deadline {
                shutdown_failure = Some(("context", "original lifecycle lease expired".into()));
            } else if renewed.elapsed() >= Duration::from_millis(70) {
                match sink.renew_original_live_contexts(generation, epoch, &[context]) {
                    Ok(deadline) => {
                        renewal_deadline = deadline;
                        renewed = Instant::now();
                    }
                    Err(ErrorCode::Busy) => {
                        // Preserve the deadline and service original receipts.
                        // Retry only after fresh original native observation.
                        renewal_busy = true;
                    }
                    Err(error) => shutdown_failure = Some(("context", failure(error))),
                }
            }
            // Do not acquire or report a new health witness after a
            // negative observation of the original document context.
            if !exiting
                && shutdown_failure.is_none()
                && !renewal_busy
                && pending_health.is_none()
                && health_renewed.is_none_or(|t| t.elapsed() >= Duration::from_millis(70))
            {
                match port.health_ticket() {
                    Ok(ticket) => {
                        // The selected route has already delivered real
                        // preflight START/END. Renew by observing only that
                        // exact route, never inserting another utterance.
                        let evidence = match factory.health() {
                            Ok(()) => HealthEvidence::SelectedUsable {
                                observed_at: Instant::now(),
                            },
                            Err(error) => {
                                eprintln!(
                                    "original selected SAPI health observation failed: {error}"
                                );
                                HealthEvidence::Unknown
                            }
                        };
                        pending_health = Some((ticket, evidence));
                    }
                    Err(ErrorCode::Busy) => {}
                    Err(error) => shutdown_failure = Some(("health", failure(error))),
                }
            }
            if let Some((ticket, evidence)) =
                pending_health.filter(|_| !exiting && shutdown_failure.is_none())
            {
                match port.report_health(ticket, evidence) {
                    Ok(output) => {
                        pending_health = None;
                        match evidence {
                            HealthEvidence::SelectedUsable { observed_at }
                                if output.availability == OutputAvailability::Usable =>
                            {
                                health_renewed = Some(observed_at);
                            }
                            _ => {
                                shutdown_failure = Some((
                                    "health",
                                    "original selected speech route no longer qualified".into(),
                                ));
                            }
                        }
                    }
                    Err(ErrorCode::Busy)
                        if matches!(evidence, HealthEvidence::SelectedUsable { .. }) => {}
                    Err(error) => shutdown_failure = Some(("health", failure(error))),
                }
            }
            if let Some((kind, error)) = shutdown_failure.as_ref() {
                // Revoke immediately; retain the original Session and voice
                // to service exact cancellation and native receipts.
                eprintln!("original {kind} lost; cooperative drain requested: {error}");
                admission.emergency_stop();
                state.fail();
                exiting = true;
                pending_health = None;
            } else if !exiting
                && !renewal_busy
                && health_renewed.is_some()
                && (!state.armed.load(Ordering::Acquire)
                    || state.preview.as_ref().is_some_and(|preview| {
                        preview.reading_done.load(Ordering::Acquire)
                            && state.paired.load(Ordering::Acquire)
                            && !preview.command_armed.load(Ordering::Acquire)
                    }))
                && admission.ready_for_generation(generation)
            {
                let settings_phase = state.armed.load(Ordering::Acquire);
                let preparation = admission.begin_prepare().map_err(|error| {
                    eprintln!("original modeled preparation refused: settings_phase={settings_phase} error={error:?}");
                    failure(error)
                })?;
                let lease = sink
                    .live_lease(ProviderInstanceId::FIRST)
                    .ok_or("missing lease")?;
                let expires_at = lease
                    .expires_at
                    .min(port.health_deadline().map_err(failure)?);
                admission
                    .publish(
                        preparation,
                        Eligibility {
                            observed_at: Instant::now(),
                            lease,
                            native: witness(settings_phase),
                            document_epoch: epoch,
                            mode: ReaderMode::BrowseDocument,
                            composition: Composition::Idle,
                            output: OutputAvailability::Usable,
                            focus_read_supported: false,
                            native_activate_supported: false,
                            expires_at,
                        },
                    )
                    .map_err(|error| {
                        eprintln!("original modeled publication refused: settings_phase={settings_phase} input_epoch={} error={error:?}", witness(settings_phase).input_epoch);
                        failure(error)
                    })?;
                if state.armed.swap(true, Ordering::AcqRel) {
                    let preview = state
                        .preview
                        .as_ref()
                        .ok_or("unexpected second original input preparation")?;
                    eprintln!("private preview second modeled input preparation published: input_epoch={}", witness(true).input_epoch);
                    preview.command_armed.store(true, Ordering::Release);
                }
            }
            if !renewal_busy && health_renewed.is_some() && !startup_ready && !exiting {
                ready.send(Ok(())).map_err(failure)?;
                startup_ready = true;
            }
        }
        // Move the one original ownership slot out before any native call.
        let session = state.slot.lock().map_err(failure)?.take();
        if let Some(mut s) = session {
            let result = (|| -> Result<(), ErrorCode> {
                if s.fetching && !sink.is_closed() && !exiting {
                    let request = s.demand.ok_or(ErrorCode::Fault)?;
                    let tx = &s.publication.transaction;
                    let progress = s.publication.progress;
                    let step = s
                        .publication
                        .handoff
                        .step_refetch(
                            tx,
                            DocumentPageAllowance::new(3, 32 * 1024)?,
                            16 * 1024,
                            |observed| {
                                if observed != request || !current() {
                                    Err(DocumentAdmissionError::Stale)
                                } else {
                                    Ok(())
                                }
                            },
                            |credit| {
                                if state.acquisitions.fetch_add(1, Ordering::AcqRel) != 0 {
                                    return Err(DocumentAdmissionError::InvalidChunk);
                                }
                                let root = reacquire_first_window(
                                    case,
                                    credit,
                                    progress,
                                    RICH_PARAGRAPHS.len(),
                                    &current,
                                )
                                .map_err(|e| {
                                    eprintln!("native refetch: {e}");
                                    DocumentAdmissionError::Stale
                                })?;
                                credit.validate()?;
                                Ok(AcquiredRefetch {
                                    observation: ClosedRefetchObservation {
                                        source: key.source,
                                        before: context.resolved,
                                        after: context.resolved,
                                        range: request.descriptor().anchor.range,
                                        sensitivity: context.sensitivity,
                                    },
                                    permission: context.permission,
                                    root,
                                    table: None,
                                })
                            },
                        )
                        .map_err(rejected)?;
                    if step == RefetchStep::Installed {
                        s.fetching = false;
                        s.demand = None;
                    }
                }
                s.native_output(&factory, state, exiting)
            })();
            // Always restore ownership, including Busy and failures.
            let drained = s.drained() && !s.fetching && s.demand.is_none();
            *state.slot.lock().map_err(failure)? = Some(s);
            match result {
                Ok(()) | Err(ErrorCode::Busy) => {}
                Err(e) => {
                    eprintln!("original native session operation failed: {e:?}; original owner retirement follows");
                    return Err(failure(e));
                }
            }
            if !exiting && state.ended.load(Ordering::Acquire) && drained {
                let a = port.accounting().map_err(failure)?;
                if a.entries == 0 && a.charged_bytes == 0 && a.native_backing_bytes == 0 {
                    if a.completed != (RICH_PARAGRAPHS.len() + 1) as u64
                        || a.completed != state.native_completed.load(Ordering::Acquire) as u64
                        || state.acquisitions.load(Ordering::Acquire) != 1
                        || state.anchors_completed.load(Ordering::Acquire)
                            != RICH_PARAGRAPHS.len() + 1
                        || a.failed != 0
                        || a.unknown != 0
                        || state.command_completed.load(Ordering::Acquire) != 1
                    {
                        return Err(format!("native completion mismatch: {a:?}"));
                    }
                    if let Some(preview) = state.preview.as_ref() {
                        if !preview.reading_done.swap(true, Ordering::AcqRel) {
                            eprintln!("native host completed: {a:?}, original acquisitions=1");
                        }
                    } else {
                        eprintln!("native host completed: {a:?}, original acquisitions=1");
                        exiting = true;
                        state.exit.send(ExitReason::Interrupted);
                    }
                }
            }
        }
        thread::park_timeout(PAUSE);
    }
    let session = state
        .slot
        .lock()
        .map_err(failure)?
        .take()
        .ok_or("owner lost")?;
    if !exiting || !session.drained() || session.fetching || session.demand.is_some() {
        factory.report_unresolved_purge();
        eprintln!(
            "original owner unresolved drain: exiting={exiting} prepared={} dispatch={} backing={} observed={} progress={} mark_due={} terminal={} anchor={} fetching={} demand={}",
            session.prepared.is_some(),
            session.dispatch.is_some(),
            session.backing.is_some(),
            session.observed.is_some(),
            session.progress.is_some(),
            session.mark_due,
            session.terminal.is_some(),
            session.anchor_pending.is_some(),
            session.fetching,
            session.demand.is_some(),
        );
        return Err("native owner stopped before exact drain".into());
    }
    let counts = port.accounting().map_err(failure)?;
    if counts.entries != 0
        || counts.rendering != 0
        || counts.charged_bytes != 0
        || counts.native_backing_bytes != 0
    {
        return Err(format!("original output charges remain: {counts:?}"));
    }
    if let Some((kind, _)) = shutdown_failure.as_ref() {
        eprintln!("{kind}-loss shutdown output accounting is zero; native owner finalization still required");
    }
    if state.interrupt_after_start && shutdown_failure.is_none() {
        if !state.interrupt_requested.load(Ordering::Acquire)
            || counts.started != 1
            || counts.interrupted != 1
            || counts.completed != 0
            || counts.failed != 0
            || counts.unknown != 0
            || state.native_cancelled.load(Ordering::Acquire) != 1
            || state.active_stop_observed.load(Ordering::Acquire) != 1
            || state.anchors_completed.load(Ordering::Acquire) != 0
            || state.ended.load(Ordering::Acquire)
        {
            return Err(format!(
                "actual active interruption not established: {counts:?}"
            ));
        }
        eprintln!(
            "native host actual active stream stop and exact drain: {counts:?}; no acoustic claim"
        );
    }
    drop(session);
    drop(owner);
    if sink.document_cache_usage().map(|x| x.0) != Some(baseline_cache)
        || sink.ingress_bytes().map(|x| x.0) != Some(baseline_ingress)
    {
        return Err("original document or ingress charge remains".into());
    }
    Ok(None)
}

struct Source {
    state: Arc<State>,
    worker: Option<JoinHandle<Result<(), String>>>,
    start: Option<SyncSender<EventSink>>,
    ready: Mutex<Receiver<Result<(), String>>>,
    // Sticky outcome: an unresolved or failed stop may never become a
    // successful stop merely because the handle was already reaped.
    stop_result: Option<bool>,
}
// The ordinary stop budget includes original native operation retirement.
// Only a positively established post-drain phase may admit an additional
// bounded allowance for the private browser's own two-second cleanup and
// COM teardown. It cannot be entered after expiry or renewed.
struct OwnerStopBudget {
    deadline: Instant,
    cleanup_admitted: bool,
}
impl OwnerStopBudget {
    fn new(now: Instant) -> Self {
        Self {
            deadline: now + Duration::from_secs(2),
            cleanup_admitted: false,
        }
    }
    fn permits_poll(&mut self, now: Instant, post_drain: bool) -> bool {
        if now >= self.deadline {
            return false;
        }
        if post_drain && !self.cleanup_admitted {
            self.deadline += Duration::from_secs(3);
            self.cleanup_admitted = true;
            eprintln!("original native owner post-drain cleanup allowance admitted");
        }
        true
    }
}
fn join(worker: &mut Option<JoinHandle<Result<(), String>>>) -> Result<(), RuntimeError> {
    join_with_cleanup(worker, || false)
}
fn join_with_cleanup(
    worker: &mut Option<JoinHandle<Result<(), String>>>,
    post_drain: impl Fn() -> bool,
) -> Result<(), RuntimeError> {
    if let Some(w) = worker.as_ref() {
        let mut budget = OwnerStopBudget::new(Instant::now());
        while !w.is_finished() {
            if !budget.permits_poll(Instant::now(), post_drain()) {
                let message = if budget.cleanup_admitted {
                    "native owner post-drain cleanup deadline"
                } else {
                    "native owner stop deadline"
                };
                return Err(RuntimeError::EventSource(message.into()));
            }
            thread::sleep(PAUSE);
        }
    }
    if let Some(w) = worker.take() {
        w.join()
            .map_err(|_| RuntimeError::EventSource("native worker panicked".into()))?
            .map_err(RuntimeError::EventSource)?;
    }
    Ok(())
}
impl EventSource for Source {
    fn start(&mut self, sink: EventSink) -> Result<(), RuntimeError> {
        if self.stop_result.is_some() || self.state.stop.load(Ordering::Acquire) {
            return Err(RuntimeError::EventSource(
                "native owner already stopped".into(),
            ));
        }
        let start = self
            .start
            .take()
            .ok_or_else(|| RuntimeError::EventSource("original native start unavailable".into()))?;
        start
            .try_send(sink)
            .map_err(|_| RuntimeError::EventSource("native start unavailable".into()))?;
        drop(start);
        self.ready
            .get_mut()
            .map_err(|_| RuntimeError::EventSource("native readiness poisoned".into()))?
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| RuntimeError::EventSource("native startup deadline".into()))?
            .map_err(RuntimeError::EventSource)
    }
    fn stop(&mut self) -> Result<(), RuntimeError> {
        self.state.stop.store(true, Ordering::Release);
        // Before EventSource::start the original worker can be waiting
        // on this sender. Close it before the single bounded join.
        drop(self.start.take());
        if let Some(success) = self.stop_result {
            return if success {
                Ok(())
            } else {
                Err(RuntimeError::EventSource(
                    "original native owner stop already failed or unestablished".into(),
                ))
            };
        }
        let result = join_with_cleanup(&mut self.worker, || {
            self.state.post_drain_cleanup.load(Ordering::Acquire)
                && !self.state.failed.load(Ordering::Acquire)
        });
        self.stop_result = Some(result.is_ok());
        if result.is_err() {
            self.state.fail();
        }
        result
    }
    fn is_active(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| !w.is_finished())
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        // Host may return before EventSource::start. Attempt original
        // cleanup once; Drop itself is never a native drain receipt.
        if self.stop_result.is_none() {
            if let Err(error) = self.stop() {
                eprintln!("original native source finalization failed: {error}");
            }
        }
        if self.worker.is_some() {
            self.state.fail();
            eprintln!("original native worker join unestablished at source finalization");
        }
    }
}
struct Hook {
    state: Arc<State>,
    worker: Option<JoinHandle<Result<(), String>>>,
    stop: Arc<AtomicBool>,
}
impl KeyboardHook for Hook {
    fn start(&mut self, _: HookCallback) -> Result<(), RuntimeError> {
        Err(RuntimeError::Hook("legacy route prohibited".into()))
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
        let stop = self.stop.clone();
        self.worker = Some(thread::spawn(move || {
            let result = (|| -> Result<(), String> {
                let deadline = Instant::now() + Duration::from_secs(5);
                while !state.armed.load(Ordering::Acquire) {
                    if stop.load(Ordering::Acquire) || Instant::now() >= deadline {
                        return Err("input readiness deadline".into());
                    }
                    thread::sleep(PAUSE);
                }
                let settings_phase = Cell::new(false);
                let input = |key, code, down| NativeInput {
                    physical: PhysicalKey {
                        device: Some(1),
                        code,
                        side: KeySide::Unspecified,
                    },
                    logical: KeyEvent::new(key, Modifiers::none(), down),
                    authority: NativeAuthority::Current(witness(settings_phase.get())),
                    origin: InputOrigin::Physical,
                    system: SystemGesture::Eligible,
                    composition: Composition::Idle,
                    context_transition: false,
                    modifier_local: true,
                };
                if !matches!(
                    owner.offer(&input(Key::Insert, 50, true)),
                    InputDecision::ConsumeLocal(_)
                ) {
                    return Err("modeled modifier rejected".into());
                }
                let mut down = input(Key::DownArrow, 1, true);
                down.logical.modifiers.insert = true;
                let InputDecision::ConsumeCommand { pair, .. } = owner.offer(&down) else {
                    return Err("modeled SayAll not committed".into());
                };
                if owner.offer(&input(Key::DownArrow, 1, false))
                    != InputDecision::ConsumeLocal(pair)
                    || !matches!(
                        owner.offer(&input(Key::Insert, 50, false)),
                        InputDecision::ConsumeLocal(_)
                    )
                {
                    return Err("modeled pair failed".into());
                }
                state.paired.store(true, Ordering::Release);
                if let Some(preview) = state.preview.as_ref() {
                    let deadline = Instant::now() + Duration::from_secs(25);
                    while !preview.command_armed.load(Ordering::Acquire) {
                        if stop.load(Ordering::Acquire) || Instant::now() >= deadline {
                            return Err(
                                "private preview settings command readiness deadline".into()
                            );
                        }
                        thread::sleep(PAUSE);
                    }
                    // The reading pair has been fully released. Only the
                    // successfully published second preparation is offered.
                    settings_phase.set(true);
                    if !matches!(
                        owner.offer(&input(Key::Insert, 50, true)),
                        InputDecision::ConsumeLocal(_)
                    ) {
                        return Err("modeled settings modifier refused".into());
                    }
                    let mut down = input(Key::Digit(6), 7, true);
                    down.logical.modifiers.insert = true;
                    let InputDecision::ConsumeCommand { pair, .. } = owner.offer(&down) else {
                        return Err("modeled SettingsCenter not committed".into());
                    };
                    if owner.offer(&input(Key::Digit(6), 7, false))
                        != InputDecision::ConsumeLocal(pair)
                        || !matches!(
                            owner.offer(&input(Key::Insert, 50, false)),
                            InputDecision::ConsumeLocal(_)
                        )
                    {
                        return Err("modeled settings release pair failed".into());
                    }
                    preview.command_paired.store(true, Ordering::Release);
                }
                while !stop.load(Ordering::Acquire) {
                    thread::sleep(PAUSE);
                }
                Ok(())
            })();
            if result.is_err() {
                state.fail();
            }
            result
        }));
        Ok(())
    }
    fn stop(&mut self) -> Result<(), RuntimeError> {
        self.stop.store(true, Ordering::Release);
        join(&mut self.worker)
    }
    fn is_active(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| !w.is_finished())
    }
}

fn new_state(exits: &Exits, interrupt_after_start: bool, preview: bool) -> Arc<State> {
    Arc::new(State {
        preview: preview.then(ModalHandoff::default),
        slot: Mutex::new(None),
        attached: Mutex::new(None),
        exit: exits.sender(),
        armed: AtomicBool::new(false),
        paired: AtomicBool::new(false),
        ended: AtomicBool::new(false),
        interrupt_after_start,
        interrupt_requested: AtomicBool::new(false),
        stop: AtomicBool::new(false),
        failed: AtomicBool::new(false),
        acquisitions: AtomicUsize::new(0),
        native_completed: AtomicUsize::new(0),
        native_cancelled: AtomicUsize::new(0),
        active_stop_observed: AtomicUsize::new(0),
        anchors_completed: AtomicUsize::new(0),
        command_completed: AtomicUsize::new(0),
        cleaned: AtomicBool::new(false),
        post_drain_cleanup: AtomicBool::new(false),
    })
}

pub struct NativeReadingProfile {
    pub voice_id: Option<String>,
    pub rate: i32,
    pub volume: u16,
}

pub async fn qualify_native_reading(
    render_endpoint: bool,
    interrupt_after_start: bool,
    edge: bool,
    profile: Option<NativeReadingProfile>,
    private_preview_settings: Option<std::path::PathBuf>,
) -> Result<(), String> {
    if let Some(profile) = profile.as_ref() {
        if !render_endpoint {
            return Err(
                "selected profile qualification requires explicit real render endpoint".into(),
            );
        }
        if !(-10..=10).contains(&profile.rate)
            || profile.volume > 100
            || profile
                .voice_id
                .as_ref()
                .is_some_and(|id| id.is_empty() || id.len() > 4096 || id.contains('\0'))
        {
            return Err("invalid exact native reading profile".into());
        }
    }
    if interrupt_after_start && !render_endpoint {
        return Err("active interruption requires explicit real render endpoint".into());
    }
    let preview_mode = private_preview_settings.is_some();
    let private_ui = private_preview_settings
        .as_deref()
        .map(private_ui::PrivateUiSpawner::new)
        .transpose()?;
    let config = if let Some(folder) = private_preview_settings {
        use okur_core::settings::selected_profile::SelectedProfile;
        if !render_endpoint || !edge || interrupt_after_start {
            return Err("private preview requires explicit selected Edge completion".into());
        }
        let requested = profile
            .as_ref()
            .ok_or("private preview requires exact selected profile")?;
        let config = settings_host::private_config(folder)?;
        let saved = SelectedProfile::from_voice(&config.settings.voice).map_err(failure)?;
        if saved.voice_id != requested.voice_id
            || saved.rate != requested.rate
            || saved.volume != requested.volume
        {
            return Err("private preview settings and requested selected profile differ".into());
        }
        config
    } else {
        let mut settings = Settings::default();
        settings.voice.synthesizer = Synthesizer::Sapi5;
        Config {
            layers: SettingsLayers::with_global(&settings),
            settings,
            settings_folder: None,
            first_start: false,
            speech_log: None,
            buffer: VirtualBuffer::from_aom(&AomNode::new(0, Role::Document)),
            is_fixture: false,
            console: false,
        }
    };
    // Establish the original console stop receiver before any native
    // preflight, including provider startup and the audible route probe.
    let mut console_stop = tokio::signal::windows::ctrl_c().map_err(failure)?;
    let exits = Exits::new();
    let early_exit = exits.sender();
    let state = new_state(&exits, interrupt_after_start, preview_mode);
    let (pre_tx, pre_rx) = sync_channel::<Result<(), String>>(1);
    let (start_tx, start_rx) = sync_channel::<EventSink>(1);
    let (ready_tx, ready_rx) = sync_channel(1);
    let s = state.clone();
    let worker = thread::spawn(move || {
        let result = (|| -> Result<(), String> {
            let _apartment = crate::com::Mta::enter().map_err(failure)?;
            let mut modal_transfer = None;
            let selection = if edge {
                FixtureBrowser::Edge
            } else {
                FixtureBrowser::Chrome
            };
            let result = crate::document_ia2_fixture::with_selected_document_origin_while(
                selection,
                RICH_PARAGRAPHS.len(),
                BODY,
                &|| !s.stop.load(Ordering::Acquire),
                |case| {
                    if s.stop.load(Ordering::Acquire) {
                        return Err(
                            "original native preflight retired before selected output".into()
                        );
                    }
                    // This is the immutable generated fixture title, not
                    // observed speech. The separate verifier binds its PID to
                    // the launch receipt and independently derives expected text.
                    eprintln!(
                        "synthetic_fixture_origin_json {}",
                        serde_json::json!({"title": case.expected_title, "pid": std::process::id()})
                    );
                    // Explicit fixture-only choice, no fallback after a failed
                    // endpoint attempt. No human-audible or acoustic claim.
                    let (factory, manager, stream, origin) = match profile.as_ref() {
                        Some(profile) => {
                            let requested =
                                okur_core::settings::selected_profile::SelectedProfile {
                                    voice_id: profile.voice_id.clone(),
                                    rate: profile.rate,
                                    volume: profile.volume,
                                };
                            let selected =
                                NativeSelectedRoute::open_while(&requested, ROUTE, &|| {
                                    !s.stop.load(Ordering::Acquire) && (case.current)()
                                })?;
                            // Exact observed token/rate/volume, not a requested
                            // profile or a claim inferred from generated text.
                            eprintln!(
                                "synthetic_selected_profile_json {}",
                                serde_json::json!({
                                    "voice_id": selected.observed().voice_id,
                                    "rate": selected.observed().rate,
                                    "volume": selected.observed().volume,
                                })
                            );
                            if let Some(preview) = s.preview.as_ref() {
                                let catalog =
                                    match crate::tts::sapi5::tagged::selected_owner::catalog() {
                                        Ok(catalog) => catalog,
                                        Err(error) => {
                                            selected.finish().map_err(failure)?;
                                            return Err(failure(error));
                                        }
                                    };
                                if let Err(error) =
                                    preview.stage_initial(selected.observed().clone(), catalog)
                                {
                                    selected.finish().map_err(failure)?;
                                    return Err(error);
                                }
                            }
                            let (factory, manager, origin) = selected.into_reading_parts();
                            (
                                factory,
                                ReadingManager::Selected(manager),
                                None,
                                Some(origin),
                            )
                        }
                        None => {
                            let (factory, stream) =
                                TaggedSapiFactory::selected(render_endpoint).map_err(failure)?;
                            let factory = Arc::new(factory);
                            let manager = TtsManager::new(factory.clone(), Synthesizer::Sapi5)
                                .map_err(failure)?;
                            factory.health().map_err(failure)?;
                            (factory, ReadingManager::Fixture(manager), stream, None)
                        }
                    };
                    if s.stop.load(Ordering::Acquire) {
                        drop(manager);
                        factory.finish().map_err(failure)?;
                        drop(factory);
                        if let Some(stream) = stream {
                            stream.finish().map_err(failure)?;
                        }
                        return Err("original native preflight retired before host start".into());
                    }
                    // Sole pre-admission foreground attempt. Never reacquire
                    // foreground as a recovery after publication or binding.
                    // Enable the transcript only for this immutable synthetic
                    // document, after the actual selected route is proven.
                    if let Err(error) = (case.prepare_foreground)()
                        .and_then(|()| factory.enable_synthetic_transcript().map_err(failure))
                    {
                        drop(manager);
                        factory.finish().map_err(failure)?;
                        drop(factory);
                        if let Some(stream) = stream {
                            stream.finish().map_err(failure)?;
                        }
                        return Err(error);
                    }
                    let mut speech = Some(SelectedSpeech {
                        factory: factory.clone(),
                        manager,
                    });
                    let mut transfer = None;
                    let result = (|| {
                        pre_tx.send(Ok(())).map_err(failure)?;
                        let sink = start_rx
                            .recv_timeout(Duration::from_secs(10))
                            .map_err(failure)?;
                        if s.stop.load(Ordering::Acquire) {
                            return Err(
                                "original native host start retired before acquisition".into()
                            );
                        }
                        let (_, port) = s
                            .attached
                            .lock()
                            .map_err(failure)?
                            .take()
                            .ok_or("missing W2 attachment")?;
                        if !(case.foreground)() {
                            return Err("original native foreground lost before publication".into());
                        }
                        if sink.is_closed() {
                            return Err("original native sink closed before publication".into());
                        }
                        acknowledged_walk(
                            &sink,
                            case,
                            false,
                            RICH_PARAGRAPHS.len(),
                            Some(&mut |case, publication| {
                                let selected = speech.take().ok_or("duplicate speech owner")?;
                                let result = native_loop(
                                    case,
                                    publication,
                                    &sink,
                                    port.clone(),
                                    &s,
                                    &ready_tx,
                                    selected,
                                );
                                // Unresolved native inventory is a fault, not a release receipt.
                                // COM-backed manager disposal stays on this original apartment.
                                if result.is_err() {
                                    if let Ok(mut slot) = s.slot.lock() {
                                        drop(slot.take());
                                    }
                                }
                                result.map(|manager| {
                                    if let Some(manager) = manager {
                                        transfer = Some((manager, sink.clone(), port.clone()));
                                    }
                                })
                            }),
                        )
                    })();
                    if let Some((manager, sink, port)) = transfer {
                        result?;
                        let restored = origin
                            .ok_or("original native route custody absent")?
                            .restore_original(manager)?;
                        modal_transfer = Some((restored, sink, port));
                        // The original browser's close and exact temp cleanup
                        // happen outside this callback, before modal readiness.
                        return Ok(());
                    }
                    // No host acquisition entered: the original preflight
                    // owner is still idle and must establish its own finish.
                    let preflight_only = speech.is_some();
                    // The voice and stream are destroyed on the original MTA.
                    // No successful cleanup report for an uncertain operation.
                    drop(speech);
                    if result.is_err() && !preflight_only {
                        drop(factory);
                        drop(stream);
                        return result;
                    }
                    eprintln!("original native voice finalization begin");
                    factory.finish().map_err(failure)?;
                    drop(factory);
                    if let Some(stream) = stream {
                        stream.finish().map_err(failure)?;
                    }
                    eprintln!("original native voice finalization completed");
                    if result.is_ok()
                        && !preflight_only
                        && s.preview.is_none()
                        && s.stop.load(Ordering::Acquire)
                        && !s.failed.load(Ordering::Acquire)
                    {
                        // native_loop has checked exact drain, released its
                        // session and native owner, and returned all charges.
                        // This voice has now independently finished too.
                        // Browser/COM cleanup is still required; this is
                        // only an eligibility flag for the separate budget.
                        s.post_drain_cleanup.store(true, Ordering::Release);
                    }
                    result
                },
            );
            if let Some((original, sink, port)) = modal_transfer {
                if let Err(error) = result {
                    original.finish().map_err(failure)?;
                    return Err(error);
                }
                let preview = s.preview.as_ref().ok_or("private preview handoff absent")?;
                let owner = match preview.take_owner() {
                    Ok(owner) => owner,
                    Err(error) => {
                        original.finish().map_err(failure)?;
                        return Err(error);
                    }
                };
                let owner = WindowsProfileOwner::attached(port.clone(), original, owner);
                return settings_host::drive_attached_modal(
                    owner,
                    &port,
                    &|| !s.stop.load(Ordering::Acquire) && !sink.is_closed(),
                    Instant::now() + Duration::from_secs(10),
                    || {
                        eprintln!("private preview original document/browser released and selected endpoint ready");
                        preview.ready.store(true, Ordering::Release);
                        Ok(())
                    },
                    &preview.drained,
                );
            }
            result
        })();
        if let Err(e) = &result {
            eprintln!("native reading owner: {e}");
            let _ = pre_tx.try_send(Err(e.clone()));
            let _ = ready_tx.try_send(Err(e.clone()));
            s.fail();
        } else {
            s.cleaned.store(true, Ordering::Release);
        }
        result
    });
    // Own the worker and its start sender before any early return.
    let mut source = Source {
        state: state.clone(),
        worker: Some(worker),
        start: Some(start_tx),
        ready: Mutex::new(ready_rx),
        stop_result: None,
    };
    // Return exact preflight failure; independently attempt the original
    // bounded stop even when no EventSource::start has occurred.
    let preflight = async {
        use std::sync::mpsc::TryRecvError;
        let deadline = Instant::now() + Duration::from_secs(35);
        loop {
            match pre_rx.try_recv() {
                Ok(result) => return result,
                Err(TryRecvError::Disconnected) => {
                    return Err("original native preflight disconnected".into())
                }
                Err(TryRecvError::Empty) => {}
            }
            if Instant::now() >= deadline {
                return Err("original native preflight deadline".into());
            }
            tokio::time::sleep(PAUSE).await;
        }
    };
    let preflight = tokio::select! {
        biased;
        _ = console_stop.recv() => Err("original native preflight console stop".into()),
        result = preflight => result,
    };
    drop(pre_rx);
    if let Err(error) = preflight {
        state.stop.store(true, Ordering::Release);
        if let Err(stop_error) = source.stop() {
            return Err(format!(
                "{error}; original native finalization failed: {stop_error}"
            ));
        }
        return Err(error);
    }
    let platform = Platform {
        keyboard_hook: Box::new(Hook {
            state: state.clone(),
            worker: None,
            stop: Arc::new(AtomicBool::new(false)),
        }),
        event_source: Box::new(source),
        synthesizers: Arc::new(SilentSynthesizers),
        ui_spawner: if let Some(spawner) = private_ui {
            Box::new(spawner)
        } else {
            Box::new(NoUi)
        },
        actions: None,
        clock: None,
        sounds: None,
        start_options: None,
    };
    let owner = Box::new(SharedOwner(state.clone()));
    let host = async {
        if preview_mode {
            okur_runtime::host::run_with_shared_preview(
                platform,
                config,
                exits,
                SessionId::FIRST,
                ROUTE,
                owner,
            )
            .await
        } else {
            okur_runtime::host::run_with_shared_reading(
                platform,
                config,
                exits,
                SessionId::FIRST,
                ROUTE,
                owner,
            )
            .await
        }
    };
    tokio::pin!(host);
    let reason = tokio::select! {
        biased;
        event = console_stop.recv() => {
            // Retire via the existing host path even during startup handoff.
            early_exit.send(if event.is_some() { ExitReason::Interrupted } else { ExitReason::RuntimeFault });
            host.await
        }
        result = &mut host => result,
    }.map_err(failure)?;
    let expected_exit = if let Some(preview) = state.preview.as_ref() {
        reason == ExitReason::Command
            && preview.reading_done.load(Ordering::Acquire)
            && preview.command_paired.load(Ordering::Acquire)
            && preview.command_completed.load(Ordering::Acquire)
            && preview.ready.load(Ordering::Acquire)
            && preview.drained.load(Ordering::Acquire)
    } else {
        reason == ExitReason::Interrupted
    };
    if !expected_exit
        || state.failed.load(Ordering::Acquire)
        || !state.paired.load(Ordering::Acquire)
        || !state.cleaned.load(Ordering::Acquire)
        || state.command_completed.load(Ordering::Acquire) != 1
        || state.acquisitions.load(Ordering::Acquire) != 1
        || if interrupt_after_start {
            !state.interrupt_requested.load(Ordering::Acquire)
                || state.ended.load(Ordering::Acquire)
                || state.native_completed.load(Ordering::Acquire) != 0
                || state.native_cancelled.load(Ordering::Acquire) != 1
                || state.active_stop_observed.load(Ordering::Acquire) != 1
        } else {
            !state.ended.load(Ordering::Acquire)
                || state.native_completed.load(Ordering::Acquire) != RICH_PARAGRAPHS.len() + 1
                || state.anchors_completed.load(Ordering::Acquire) != RICH_PARAGRAPHS.len() + 1
        }
    {
        return Err(format!("native executable did not complete: {reason:?}"));
    }
    if preview_mode {
        eprintln!("private preview original selected modal owner drained; no ordinary input rearm");
    }
    Ok(())
}

#[cfg(test)]
mod startup_finalization_tests {
    use super::*;

    fn unstarted_source(
        state: Arc<State>,
        worker_body: impl FnOnce(Receiver<EventSink>) -> Result<(), String> + Send + 'static,
    ) -> Source {
        let (start, receive) = sync_channel(1);
        let (_ready, ready) = sync_channel(1);
        Source {
            state,
            worker: Some(thread::spawn(move || worker_body(receive))),
            start: Some(start),
            ready: Mutex::new(ready),
            stop_result: None,
        }
    }

    #[test]
    fn synthetic_fixture_golden_pronunciation_is_exact() -> Result<(), String> {
        use okur_core::settings::{Punctuation, TextProcessing};
        for (source, expected) in [
            (
                "AllAloud-IA2-fixture-5608-1796767151366928200",
                "All Aloud dash IA 2 dash fixture dash 5 6 0 8 dash 1 7 9 6 7 6 7 1 5 1 3 6 6 9 2 8 2 0 0",
            ),
            ("Alpha e\u{301} document", "Alpha e\u{301} document"),
            ("Beta native 😀 text", "Beta native GRINNING FACE text"),
            ("Gamma final paragraph", "Gamma final paragraph"),
        ] {
            let actual = okur_core::pronounce::spoken_bounded(
                source, Punctuation::Most, TextProcessing::default(), &[], 512,
            ).map_err(failure)?;
            assert_eq!(actual, expected);
        }
        Ok(())
    }

    #[test]
    fn original_preflight_stop_closes_start_channel_and_joins() -> Result<(), String> {
        let exits = Exits::new();
        let state = new_state(&exits, false, false);
        let closed = Arc::new(AtomicBool::new(false));
        let observed = closed.clone();
        let mut source = unstarted_source(state.clone(), move |start| {
            if start.recv().is_ok() {
                return Err("unexpected native start".into());
            }
            observed.store(true, Ordering::Release);
            Ok(())
        });
        source.stop().map_err(failure)?;
        assert!(closed.load(Ordering::Acquire));
        assert!(state.stop.load(Ordering::Acquire));
        assert!(source.worker.is_none());
        assert_eq!(source.stop_result, Some(true));
        source.stop().map_err(failure)?;
        // This is an original worker join, not native backing/route proof.
        assert!(!state.cleaned.load(Ordering::Acquire));
        Ok(())
    }

    #[test]
    fn original_preflight_drop_joins_unstarted_worker() {
        let exits = Exits::new();
        let state = new_state(&exits, false, false);
        let closed = Arc::new(AtomicBool::new(false));
        let observed = closed.clone();
        let source = unstarted_source(state.clone(), move |start| {
            if start.recv().is_ok() {
                return Err("unexpected native start".into());
            }
            observed.store(true, Ordering::Release);
            Ok(())
        });
        drop(source);
        assert!(closed.load(Ordering::Acquire));
        assert!(state.stop.load(Ordering::Acquire));
        assert!(!state.failed.load(Ordering::Acquire));
        assert!(!state.cleaned.load(Ordering::Acquire));
    }

    #[test]
    fn original_preflight_worker_failure_stays_failure_after_join() {
        let exits = Exits::new();
        let state = new_state(&exits, false, false);
        let mut source = unstarted_source(state.clone(), move |start| {
            if start.recv().is_ok() {
                return Err("unexpected native start".into());
            }
            Err("controlled original worker failure".into())
        });
        let result = source.stop();
        assert!(
            matches!(result, Err(RuntimeError::EventSource(ref text)) if text == "controlled original worker failure")
        );
        assert!(source.worker.is_none());
        assert_eq!(source.stop_result, Some(false));
        assert!(source.stop().is_err());
        assert!(state.failed.load(Ordering::Acquire));
        assert!(!state.cleaned.load(Ordering::Acquire));
    }

    #[test]
    fn original_preflight_timeout_retains_handle_and_sticky_failure() -> Result<(), String> {
        let exits = Exits::new();
        let state = new_state(&exits, false, false);
        let (release, gate) = sync_channel::<()>(1);
        let mut source = unstarted_source(state.clone(), move |start| {
            if start.recv().is_ok() {
                return Err("unexpected native start".into());
            }
            gate.recv().map_err(failure)?;
            Ok(())
        });
        let result = source.stop();
        assert!(
            matches!(result, Err(RuntimeError::EventSource(ref text)) if text == "native owner stop deadline")
        );
        assert!(source.worker.is_some());
        assert_eq!(source.stop_result, Some(false));
        assert!(source.stop().is_err());
        assert!(source.worker.is_some());
        assert!(state.failed.load(Ordering::Acquire));
        // Only fixture teardown releases the independently blocked benign
        // worker. This never retroactively qualifies the original stop.
        release.send(()).map_err(failure)?;
        join(&mut source.worker).map_err(failure)?;
        assert!(source.stop().is_err());
        assert!(!state.cleaned.load(Ordering::Acquire));
        Ok(())
    }

    #[test]
    fn original_context_shutdown_is_not_context_loss() {
        for current in [false, true] {
            for interrupted in [false, true] {
                for closed in [false, true] {
                    let expected = if interrupted || closed {
                        ContextDisposition::Retiring
                    } else if current {
                        ContextDisposition::Current
                    } else {
                        ContextDisposition::Lost
                    };
                    assert_eq!(
                        original_context_disposition(current, interrupted, closed),
                        expected
                    );
                }
            }
        }
    }

    #[test]
    fn original_post_drain_cleanup_budget_is_single_bounded_and_not_retroactive() {
        let start = Instant::now();
        let mut ordinary = OwnerStopBudget::new(start);
        assert!(ordinary.permits_poll(start + Duration::from_millis(1999), false));
        assert!(!ordinary.permits_poll(start + Duration::from_secs(2), true));
        assert!(!ordinary.cleanup_admitted);

        let mut drained = OwnerStopBudget::new(start);
        assert!(drained.permits_poll(start + Duration::from_millis(1999), true));
        assert!(drained.cleanup_admitted);
        assert_eq!(drained.deadline, start + Duration::from_secs(5));
        assert!(drained.permits_poll(start + Duration::from_millis(4999), true));
        assert!(!drained.permits_poll(start + Duration::from_secs(5), true));
        assert_eq!(drained.deadline, start + Duration::from_secs(5));
    }

    #[test]
    fn original_preflight_revoked_before_launch_does_not_exercise() {
        let called = std::cell::Cell::new(false);
        let result = crate::document_ia2_fixture::with_selected_document_origin_while(
            FixtureBrowser::Edge,
            RICH_PARAGRAPHS.len(),
            BODY,
            &|| false,
            |_| {
                called.set(true);
                Err("unexpected native fixture exercise".into())
            },
        );
        assert!(
            matches!(result, Err(ref text) if text == "original native fixture retired before launch")
        );
        assert!(!called.get());
    }
}
