//! Pure key pairing rules: no raw typing, allocation or platform API calls.
//! Strictly guarantees:
//! - Only allowlisted accepted chords or active browse keys can be consumed,
//!   and their key-up/auto-repeat always pair cleanly.
//! - Ordinary typing and passive edit keys NEVER consume (always pass through).
#[derive(Default)]
pub struct TapPolicy {
    // Only the explicit commands can be consumed. One bit per allowlisted key.
    consumed: u64,
    // Separate bitmask for browse-mode navigation keys (cleared on mode/focus change).
    browse_consumed: u64,
}

fn slot(code: u16) -> Option<u32> {
    crate::commands::Command::from_code(code).map(|command| command as u32)
}

impl TapPolicy {
    pub fn clear(&mut self) {
        self.consumed = 0;
        self.browse_consumed = 0;
    }

    pub fn is_command_consumed(&self, code: u16) -> bool {
        slot(code)
            .and_then(|i| 1u64.checked_shl(i))
            .is_some_and(|mask| self.consumed & mask != 0)
    }

    pub fn is_browse_consumed(&self, code: u16) -> bool {
        crate::commands::BrowseCommand::slot(code)
            .and_then(|i| 1u64.checked_shl(i))
            .is_some_and(|mask| self.browse_consumed & mask != 0)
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
        let Some(mask) = 1u64.checked_shl(index) else {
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
    /// Passive editing and ordinary typing keys may be observed via `dispatch`,
    /// but are NEVER consumed.
    pub fn handle(
        &mut self,
        code: u16,
        down: bool,
        repeat: bool,
        dispatch: impl FnOnce() -> bool,
    ) -> bool {
        let Some(index) = slot(code) else {
            if down
                && matches!(
                    code,
                    123 | 124 | 125 | 126 | 51 | 117 | 115 | 119 | 116 | 121 | 36
                )
            {
                let _ = dispatch();
            }
            return false;
        };
        let Some(mask) = 1u64.checked_shl(index) else {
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
        assert!(!called, "unexpected dispatch");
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
        assert!(p.is_command_consumed(48));
        assert!(no_dispatch(&mut p, 48, true, true));
        assert!(!no_dispatch(&mut p, 17, false, false));
        assert!(no_dispatch(&mut p, 48, false, false));
        assert!(!p.is_command_consumed(48));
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
    fn ordinary_typing_and_passive_edits_never_consume() {
        let mut p = TapPolicy::default();
        for code in [7, 8, 12, 13, 15, 16, 18, 19, 42, 65535] {
            assert!(!no_dispatch(&mut p, code, true, false));
        }
        // Command keys rejected by dispatch (e.g. bare 'E', 'F', 'J', 'U' without chord) pass through.
        for code in [14, 3, 38, 32] {
            assert!(!p.handle(code, true, false, || false));
            assert!(!no_dispatch(&mut p, code, false, false));
        }
        // All passive navigation/edit keys pass through (return false).
        for code in [115, 119, 116, 121, 117] {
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
        let codes = [
            48, 17, 49, 53, 43, 40, 34, 35, 1, 0, 11, 123, 124, 125, 126, 45, 9, 31, 36, 51, 4, 6,
            30, 33, 2, 5, 14, 3, 38, 32,
        ];
        for code in codes {
            assert!(p.handle(code, true, false, || true));
        }
        p.clear();
        for code in codes {
            assert!(!no_dispatch(&mut p, code, false, false));
        }
    }
}
