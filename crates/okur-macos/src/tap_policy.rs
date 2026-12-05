//! Pure key pairing rules: no raw typing, allocation or platform API calls.
#[derive(Default)]
pub(crate) struct TapPolicy {
    // Only the explicit commands can be consumed. One bit per allowlisted key.
    consumed: u16,
}
fn slot(code: u16) -> Option<u32> {
    crate::commands::Command::from_code(code).map(|command| command as u32)
}
impl TapPolicy {
    pub fn clear(&mut self) {
        self.consumed = 0;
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
    #[test]
    fn rejected_key_and_repeat_pass_through() {
        let mut p = TapPolicy::default();
        assert!(!p.handle(48, true, false, || false));
        assert!(!p.handle(48, true, true, || panic!("repeat must not dispatch")));
        assert!(!p.handle(48, false, false, || panic!("up must not dispatch")));
    }
    #[test]
    fn accepted_command_consumes_only_its_pair() {
        let mut p = TapPolicy::default();
        assert!(p.handle(48, true, false, || true));
        assert!(p.handle(48, true, true, || panic!("repeat must not dispatch")));
        assert!(!p.handle(17, false, false, || panic!("unpaired up")));
        assert!(p.handle(48, false, false, || panic!("up must not dispatch")));
        assert!(!p.handle(48, false, false, || panic!("second up")));
    }
    #[test]
    fn ambiguous_duplicate_down_fails_open_without_redispatch() {
        let mut p = TapPolicy::default();
        assert!(p.handle(48, true, false, || true));
        assert!(!p.handle(48, true, false, || panic!("duplicate down")));
        assert!(!p.handle(48, true, true, || panic!("repeat")));
        assert!(!p.handle(48, false, false, || panic!("up")));
        assert!(!p.handle(48, false, false, || panic!("duplicate up")));
    }

    #[test]
    fn ordinary_typing_never_dispatches_and_passive_never_consumes() {
        let mut p = TapPolicy::default();
        for code in [2, 3, 4, 6, 7, 8, 9, 12, 13, 14, 15, 16, 18, 42, 65535] {
            assert!(!p.handle(code, true, false, || panic!("not allowlisted")));
        }
        for code in [123, 124, 125, 126, 51, 117] {
            let mut called = false;
            assert!(!p.handle(code, true, false, || {
                called = true;
                true
            }));
            assert!(called);
            assert!(!p.handle(code, false, false, || panic!("passive up")));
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
            assert!(!p.handle(code, false, false, || panic!("cleared up")));
        }
    }
}
