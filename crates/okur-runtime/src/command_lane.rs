//! Fixed command lifecycle storage, separate from accessibility ingress.
//! The admission owner must serialize this state with physical ownership publication.
//! No native input text or native handles belong in a command payload.

use std::mem::size_of;

pub const MAX_COMMANDS: usize = 64;
pub const MAX_COMMAND_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct CommandId(u64);

impl CommandId {
    pub fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TerminalOutcome {
    Completed,
    CancelledBeforeExecution,
    CancelledStale,
    CancelledStop,
    Failed,
    Unsupported,
    OutcomeUnknown,
}

/// Exact inventory, not inferred from monotonically assigned IDs (which
/// can have gaps from invisible reservations). Never reset within a session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommandAccounting {
    pub committed: u64,
    pub drained: u64,
    pub ready: usize,
    pub running: usize,
    pub terminal: usize,
}
impl CommandAccounting {
    pub fn balanced(self) -> bool {
        self.committed.checked_sub(self.drained)
            == Some((self.ready + self.running + self.terminal) as u64)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LaneError {
    Full,
    Oversized,
    Exhausted,
    InvalidTransition,
    AlreadyRegistered,
}

/// A nonterminal running record, never a fabricated cancellation. The
/// broker independently determines whether an associated request entered
/// native dispatch. Submission-in-progress can have no known ID yet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RunningPhase {
    ReducerEntered,
    SemanticExecuting,
    NativeSubmitting,
    NativeLinked {
        provider: okur_core::semantic_contract::ProviderInstanceId,
        request: okur_core::semantic_contract::RequestId,
        operation: crate::native_requests::NativeOperation,
    },
}

#[derive(Clone, Copy)]
enum Slot<T: Copy, E: Copy> {
    Vacant,
    Reserved(CommandId),
    Ready(CommandId, T),
    Running(CommandId, T, RunningPhase),
    Terminal(CommandId, T, TerminalOutcome, E),
}

/// A fixed allocation whose entire inline storage is charged at construction.
/// T is restricted to copyable structural values; callers must not use it to
/// retain external allocations. The actual production payload is separately
/// checked at its definition. Terminal slots remain occupied until consumed.
pub struct CommandLane<T: Copy, E: Copy + Default = ()> {
    slots: [Slot<T, E>; MAX_COMMANDS],
    next: u64,
    committed: u64,
    drained: u64,
}

impl<T: Copy, E: Copy + Default> CommandLane<T, E> {
    pub fn new() -> Result<Self, LaneError> {
        if size_of::<Self>() > MAX_COMMAND_BYTES {
            return Err(LaneError::Oversized);
        }
        Ok(Self {
            slots: [Slot::Vacant; MAX_COMMANDS],
            next: 1,
            committed: 0,
            drained: 0,
        })
    }

    pub fn occupied(&self) -> usize {
        self.slots
            .iter()
            .filter(|s| !matches!(s, Slot::Vacant))
            .count()
    }

    pub fn charged_bytes(&self) -> usize {
        size_of::<Self>()
    }

    /// Invisible reservation; dropping it releases the slot. No identifier
    /// reuse, even for an aborted offer. The borrow prevents another lane
    /// operation before publication or rollback.
    pub fn reserve(&mut self) -> Result<Reservation<'_, T, E>, LaneError> {
        let slot = self
            .slots
            .iter_mut()
            .find(|s| matches!(s, Slot::Vacant))
            .ok_or(LaneError::Full)?;
        let id = CommandId(self.next);
        self.next = self.next.checked_add(1).ok_or(LaneError::Exhausted)?;
        *slot = Slot::Reserved(id);
        Ok(Reservation {
            slot,
            id,
            committed: false,
            count: &mut self.committed,
        })
    }

    /// The single reducer takes committed entries in commitment order.
    /// Running entries remain charged; they cannot be taken a second time.
    pub fn take_next(&mut self) -> Option<(CommandId, T)> {
        let slot = self
            .slots
            .iter_mut()
            .filter_map(|s| match *s {
                Slot::Ready(id, _) => Some((id, s)),
                _ => None,
            })
            .min_by_key(|(id, _)| *id)?
            .1;
        if let Slot::Ready(id, payload) = *slot {
            *slot = Slot::Running(id, payload, RunningPhase::ReducerEntered);
            Some((id, payload))
        } else {
            None
        }
    }

    pub fn set_running_phase(
        &mut self,
        id: CommandId,
        next: RunningPhase,
    ) -> Result<(), LaneError> {
        let phase = self
            .slots
            .iter_mut()
            .find_map(|slot| match slot {
                Slot::Running(found, _, phase) if *found == id => Some(phase),
                _ => None,
            })
            .ok_or(LaneError::InvalidTransition)?;
        *phase = next;
        Ok(())
    }

    pub fn running_phase(&self, id: CommandId) -> Option<RunningPhase> {
        self.running()
            .find_map(|(found, _, phase)| (found == id).then_some(phase))
    }

    pub fn accounting(&self) -> CommandAccounting {
        let mut result = CommandAccounting {
            committed: self.committed,
            drained: self.drained,
            ready: 0,
            running: 0,
            terminal: 0,
        };
        for slot in &self.slots {
            match slot {
                Slot::Ready(..) => result.ready += 1,
                Slot::Running(..) => result.running += 1,
                Slot::Terminal(..) => result.terminal += 1,
                _ => {}
            }
        }
        result
    }

    pub fn running(&self) -> impl Iterator<Item = (CommandId, T, RunningPhase)> + '_ {
        self.slots.iter().filter_map(|slot| match *slot {
            Slot::Running(id, payload, phase) => Some((id, payload, phase)),
            _ => None,
        })
    }

    /// Cancel only work which has not entered the reducer. In-flight work
    /// retains accounting and must be resolved by its execution/native owner.
    pub fn cancel_ready(&mut self, mut reason: impl FnMut(&T) -> Option<TerminalOutcome>) -> usize {
        let mut cancelled = 0;
        for slot in &mut self.slots {
            if let Slot::Ready(id, payload) = *slot {
                if let Some(
                    outcome @ (TerminalOutcome::CancelledBeforeExecution
                    | TerminalOutcome::CancelledStale
                    | TerminalOutcome::CancelledStop),
                ) = reason(&payload)
                {
                    *slot = Slot::Terminal(id, payload, outcome, E::default());
                    cancelled += 1;
                }
            }
        }
        cancelled
    }

    /// The executor is responsible for selecting the honest terminal outcome,
    /// including unknown effects after a dispatched native action.
    #[cfg(test)]
    pub fn finish(&mut self, id: CommandId, outcome: TerminalOutcome) -> Result<(), LaneError> {
        self.finish_with_evidence(id, outcome, E::default())
    }

    pub fn finish_with_evidence(
        &mut self,
        id: CommandId,
        outcome: TerminalOutcome,
        evidence: E,
    ) -> Result<(), LaneError> {
        let slot = self
            .slots
            .iter_mut()
            .find(|s| matches!(s, Slot::Running(found, _, _) if *found == id))
            .ok_or(LaneError::InvalidTransition)?;
        if let Slot::Running(_, payload, _) = *slot {
            *slot = Slot::Terminal(id, payload, outcome, evidence);
            Ok(())
        } else {
            Err(LaneError::InvalidTransition)
        }
    }

    pub fn take_terminal(&mut self, id: CommandId) -> Option<(T, TerminalOutcome, E)> {
        let slot = self
            .slots
            .iter_mut()
            .find(|s| matches!(s, Slot::Terminal(found, _, _, _) if *found == id))?;
        if let Slot::Terminal(_, payload, outcome, evidence) = *slot {
            *slot = Slot::Vacant;
            self.drained += 1;
            Some((payload, outcome, evidence))
        } else {
            None
        }
    }

    /// A coordinator may drain all terminal records, including ones canceled
    /// before reducer entry, without maintaining a second unbounded ID list.
    pub fn next_terminal(&mut self) -> Option<(CommandId, T, TerminalOutcome, E)> {
        let id = self
            .slots
            .iter()
            .filter_map(|s| match *s {
                Slot::Terminal(id, _, _, _) => Some(id),
                _ => None,
            })
            .min()?;
        let (payload, outcome, evidence) = self.take_terminal(id)?;
        Some((id, payload, outcome, evidence))
    }
}

pub struct Reservation<'a, T: Copy, E: Copy> {
    slot: &'a mut Slot<T, E>,
    id: CommandId,
    committed: bool,
    count: &'a mut u64,
}

impl<T: Copy, E: Copy> Reservation<'_, T, E> {
    #[cfg(test)]
    pub fn id(&self) -> CommandId {
        self.id
    }

    /// An infallible local control transition is already semantically
    /// complete at commitment. Retain its exact identity and charge until
    /// the same reducer drains the terminal; never dequeue it as new work.
    pub fn commit_terminal(
        mut self,
        payload: T,
        outcome: TerminalOutcome,
        evidence: E,
    ) -> CommandId {
        *self.slot = Slot::Terminal(self.id, payload, outcome, evidence);
        // Bounded by the monotonic non-reused ID allocator.
        *self.count += 1;
        self.committed = true;
        self.id
    }

    /// The admission owner calls this only after authority and pairing have
    /// been validated. Publication itself is infallible.
    pub fn commit(mut self, payload: T) -> CommandId {
        *self.slot = Slot::Ready(self.id, payload);
        // Bounded by the monotonic non-reused ID allocator.
        *self.count += 1;
        self.committed = true;
        self.id
    }
}

impl<T: Copy, E: Copy> Drop for Reservation<'_, T, E> {
    fn drop(&mut self) {
        if !self.committed && matches!(*self.slot, Slot::Reserved(id) if id == self.id) {
            *self.slot = Slot::Vacant;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    trait Checked<T> {
        fn checked(self) -> Result<T, String>;
    }
    impl<T, E: std::fmt::Debug> Checked<T> for Result<T, E> {
        #[track_caller]
        fn checked(self) -> Result<T, String> {
            self.map_err(|error| format!("{}: {error:?}", std::panic::Location::caller()))
        }
    }
    impl<T> Checked<T> for Option<T> {
        #[track_caller]
        fn checked(self) -> Result<T, String> {
            let location = std::panic::Location::caller();
            self.ok_or_else(|| format!("{location}: missing test value"))
        }
    }

    #[test]
    fn aborted_reservation_is_not_executable_and_id_is_not_reused() -> Result<(), String> {
        let mut lane = CommandLane::<u64>::new().checked()?;
        let aborted = lane.reserve().checked()?.id();
        assert_eq!(lane.occupied(), 0);
        assert_eq!(lane.take_next(), None);
        let committed = lane.reserve().checked()?.commit(7);
        assert!(committed > aborted);
        assert_eq!(lane.take_next(), Some((committed, 7)));
        assert_eq!(lane.take_next(), None);
        lane.finish(committed, TerminalOutcome::Completed)
            .checked()?;
        assert!(lane.finish(committed, TerminalOutcome::Failed).is_err());
        assert_eq!(
            lane.take_terminal(committed),
            Some((7, TerminalOutcome::Completed, ()))
        );
        assert_eq!(lane.take_terminal(committed), None);
        assert_eq!(lane.occupied(), 0);
        Ok(())
    }

    #[test]
    fn saturation_includes_running_and_terminal_entries() -> Result<(), String> {
        let mut lane = CommandLane::<u64>::new().checked()?;
        for n in 0..MAX_COMMANDS {
            lane.reserve().checked()?.commit(n as u64);
        }
        assert!(matches!(lane.reserve(), Err(LaneError::Full)));
        let (first, _) = lane.take_next().checked()?;
        assert!(matches!(lane.reserve(), Err(LaneError::Full)));
        lane.finish(first, TerminalOutcome::Completed).checked()?;
        assert!(matches!(lane.reserve(), Err(LaneError::Full)));
        assert_eq!(
            lane.cancel_ready(|_| Some(TerminalOutcome::CancelledStop)),
            MAX_COMMANDS - 1
        );
        assert_eq!(lane.take_next(), None);
        let mut drained = 0;
        while lane.next_terminal().is_some() {
            drained += 1;
        }
        assert_eq!(drained, MAX_COMMANDS);
        assert_eq!(lane.occupied(), 0);
        Ok(())
    }

    #[test]
    fn oversized_inline_payload_is_rejected() -> Result<(), String> {
        assert!(matches!(
            CommandLane::<[u8; 1024]>::new(),
            Err(LaneError::Oversized)
        ));
        Ok(())
    }

    #[test]
    fn bounded_mixed_stress_preserves_exact_terminal_inventory() -> Result<(), String> {
        let mut lane = CommandLane::<u64>::new().checked()?;
        let mut committed = 0;
        let mut terminal = 0;
        for n in 0..100_000 {
            if let Ok(reservation) = lane.reserve() {
                if n % 11 != 0 {
                    reservation.commit(n);
                    committed += 1;
                }
            }
            if n % 3 == 0 {
                lane.cancel_ready(|value| {
                    (*value % 5 == 0).then_some(TerminalOutcome::CancelledStale)
                });
            }
            if let Some((id, _)) = lane.take_next() {
                lane.finish(id, TerminalOutcome::Completed).checked()?;
            }
            if n % 7 != 0 && lane.next_terminal().is_some() {
                terminal += 1;
            }
            assert!(lane.occupied() <= MAX_COMMANDS);
            assert!(lane.charged_bytes() <= MAX_COMMAND_BYTES);
        }
        lane.cancel_ready(|_| Some(TerminalOutcome::CancelledStop));
        while lane.next_terminal().is_some() {
            terminal += 1;
        }
        assert_eq!(committed, terminal);
        assert_eq!(lane.occupied(), 0);
        Ok(())
    }
}
