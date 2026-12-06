//! Passive, fixture-qualified C1 ingress. No legacy actions, input suppression,
//! document/text authority, or W2 output claims. The real AX owner publishes
//! structural context first, then reacquires before capturing an envelope.
use crate::focus_scope::FocusScope;
pub use crate::scalar_service::FixtureScalarService;
use okur_core::event::{AccessibilityEvent, FocusEvent};
use okur_core::semantic_contract::{
    Admission, ErrorCode, Fact, LiveMetadata, Permission, ProviderInstanceId, RequestId,
    ScopeMatch, Sensitivity, SessionId, SourceSequence, LIVE_VERSION,
};
use okur_runtime::events::{LiveContext, LiveEnvelope, LiveInvalidation, ProviderHealth};
use okur_runtime::host::{ExitReason, ExitSender};
use okur_runtime::native_requests::NativeOwner;
use okur_runtime::{EventSink, EventSource, RuntimeError};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Mutex,
};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use xa11y_macos::ReaderSession;

static NEXT_SESSION: Mutex<Option<SessionId>> = Mutex::new(Some(SessionId::FIRST));

pub struct TypedFixtureEvents {
    pid: i32,
    active: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    stop_wake: Arc<Mutex<Option<std::task::Waker>>>,
    exit: ExitSender,
}

impl TypedFixtureEvents {
    pub fn new(pid: i32, exit: ExitSender) -> Self {
        Self {
            pid,
            active: Arc::new(AtomicBool::new(false)),
            worker: None,
            stop_wake: Arc::new(Mutex::new(None)),
            exit,
        }
    }
}

pub(crate) fn allowed(pid: i32) -> bool {
    xa11y_macos::reader_accessibility_trusted()
        && !crate::secure_input_active()
        && crate::lab_fixture_allowed(pid)
        && crate::lab_fixture_frontmost(pid)
        && !crate::secure_input_active()
}

pub(crate) fn invalidation() -> LiveInvalidation {
    if !xa11y_macos::reader_accessibility_trusted() {
        LiveInvalidation::PermissionLost
    } else if crate::secure_input_active() {
        LiveInvalidation::ProtectedFocus
    } else {
        LiveInvalidation::UnknownFocus
    }
}

fn fixture_loop(
    sink: &EventSink,
    active: &AtomicBool,
    pid: i32,
    session: &mut ReaderSession,
    session_id: SessionId,
    exit: &ExitSender,
    stop_wake: &Mutex<Option<std::task::Waker>>,
) -> Result<(), ErrorCode> {
    let broker = sink.native_broker();
    let admission = sink.command_admission().ok_or(ErrorCode::Unsupported)?;
    admission.disarm();
    let provider = ProviderInstanceId::FIRST;
    let mut scopes = FocusScope::new(session_id, provider);
    let source = scopes.source();
    let mut published = None;
    let mut native_owner: Option<NativeOwner> = None;
    let mut sequence = SourceSequence::FIRST;
    let mut next_request = RequestId::FIRST;
    let mut scalar_scopes = 0usize;
    let mut last_sent = None;
    let mut observed_button = false;
    let mut observed_checkbox = false;
    let mut stale_rejected = false;
    let start = Instant::now();
    let mut finished = false;
    let worker_allowed = || active.load(Ordering::Acquire) && !sink.is_closed() && allowed(pid);
    while active.load(Ordering::Acquire) && !sink.is_closed() {
        if finished {
            // Retain the owner until host retirement, without acquiring
            // or renewing any authority after fixture completion.
            session.wait(Duration::from_millis(10));
            continue;
        }
        if !worker_allowed() {
            sink.invalidate_live(invalidation());
            return Err(ErrorCode::Protected);
        }
        if start.elapsed() >= Duration::from_secs(10) && !finished {
            return Err(ErrorCode::Deadline);
        }
        // A ticket obtained before capture; no old observation is restamped.
        let Some(ticket) = sink.live_generation() else {
            session.wait(Duration::from_millis(10));
            continue;
        };
        let observed_at = broker.now();
        let structure = match session.structure_for_pid_guarded(pid, worker_allowed) {
            Ok(structure) => structure,
            Err(error) => {
                sink.invalidate_live(invalidation());
                eprintln!("Typed AX structural capture denied: {error:?}");
                return Err(ErrorCode::Stale);
            }
        };
        let anchor = structure.anchor;
        // Positive ordinary role/name acquisition remains scoped to the
        // explicitly authorized synthetic button/checkbox fixture.
        let role = session
            .fixture_scalar_role(pid, anchor.focus_generation, worker_allowed)
            .map_err(|_| ErrorCode::Stale)?;
        if !worker_allowed() {
            sink.invalidate_live(invalidation());
            return Err(ErrorCode::Protected);
        }
        let resolved = match scopes.observe_owned(anchor.into()) {
            Ok(resolved) => resolved,
            Err(error) => {
                admission.disarm();
                sink.invalidate_live(LiveInvalidation::ProviderRetired);
                return Err(error);
            }
        };
        let context = LiveContext {
            resolved,
            permission: Permission::Granted,
            sensitivity: Sensitivity::Ordinary,
            editable: Fact::Unknown,
            health: ProviderHealth::Healthy,
        };
        if published != Some(context) {
            admission.disarm();
            let result = if published.is_none() {
                sink.publish_live_contexts(ticket, &[context])
            } else {
                // No output modality or action port is enabled in this
                // qualification route. W2 fencing is still required for live use.
                admission.resynchronize_foreground(ticket, &[context])
            };
            let generation = match result {
                Ok(generation) => generation,
                Err(ErrorCode::Busy) if published.is_some() => {
                    session.wait(Duration::from_millis(10));
                    continue;
                }
                Err(error) => return Err(error),
            };
            if !worker_allowed() {
                return Err(ErrorCode::Stale);
            }
            sink.register_live_source(generation, source)?;
            if native_owner.is_none() {
                let owner = broker.register_owner(provider)?;
                let waker = session
                    .command_waker()
                    .map_err(|_| ErrorCode::NativeFailure)?;
                owner.register_command_waker(&waker)?;
                // Only a wake hint crosses to the controller. The actual
                // native owner and request ledger never move threads.
                *stop_wake.lock().map_err(|_| ErrorCode::Fault)? = Some(waker);
                native_owner = Some(owner);
            }
            published = Some(context);
            // The capture above only prepared context. The next loop obtains
            // the new original ticket and independently acquires its payload.
            continue;
        }
        if sink.publish_live_contexts(ticket, &[context])? != ticket {
            return Err(ErrorCode::Stale);
        }
        if last_sent != Some((resolved, role)) {
            let mut focus = FocusEvent::new(okur_model::element::role(role, None));
            // Reacquire bounded name on the original fixture target only.
            // No legacy snapshot, title/value or arbitrary document read.
            focus.name = Some(
                session
                    .fixture_scalar_name(pid, anchor.focus_generation, worker_allowed)
                    .map_err(|_| ErrorCode::Stale)?,
            );
            if !worker_allowed() {
                return Err(ErrorCode::Stale);
            }
            let metadata = LiveMetadata {
                schema: LIVE_VERSION,
                source,
                source_seq: sequence,
                scope: resolved.scope,
                matching: ScopeMatch::Focus,
                observed_at,
                enqueued_at: broker.now(),
                causal: None,
                target: None,
                revision: None,
                text_revision: None,
                sensitivity: Sensitivity::Ordinary,
            };
            let event = AccessibilityEvent::Focus(focus);
            let envelope = LiveEnvelope::new(ticket, metadata, event.clone())?;
            if !matches!(
                sink.send_live(envelope, &resolved, None),
                Admission::Accepted(_)
            ) {
                return Err(ErrorCode::Stale);
            }
            // Explicit fixture-only duplicate replay of the exact same
            // captured observation: verify source high-water rejection.
            let duplicate = LiveEnvelope::new(ticket, metadata, event)?;
            if sink.send_live(duplicate, &resolved, None) != Admission::Stale {
                return Err(ErrorCode::Fault);
            }
            stale_rejected = true;
            let owner = native_owner.as_ref().ok_or(ErrorCode::ProviderLost)?;
            FixtureScalarService {
                sink,
                owner,
                session,
                scopes: &scopes,
                pid,
                anchor,
                context,
                source,
                ticket,
                owner_allowed: &worker_allowed,
                revision_current: None,
                observation: None,
                notice_fence: None,
            }
            .run(&mut next_request, role)?;
            scalar_scopes += 1;
            sequence = sequence.checked_next().ok_or(ErrorCode::Fault)?;
            last_sent = Some((resolved, role));
            observed_button |= role == xa11y_core::Role::Button;
            observed_checkbox |= role == xa11y_core::Role::CheckBox;
        }
        // No shared request is expected in passive mode. Never dispatch
        // unexpected commands through a compatibility action queue.
        if let Some(owner) = &native_owner {
            match owner.pending_command_request() {
                Ok(None) | Err(ErrorCode::Busy) => {}
                Ok(Some(_)) => return Err(ErrorCode::Fault),
                Err(error) => return Err(error),
            }
        }
        if !finished && observed_button && observed_checkbox && stale_rejected {
            if scalar_scopes != 2 {
                return Err(ErrorCode::Fault);
            }
            println!(
                r#"{{"event":"typed_fixture_scalar_queries","passed":true,"scopes":{scalar_scopes},"queries":4,"cancelled_before_dispatch":2,"reservations_drained":true}}"#
            );
            println!(
                r#"{{"event":"typed_fixture_ingress","passed":true,"roles":2,"duplicate_rejected":true,"native_owner":true,"speech_disabled":true,"content_free_structure":true}}"#
            );
            finished = true;
            exit.send(ExitReason::Interrupted);
            // Keep the owner alive until the host retires C1 and stops us.
        }
        session.wait(Duration::from_millis(40));
    }
    scopes.retire();
    Ok(())
}

impl EventSource for TypedFixtureEvents {
    fn start(&mut self, sink: EventSink) -> Result<(), RuntimeError> {
        self.stop()?;
        if !crate::lab_fixture_allowed(self.pid) {
            return Err(RuntimeError::EventSource(
                "Typed fixture target not authorized".into(),
            ));
        }
        let session_id = {
            let mut next = NEXT_SESSION
                .lock()
                .map_err(|_| RuntimeError::EventSource("AX session ID unavailable".into()))?;
            let current =
                next.ok_or_else(|| RuntimeError::EventSource("AX session IDs exhausted".into()))?;
            *next = current.checked_next();
            current
        };
        self.active = Arc::new(AtomicBool::new(true));
        self.stop_wake = Arc::new(Mutex::new(None));
        let stop_wake = self.stop_wake.clone();
        let active = self.active.clone();
        let pid = self.pid;
        let exit = self.exit.clone();
        let (ready, result) = mpsc::sync_channel(1);
        self.worker = Some(std::thread::spawn(move || {
            let Ok(mut session) = ReaderSession::new() else {
                let _ = ready.send(false);
                active.store(false, Ordering::Release);
                return;
            };
            let _ = ready.send(true);
            let result = fixture_loop(
                &sink,
                &active,
                pid,
                &mut session,
                session_id,
                &exit,
                &stop_wake,
            );
            if result.is_err() && !sink.is_closed() {
                sink.fault("typed AX fixture ingress failed");
            }
            active.store(false, Ordering::Release);
        }));
        if result.recv_timeout(Duration::from_secs(2)) != Ok(true) {
            self.stop()?;
            return Err(RuntimeError::EventSource(
                "Typed AX fixture initialization failed".into(),
            ));
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<(), RuntimeError> {
        self.active.store(false, Ordering::Release);
        // Wake the existing native owner loop after retiring its local
        // stop predicate. If registration is not yet available or the
        // owner is in native IPC, the original bounded join still applies.
        let wake = self.stop_wake.try_lock().ok().and_then(|slot| slot.clone());
        if let Some(wake) = wake {
            wake.wake();
        }
        if let Some(worker) = self.worker.take() {
            let deadline = Instant::now() + Duration::from_millis(400);
            while !worker.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            if !worker.is_finished() {
                self.worker = Some(worker);
                return Err(RuntimeError::EventSource(
                    "Typed AX owner removal unconfirmed".into(),
                ));
            }
            if worker.join().is_err() {
                return Err(RuntimeError::EventSource("Typed AX owner failed".into()));
            }
            self.stop_wake = Arc::new(Mutex::new(None));
            println!(r#"{{"event":"typed_fixture_owner_join","joined":true}}"#);
        }
        Ok(())
    }

    fn is_active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
}

impl Drop for TypedFixtureEvents {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
