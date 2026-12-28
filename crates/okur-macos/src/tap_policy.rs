//! Pure key pairing rules: no raw typing, allocation or platform API calls.
#[derive(Default)]
pub struct TapPolicy {
    // Only the explicit commands can be consumed. One bit per allowlisted key.
    consumed: u16,
    // Separate bitmask for browse-mode navigation keys (cleared on mode/focus change).
    browse_consumed: u16,
}
fn slot(code: u16) -> Option<u32> {
    crate::commands::Command::from_code(code).map(|command| command as u32)
}
impl TapPolicy {
    pub fn clear(&mut self) {
        self.consumed = 0;
        self.browse_consumed = 0;
    }

    /// Pair key-down/key-up for browse-mode navigation keys when `browse_mode`
    /// or `forms_mode` (Escape only) is active. Never swallows ordinary typing.
    pub fn handle_browse(
        &mut self,
        code: u16,
        down: bool,
        repeat: bool,
        dispatch: impl FnOnce() -> bool,
    ) -> bool {
        let Some(index) = crate::commands::BrowseCommand::slot(code) else {
            return false;
        };
        let Some(mask) = 1u16.checked_shl(index) else {
            return false;
        };
        let consumed = self.browse_consumed & mask != 0;
        if !down {
            self.browse_consumed &= !mask;
            return consumed;
        }
        if repeat {
            return consumed;
        }
        if consumed {
            self.browse_consumed &= !mask;
            return false;
        }
        let accepted = dispatch();
        if accepted {
            self.browse_consumed |= mask;
        } else {
            self.browse_consumed &= !mask;
        }
        accepted
    }

    /// Returns true only for an accepted command or its corresponding up/repeat.
    /// Passive editing keys may be dispatched, but can never be suppressed.
    pub fn handle(
        &mut self,
        code: u16,
        down: bool,
        repeat: bool,
        dispatch: impl FnOnce() -> bool,
    ) -> bool {
        let Some(index) = slot(code) else {
            if down && matches!(code, 123 | 124 | 125 | 126 | 51 | 117) {
                let _ = dispatch();
            }
            return false;
        };
        let Some(mask) = 1u16.checked_shl(index) else {
            return false;
        };
        let consumed = self.consumed & mask != 0;
        if !down {
            self.consumed &= !mask;
            return consumed;
        }
        if repeat {
            return consumed;
        }
        if consumed {
            // Another non-repeat down with the same code is ambiguous (e.g.
            // two physical keyboards). Prefer passing it and retiring the
            // old pair rather than swallowing another user's ordinary key.
            self.consumed &= !mask;
            return false;
        }
        let accepted = dispatch();
        if accepted {
            self.consumed |= mask;
        } else {
            self.consumed &= !mask;
        }
        accepted
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn no_dispatch(policy: &mut TapPolicy, code: u16, down: bool, repeat: bool) -> bool {
        let mut called = false;
        let consumed = policy.handle(code, down, repeat, || {
            called = true;
            false
        });
        assert!(!called, "unexpected legacy dispatch");
        consumed
    }
    #[test]
    fn rejected_key_and_repeat_pass_through() {
        let mut p = TapPolicy::default();
        assert!(!p.handle(48, true, false, || false));
        assert!(!no_dispatch(&mut p, 48, true, true));
        assert!(!no_dispatch(&mut p, 48, false, false));
    }
    #[test]
    fn accepted_command_consumes_only_its_pair() {
        let mut p = TapPolicy::default();
        assert!(p.handle(48, true, false, || true));
        assert!(no_dispatch(&mut p, 48, true, true));
        assert!(!no_dispatch(&mut p, 17, false, false));
        assert!(no_dispatch(&mut p, 48, false, false));
        assert!(!no_dispatch(&mut p, 48, false, false));
    }
    #[test]
    fn ambiguous_duplicate_down_fails_open_without_redispatch() {
        let mut p = TapPolicy::default();
        assert!(p.handle(48, true, false, || true));
        assert!(!no_dispatch(&mut p, 48, true, false));
        assert!(!no_dispatch(&mut p, 48, true, true));
        assert!(!no_dispatch(&mut p, 48, false, false));
        assert!(!no_dispatch(&mut p, 48, false, false));
    }

    #[test]
    fn ordinary_typing_never_dispatches_and_passive_never_consumes() {
        let mut p = TapPolicy::default();
        for code in [2, 3, 4, 6, 7, 8, 9, 12, 13, 14, 15, 16, 18, 42, 65535] {
            assert!(!no_dispatch(&mut p, code, true, false));
        }
        for code in [123, 124, 125, 126, 51, 117] {
            let mut called = false;
            assert!(!p.handle(code, true, false, || {
                called = true;
                true
            }));
            assert!(called);
            assert!(!no_dispatch(&mut p, code, false, false));
        }
    }
    #[test]
    fn secure_transition_clears_every_consumed_key() {
        let mut p = TapPolicy::default();
        let codes = [48, 17, 49, 53, 43, 40, 34, 35, 1, 0, 11];
        for code in codes {
            assert!(p.handle(code, true, false, || true));
        }
        p.clear();
        for code in codes {
            assert!(!no_dispatch(&mut p, code, false, false));
        }
    }
}
