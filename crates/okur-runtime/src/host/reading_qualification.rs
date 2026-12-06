//! Modeled input for the explicitly selected native reading fixture.
//! No native hook, injected OS key, synthetic eligibility, W2 health,
//! provider acquisition, second reducer or input thread. The actual
//! native owner must independently establish current original authority
//! and publish eligibility before calling this one-shot fixture gesture.
use crate::command_admission::{
    CommandId, Composition, InputDecision, InputOrigin, InputOwner, KeySide, NativeAuthority,
    NativeInput, NativeWitness, PhysicalKey, SystemGesture,
};
use crate::hook::SharedHookMode;
use crate::{HookCallback, KeyboardHook, RuntimeError};
use okur_core::input::{Key, KeyEvent, Modifiers};
use okur_core::semantic_contract::ErrorCode;
use std::sync::{Arc, Mutex, TryLockError};

enum State {
    BeforeStart,
    Active {
        owner: Box<InputOwner>,
        attempted: bool,
    },
    Stopped,
}

/// A non-intercepting hook and its single modeled gesture handle.
/// Construct only for a private, explicitly selected qualification
/// platform. Ordinary platform keyboard hooks remain unchanged.
#[derive(Clone)]
pub struct ControlledReadingInput(Arc<Mutex<State>>);

struct ControlledHook(ControlledReadingInput);

impl ControlledReadingInput {
    pub fn pair() -> (Box<dyn KeyboardHook>, Self) {
        let input = Self(Arc::new(Mutex::new(State::BeforeStart)));
        (Box::new(ControlledHook(input.clone())), input)
    }

    /// Model one complete Insert+Down chord through the actual host's
    /// exclusive input owner. The caller supplies an independently
    /// observed witness and composition state, never a cached focus or
    /// guessed usable output. This is not a physical suppression receipt.
    /// A Busy lock before offering is retryable; once any modeled down
    /// has been offered, no retry is permitted, even on refusal.
    pub fn offer_say_all(
        &self,
        witness: NativeWitness,
        composition: Composition,
    ) -> Result<CommandId, ErrorCode> {
        if composition != Composition::Idle {
            return Err(ErrorCode::Unsupported);
        }
        let mut state = self.0.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => ErrorCode::Busy,
            TryLockError::Poisoned(_) => ErrorCode::Fault,
        })?;
        let (owner, attempted) = match &mut *state {
            State::BeforeStart => return Err(ErrorCode::Busy),
            State::Stopped => return Err(ErrorCode::Stale),
            State::Active { owner, attempted } => (owner, attempted),
        };
        if *attempted || owner.held_owned() != 0 {
            return Err(ErrorCode::Stale);
        }
        *attempted = true;
        let input = |key, code, down| NativeInput {
            physical: PhysicalKey {
                device: Some(1),
                code,
                side: KeySide::Unspecified,
            },
            logical: KeyEvent::new(key, Modifiers::none(), down),
            authority: NativeAuthority::Current(witness),
            origin: InputOrigin::Physical,
            system: SystemGesture::Eligible,
            composition,
            context_transition: false,
            modifier_local: true,
        };
        let InputDecision::ConsumeLocal(modifier) = owner.offer(&input(Key::Insert, 50, true))
        else {
            // Even a passed modeled down must get its original modeled up.
            let _ = owner.offer(&input(Key::Insert, 50, false));
            owner.emergency_stop();
            return Err(ErrorCode::Stale);
        };
        let mut down = input(Key::DownArrow, 1, true);
        down.logical.modifiers.insert = true;
        let decision = owner.offer(&down);
        let up = owner.offer(&input(Key::DownArrow, 1, false));
        let modifier_up = owner.offer(&input(Key::Insert, 50, false));
        if let InputDecision::ConsumeCommand { command, pair } = decision {
            if up == InputDecision::ConsumeLocal(pair)
                && modifier_up == InputDecision::ConsumeLocal(modifier)
                && owner.held_owned() == 0
            {
                return Ok(command);
            }
        }
        // A partial commitment cannot be reissued. Retire the actual
        // lane and leave terminal classification to its sole reducer.
        owner.emergency_stop();
        Err(ErrorCode::Fault)
    }
}

impl KeyboardHook for ControlledHook {
    fn start(&mut self, _: HookCallback) -> Result<(), RuntimeError> {
        Err(RuntimeError::Hook(
            "modeled reading requires explicit typed host".into(),
        ))
    }

    fn shared_hook_mode(&self) -> SharedHookMode {
        SharedHookMode::TypedFocus
    }

    fn start_shared(&mut self, owner: InputOwner) -> Result<(), RuntimeError> {
        let mut state = self
            .0
             .0
            .lock()
            .map_err(|_| RuntimeError::Hook("modeled owner poisoned".into()))?;
        if !matches!(*state, State::BeforeStart) {
            return Err(RuntimeError::Hook("modeled owner already started".into()));
        }
        *state = State::Active {
            owner: Box::new(owner),
            attempted: false,
        };
        Ok(())
    }

    fn stop(&mut self) -> Result<(), RuntimeError> {
        let mut state = self
            .0
             .0
            .lock()
            .map_err(|_| RuntimeError::Hook("modeled owner poisoned".into()))?;
        *state = State::Stopped;
        Ok(())
    }

    fn is_active(&self) -> bool {
        self.0
             .0
            .lock()
            .is_ok_and(|state| matches!(*state, State::Active { .. }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_admission::{
        CommandAdmission, Eligibility, OutputAvailability, ReaderMode, TerminalOutcome,
    };
    use crate::command_profile::CommandProfile;
    use crate::events::{LiveContext, ProviderHealth};
    use crate::host::SharedFocusOutput;
    use crate::speech::output_port::{FocusOutput, HealthEvidence, Route};
    use crate::EventSink;
    use okur_core::command::Command;
    use okur_core::semantic_contract::*;
    use okur_core::settings::KeyboardSettings;
    use std::time::Instant;

    // The test needs one actual registered lane, not two additional
    // complete fixtures just to obtain Copy context facts. Keep the large
    // fixed input inventory's by-value startup in a separate stack frame;
    // the production hook retains it boxed. No stack-limit change.
    #[inline(never)]
    fn start_modeled_hook(
        hook: &mut dyn KeyboardHook,
        admission: &CommandAdmission,
    ) -> Result<(), String> {
        hook.start_shared(
            admission
                .claim_input_owner()
                .map_err(|e| format!("{e:?}"))?,
        )
        .map_err(|e| e.to_string())
    }

    #[test]
    fn modeled_gesture_is_exactly_one_actual_reducer_commit() -> Result<(), String> {
        // Controlled fixture facts, not native authority or output evidence.
        let scope = Scope {
            provider: Some(ProviderInstanceId::FIRST),
            process: Some(ProcessIncarnation::FIRST),
            window: Some(WindowIncarnation::FIRST),
            root: Some(RootIncarnation::FIRST),
            document: Some(DocumentGeneration::FIRST),
            focus: Some(FocusGeneration::FIRST),
            ..Scope::session(SessionId::FIRST)
        };
        let target = ObjectRef {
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
                object: Some(target),
                revision: Some(RevisionRef {
                    object: target,
                    revision: Revision::FIRST,
                }),
                text_revision: None,
            },
            permission: Permission::Granted,
            sensitivity: Sensitivity::Ordinary,
            editable: Fact::Known(false),
            health: ProviderHealth::Healthy,
        };
        let (sink, _rx) = EventSink::bounded(8, || {});
        let generation = sink
            .publish_live_contexts(0, &[context])
            .map_err(|e| format!("{e:?}"))?;
        sink.register_live_source(
            generation,
            SourceRef {
                session: scope.session,
                provider: scope.provider,
                source: SourceId::FIRST,
            },
        )
        .map_err(|e| format!("{e:?}"))?;
        let profile = CommandProfile::inherited(1, KeyboardSettings::default())
            .map_err(|e| format!("{e:?}"))?;
        let admission = CommandAdmission::new_typed_reading(sink.clone(), profile)
            .map_err(|e| format!("{e:?}"))?;
        let native = sink
            .native_broker()
            .register_owner(ProviderInstanceId::FIRST)
            .map_err(|e| format!("{e:?}"))?;
        native
            .register_command_waker(std::task::Waker::noop())
            .map_err(|e| format!("{e:?}"))?;
        let (mut output, connection) = FocusOutput::new(
            scope.session,
            Route {
                backend_revision: 1,
                settings_revision: 1,
            },
        );
        output.attach(&admission).map_err(|e| e.to_string())?;
        let port = connection.port().ok_or("missing port")?;
        let ticket = port.health_ticket().map_err(|e| e.to_string())?;
        port.report_health(
            ticket,
            HealthEvidence::SelectedUsable {
                observed_at: Instant::now(),
            },
        )
        .map_err(|e| e.to_string())?;
        let (mut hook, input) = ControlledReadingInput::pair();
        let witness = NativeWitness {
            input_epoch: 1,
            layout_revision: 1,
            scope,
        };
        assert_eq!(
            input.offer_say_all(witness, Composition::Idle),
            Err(ErrorCode::Busy)
        );
        start_modeled_hook(hook.as_mut(), &admission)?;
        let mut reducer = admission.claim_reducer().map_err(|e| format!("{e:?}"))?;
        let lease = sink
            .live_lease(ProviderInstanceId::FIRST)
            .ok_or("missing lease")?;
        let expires_at = lease
            .expires_at
            .min(port.health_deadline().map_err(|e| e.to_string())?);
        admission.publish_fixture_readiness(generation, true);
        let preparation = admission.begin_prepare().map_err(|e| format!("{e:?}"))?;
        admission
            .publish(
                preparation,
                Eligibility {
                    observed_at: Instant::now(),
                    lease,
                    expires_at,
                    document_epoch: sink.document_epoch().current(),
                    mode: ReaderMode::BrowseDocument,
                    native: witness,
                    composition: Composition::Idle,
                    output: OutputAvailability::Usable,
                    focus_read_supported: false,
                    native_activate_supported: false,
                },
            )
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(
            input.offer_say_all(witness, Composition::Unknown),
            Err(ErrorCode::Unsupported)
        );
        let id = input
            .offer_say_all(witness, Composition::Idle)
            .map_err(|e| e.to_string())?;
        assert_eq!(
            input.offer_say_all(witness, Composition::Idle),
            Err(ErrorCode::Stale)
        );
        let work = reducer.take_next().ok_or("missing actual command")?;
        assert_eq!(work.id(), id);
        assert_eq!(work.intent().command, &Command::SayAll);
        assert!(reducer.take_next().is_none());
        work.finish(TerminalOutcome::CancelledBeforeExecution)
            .map_err(|e| format!("{e:?}"))?;
        let terminal = reducer.take_terminal().ok_or("missing actual terminal")?;
        assert_eq!(terminal.id, id);
        assert_eq!(terminal.outcome, TerminalOutcome::CancelledBeforeExecution);
        assert!(reducer.take_terminal().is_none());
        assert!(admission.accounting().balanced());
        hook.stop().map_err(|e| e.to_string())?;
        assert!(!hook.is_active());
        assert_eq!(
            input.offer_say_all(witness, Composition::Idle),
            Err(ErrorCode::Stale)
        );
        Ok(())
    }
}
