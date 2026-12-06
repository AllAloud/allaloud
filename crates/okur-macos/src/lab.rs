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

/// Independent expected UTF-16 units for the synthetic AppKit document.
/// No complete document allocation, normalization, or shared coverage authority.
pub const DOCUMENT_FIXTURE_UNITS: usize = 1_100_000;

pub fn document_fixture_matches(start: usize, units: usize, text: &str) -> bool {
    let Some(end) = start.checked_add(units) else {
        return false;
    };
    if end > DOCUMENT_FIXTURE_UNITS || text.encode_utf16().count() != units {
        return false;
    }
    let middle = [0x0041, 0xd83d, 0xde00, 0x0065, 0x0301, 0x05d0, 0x05d1];
    text.encode_utf16().enumerate().all(|(i, unit)| {
        let offset = start + i;
        let expected = if offset < 5 {
            b"BEGIN".get(offset).map(|v| u16::from(*v))
        } else if (550000..550007).contains(&offset) {
            middle.get(offset - 550000).copied()
        } else if offset >= DOCUMENT_FIXTURE_UNITS - 3 {
            b"END"
                .get(offset - (DOCUMENT_FIXTURE_UNITS - 3))
                .map(|v| u16::from(*v))
        } else {
            Some(u16::from(b'x'))
        };
        expected == Some(unit)
    })
}

#[cfg(test)]
mod document_fixture_tests {
    use super::*;

    #[test]
    fn document_oracle_requires_exact_units_and_original_offsets() {
        assert!(document_fixture_matches(0, 5, "BEGIN"));
        assert!(document_fixture_matches(550000, 7, "A😀e\u{301}אב"));
        assert!(document_fixture_matches(550003, 2, "e\u{301}"));
        assert!(document_fixture_matches(550004, 1, "\u{301}"));
        assert!(document_fixture_matches(
            DOCUMENT_FIXTURE_UNITS - 3,
            3,
            "END"
        ));
        assert!(!document_fixture_matches(0, 5, "AFTER"));
        assert!(!document_fixture_matches(550000, 6, "A😀éאב"));
        assert!(!document_fixture_matches(550001, 1, "\u{fffd}"));
        assert!(!document_fixture_matches(usize::MAX, 2, "xx"));
        assert!(!document_fixture_matches(DOCUMENT_FIXTURE_UNITS, 1, "x"));
        assert!(!document_fixture_matches(5, 5, "xxxx"));
    }
}
