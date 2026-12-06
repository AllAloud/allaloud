//! Owner-local translation of independently revalidated AX structural anchors.
//! Neither a native PID nor a native generation number becomes a C0 identity.
//! This is focus-scope evidence only, not an activation witness, provider lease,
//! object revision, sensitivity proof or authorization for native actions.
use okur_core::semantic_contract::{
    ErrorCode, FocusGeneration, ProcessIncarnation, ProviderInstanceId, Scope, ScopeState,
    SessionId, SourceId, SourceRef, WindowIncarnation,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ObservedAnchor {
    pub process_generation: u64,
    pub window_generation: u64,
    pub focus_generation: u64,
}

#[cfg(target_os = "macos")]
impl From<xa11y_macos::ReaderAnchor> for ObservedAnchor {
    fn from(anchor: xa11y_macos::ReaderAnchor) -> Self {
        Self {
            process_generation: anchor.process_generation,
            window_generation: anchor.window_generation,
            focus_generation: anchor.focus_generation,
        }
    }
}

/// Construct on the actual AX owner. One tracker per issued provider
/// incarnation. A retired tracker cannot mint another scope.
pub struct FocusScope {
    session: SessionId,
    provider: ProviderInstanceId,
    current: Option<(ObservedAnchor, ScopeState)>,
    retired: bool,
    // Scope translation belongs to the same non-Send native AX owner.
    _owner_thread: std::marker::PhantomData<std::rc::Rc<()>>,
}

impl FocusScope {
    pub fn new(session: SessionId, provider: ProviderInstanceId) -> Self {
        Self {
            session,
            provider,
            current: None,
            retired: false,
            _owner_thread: std::marker::PhantomData,
        }
    }

    pub fn source(&self) -> SourceRef {
        SourceRef {
            session: self.session,
            provider: Some(self.provider),
            source: SourceId::FIRST,
        }
    }

    /// Verify an original capture without observing or minting a newer
    /// scope. A different anchor, retired owner or older scope is stale.
    pub fn matches_original(&self, anchor: ObservedAnchor, state: ScopeState) -> bool {
        !self.retired && self.current == Some((anchor, state))
    }

    /// A provider incarnation cannot authorize its replacement. The owner
    /// must retire and register a new provider after a process transition.
    /// Keep the historical structural translator separate from this live
    /// owner entrypoint; no automatic recovery or provider-ID reuse.
    pub fn observe_owned(&mut self, anchor: ObservedAnchor) -> Result<ScopeState, ErrorCode> {
        if self
            .current
            .is_some_and(|(old, _)| old.process_generation != anchor.process_generation)
        {
            self.retire();
            return Err(ErrorCode::ProviderLost);
        }
        self.observe(anchor)
    }

    pub fn retire(&mut self) {
        self.retired = true;
        self.current = None;
    }

    /// Compare only owner-local observations, then issue checked opaque IDs.
    /// Repeated observation of an unchanged native anchor is idempotent.
    /// Missing or regressing native evidence permanently retires this tracker.
    pub fn observe(&mut self, anchor: ObservedAnchor) -> Result<ScopeState, ErrorCode> {
        if self.retired {
            return Err(ErrorCode::ProviderLost);
        }
        let next = self.resolve(anchor);
        match next {
            Ok(state) => {
                self.current = Some((anchor, state));
                Ok(state)
            }
            Err(error) => {
                self.retire();
                Err(error)
            }
        }
    }

    fn resolve(&self, anchor: ObservedAnchor) -> Result<ScopeState, ErrorCode> {
        if anchor.process_generation == 0
            || anchor.window_generation == 0
            || anchor.focus_generation == 0
        {
            return Err(ErrorCode::Stale);
        }
        let (process, window, focus) = match self.current {
            None => (
                ProcessIncarnation::FIRST,
                WindowIncarnation::FIRST,
                FocusGeneration::FIRST,
            ),
            Some((old, state)) => {
                if anchor.process_generation < old.process_generation
                    || anchor.window_generation < old.window_generation
                    || anchor.focus_generation < old.focus_generation
                {
                    return Err(ErrorCode::Stale);
                }
                let mut process = state.scope.process.ok_or(ErrorCode::Fault)?;
                let mut window = state.scope.window.ok_or(ErrorCode::Fault)?;
                let mut focus = state.scope.focus.ok_or(ErrorCode::Fault)?;
                let process_changed = anchor.process_generation != old.process_generation;
                let window_changed =
                    process_changed || anchor.window_generation != old.window_generation;
                let focus_changed =
                    window_changed || anchor.focus_generation != old.focus_generation;
                if process_changed {
                    process = process.checked_next().ok_or(ErrorCode::Fault)?;
                }
                if window_changed {
                    window = window.checked_next().ok_or(ErrorCode::Fault)?;
                }
                if focus_changed {
                    focus = focus.checked_next().ok_or(ErrorCode::Fault)?;
                }
                (process, window, focus)
            }
        };
        Ok(ScopeState {
            scope: Scope {
                provider: Some(self.provider),
                process: Some(process),
                window: Some(window),
                focus: Some(focus),
                ..Scope::session(self.session)
            },
            // No independently verified object or revision semantics yet.
            object: None,
            revision: None,
            text_revision: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use okur_core::semantic_contract::ScopeMatch;

    fn anchor(p: u64, w: u64, f: u64) -> ObservedAnchor {
        ObservedAnchor {
            process_generation: p,
            window_generation: w,
            focus_generation: f,
        }
    }

    #[test]
    fn scope_issues_opaque_ids_and_preserves_unchanged_anchor() -> Result<(), ErrorCode> {
        let mut tracker = FocusScope::new(SessionId::FIRST, ProviderInstanceId::FIRST);
        let first = tracker.observe(anchor(78, 190, 302))?;
        assert_eq!(first.scope.process, Some(ProcessIncarnation::FIRST));
        assert_eq!(first.scope.window, Some(WindowIncarnation::FIRST));
        assert_eq!(first.scope.focus, Some(FocusGeneration::FIRST));
        assert_eq!(first.object, None);
        assert_eq!(first.revision, None);
        assert_eq!(first.text_revision, None);
        assert_eq!(tracker.observe(anchor(78, 190, 302))?, first);
        let next = tracker.observe(anchor(78, 190, 303))?;
        assert!(first.scope.matches(next.scope, ScopeMatch::Window));
        assert!(!first.scope.matches(next.scope, ScopeMatch::Focus));
        let window = tracker.observe(anchor(78, 191, 303))?;
        assert!(next.scope.matches(window.scope, ScopeMatch::Process));
        assert!(!next.scope.matches(window.scope, ScopeMatch::Window));
        let process = tracker.observe(anchor(79, 192, 304))?;
        assert!(!window.scope.matches(process.scope, ScopeMatch::Process));
        Ok(())
    }

    #[test]
    fn owner_rejects_original_scope_after_focus_or_process_transition() -> Result<(), ErrorCode> {
        let mut tracker = FocusScope::new(SessionId::FIRST, ProviderInstanceId::FIRST);
        let a = anchor(7, 8, 9);
        let b = anchor(7, 8, 10);
        let old = tracker.observe_owned(a)?;
        assert!(tracker.matches_original(a, old));
        let new = tracker.observe_owned(b)?;
        assert!(!tracker.matches_original(a, old));
        assert!(tracker.matches_original(b, new));
        assert_eq!(
            tracker.observe_owned(anchor(8, 9, 11)),
            Err(ErrorCode::ProviderLost)
        );
        assert!(!tracker.matches_original(b, new));
        assert_eq!(tracker.observe_owned(b), Err(ErrorCode::ProviderLost));
        Ok(())
    }

    #[test]
    fn stale_or_missing_native_anchor_cannot_be_reused() -> Result<(), ErrorCode> {
        let mut tracker = FocusScope::new(SessionId::FIRST, ProviderInstanceId::FIRST);
        tracker.observe(anchor(3, 4, 5))?;
        assert_eq!(tracker.observe(anchor(3, 4, 4)), Err(ErrorCode::Stale));
        assert_eq!(
            tracker.observe(anchor(4, 5, 6)),
            Err(ErrorCode::ProviderLost)
        );
        let mut missing = FocusScope::new(SessionId::FIRST, ProviderInstanceId::FIRST);
        assert_eq!(missing.observe(anchor(1, 0, 1)), Err(ErrorCode::Stale));
        assert_eq!(
            missing.observe(anchor(1, 1, 1)),
            Err(ErrorCode::ProviderLost)
        );
        Ok(())
    }

    #[test]
    fn retired_provider_scope_never_matches_fresh_provider() -> Result<(), ErrorCode> {
        let provider = ProviderInstanceId::FIRST;
        let mut old = FocusScope::new(SessionId::FIRST, provider);
        let first = old.observe(anchor(1, 1, 1))?;
        old.retire();
        assert_eq!(old.observe(anchor(2, 2, 2)), Err(ErrorCode::ProviderLost));
        let mut new = FocusScope::new(
            SessionId::FIRST,
            provider.checked_next().ok_or(ErrorCode::Fault)?,
        );
        let second = new.observe(anchor(2, 2, 2))?;
        assert!(!first.scope.matches(second.scope, ScopeMatch::Provider));
        assert_ne!(old.source(), new.source());
        Ok(())
    }
}
