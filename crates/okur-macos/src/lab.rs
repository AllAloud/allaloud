//! Portable acceptance evidence for the independently authored native fixture.
use xa11y_core::{Role, Toggled};

#[derive(Default)]
pub struct FixtureEvidence {
    pub button: bool,
    pub checkbox_off: bool,
    pub checkbox_on: bool,
    pub secure: bool,
    pub caret_start: bool,
    pub caret_word: bool,
    pub selected_word: bool,
    pub selected_emoji: bool,
    pub selected_rtl: bool,
    pub privacy_violation: bool,
}

impl FixtureEvidence {
    pub fn observe_focus(
        &mut self,
        role: Role,
        checked: Option<Toggled>,
        secure: bool,
        has_content: bool,
    ) {
        if secure {
            self.secure = true;
            self.privacy_violation |= has_content;
            return;
        }
        self.button |= role == Role::Button;
        if role == Role::CheckBox {
            self.checkbox_off |= checked == Some(Toggled::Off);
            self.checkbox_on |= checked == Some(Toggled::On);
        }
    }
    pub fn observe_caret(&mut self, caret: usize, selection: Option<(usize, usize)>) {
        self.caret_start |= caret == 0 && selection.is_none();
        self.caret_word |= caret == 6 && selection.is_none();
        self.selected_word |= selection == Some((6, 10));
    }
    /// Check actual selected synthetic text, not only the offset.
    pub fn observe_selected_text(&mut self, text: &str, selection: Option<(usize, usize)>) {
        let Some((start, end)) = selection else {
            return;
        };
        if let Some(length) = end.checked_sub(start) {
            let selected: String = text.chars().skip(start).take(length).collect();
            self.selected_emoji |= selected == "\u{1f600}";
            self.selected_rtl |= selected == "\u{5d0}\u{5d1}\u{5d2}";
        }
    }
    pub fn passed(&self) -> bool {
        self.button
            && self.checkbox_off
            && self.checkbox_on
            && self.secure
            && self.caret_start
            && self.caret_word
            && self.selected_word
            && self.selected_emoji
            && self.selected_rtl
            && !self.privacy_violation
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_observation_is_not_acceptance() {
        let mut evidence = FixtureEvidence::default();
        evidence.observe_focus(Role::Button, None, false, true);
        assert!(!evidence.passed());
        evidence.observe_focus(Role::CheckBox, Some(Toggled::Off), false, true);
        evidence.observe_focus(Role::CheckBox, Some(Toggled::On), false, true);
        evidence.observe_focus(Role::TextField, None, true, false);
        evidence.observe_caret(0, None);
        evidence.observe_caret(6, None);
        assert!(!evidence.passed());
        evidence.observe_caret(10, Some((6, 10)));
        assert!(!evidence.passed());
        evidence.observe_selected_text("A\u{1f600}e\u{301} \u{5d0}\u{5d1}\u{5d2}", Some((1, 2)));
        assert!(!evidence.passed());
        evidence.observe_selected_text("A\u{1f600}e\u{301} \u{5d0}\u{5d1}\u{5d2}", Some((5, 8)));
        assert!(evidence.passed());
        evidence.observe_focus(Role::TextField, None, true, true);
        assert!(!evidence.passed());
    }
}
