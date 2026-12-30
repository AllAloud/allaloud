//! Hermetic end-to-end fixture semantics: the same shared engine commands as
//! the reader, with an explicitly immutable synthetic input and bounded speech
//! output. This is not a generic desktop-to-speech path.
use crate::commands::Command;
use crate::text::context;
use allaloud_core::engine::AppMode;
use allaloud_core::event::{AccessibilityEvent, FocusEvent, TextContext};
use allaloud_core::speech::SpeechOutput;
use allaloud_core::{AomNode, Role, ScreenReaderEngine, VirtualBuffer, VirtualCursor};
use std::sync::{Arc, Mutex};

pub const FIXTURE_TEXT: &str = "Alpha beta.\nA😀e\u{0301} אב";
pub const FIXTURE_TITLE: &str = "AllAloud synthetic validation";
pub const FIXTURE_LABEL: &str = "Synthetic text document";
const FIXTURE_CARET: usize = 6;
const MAX_UTTERANCE_BYTES: usize = 256;
const MAX_PARTS: usize = 8;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlanError {
    WrongFixture,
    InvalidCommand,
    OutputUnavailable,
    OutputMismatch,
}

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Captured>>);

#[derive(Default)]
struct Captured {
    parts: Vec<String>,
    failed: bool,
}

impl SpeechOutput for Capture {
    fn speak(&mut self, text: &str, _interrupt: bool) {
        if let Ok(mut out) = self.0.lock() {
            if text.len() > MAX_UTTERANCE_BYTES || out.parts.len() >= MAX_PARTS {
                out.failed = true;
            } else {
                out.parts.push(text.to_owned());
            }
        }
    }
    fn stop(&mut self) {}
}

impl Capture {
    fn take(&self) -> Result<String, PlanError> {
        let mut out = self.0.lock().map_err(|_| PlanError::OutputUnavailable)?;
        if out.failed {
            return Err(PlanError::OutputUnavailable);
        }
        let line = std::mem::take(&mut out.parts).join(" ");
        if line.len() > MAX_UTTERANCE_BYTES {
            return Err(PlanError::OutputUnavailable);
        }
        // Engine history uses U+001D/U+001E role markers; these are
        // not audible characters (as in the historical AVSpeech bridge).
        Ok(line
            .replace(['\u{001d}', '\u{001e}'], "")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "))
    }
}

/// Only this construction path can populate the plan. No caller-supplied
/// arbitrary text, alternate command or stale title is accepted.
pub struct FixturePlan {
    steps: [String; 5],
}

impl FixturePlan {
    pub fn steps(&self) -> &[String; 5] {
        &self.steps
    }
}

pub fn plan_for_fixture(
    native: TextContext,
    title_verified: bool,
) -> Result<FixturePlan, PlanError> {
    if !title_verified
        || native.text != FIXTURE_TEXT
        || native.caret != FIXTURE_CARET
        || native.selection.is_some()
    {
        return Err(PlanError::WrongFixture);
    }
    // Discard unrelated provider metadata: only the fixture's positively
    // verified text and caret participate in this controlled test.
    let normalized = context(native.text, FIXTURE_CARET, 0).ok_or(PlanError::WrongFixture)?;
    let capture = Capture::default();
    let root = AomNode::new(0, Role::Document);
    let mut engine = ScreenReaderEngine::new(
        VirtualCursor::new(VirtualBuffer::from_aom(&root)),
        Box::new(capture.clone()),
    );
    engine.app_mode = AppMode::NativeControl;
    let mut focus = FocusEvent::new(Role::Edit)
        .with_name(FIXTURE_LABEL)
        .with_window_title(FIXTURE_TITLE);
    focus.multi_line = true;
    focus.text = Some(normalized);
    engine.handle_accessibility_event(&AccessibilityEvent::Focus(focus));
    // The observed focus event is consumed by the real engine; commands are
    // then issued without any native keyboard hook or injected input.
    let _ = capture.take()?;
    let mut speak = |command: Command, ordinal: u64| -> Result<String, PlanError> {
        let mut key = command.engine_key().ok_or(PlanError::InvalidCommand)?;
        key.time_ms = ordinal * 1000;
        engine.handle_key_event(&key);
        capture.take()
    };
    let focus = speak(Command::Focus, 1)?;
    let title = speak(Command::Title, 2)?;
    let character = speak(Command::Character, 3)?;
    let word = speak(Command::Word, 4)?;
    let line = speak(Command::Line, 5)?;
    // Require the actual shared engine to produce every expected semantic
    // result. Do not replace a failed command with a canned announcement.
    if focus != "Synthetic text document edit Alpha beta. Type in text."
        || title != "Title is AllAloud synthetic validation"
        || character.trim().to_lowercase() != "b"
        || word.trim().to_lowercase() != "beta."
        || line.trim() != "Alpha beta."
    {
        return Err(PlanError::OutputMismatch);
    }
    Ok(FixturePlan {
        steps: [focus, title, character, word, line],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Result<TextContext, PlanError> {
        context(FIXTURE_TEXT.to_owned(), FIXTURE_CARET, 0).ok_or(PlanError::WrongFixture)
    }

    #[test]
    fn actual_engine_builds_the_five_step_fixture_plan() -> Result<(), PlanError> {
        let plan = plan_for_fixture(sample()?, true)?;
        let [focus, title, character, word, line] = plan.steps();
        assert!(focus.to_lowercase().contains("synthetic text document"));
        assert_eq!(title, "Title is AllAloud synthetic validation");
        assert_eq!(character.trim().to_lowercase(), "b");
        assert_eq!(word.trim().to_lowercase(), "beta.");
        assert_eq!(line.trim(), "Alpha beta.");
        Ok(())
    }

    #[test]
    fn wrong_title_contents_caret_or_selection_never_build_a_plan() -> Result<(), PlanError> {
        assert!(matches!(
            plan_for_fixture(sample()?, false),
            Err(PlanError::WrongFixture)
        ));
        let mut changed = sample()?;
        changed.text = "Private content".into();
        assert!(matches!(
            plan_for_fixture(changed, true),
            Err(PlanError::WrongFixture)
        ));
        let mut wrong_caret = sample()?;
        wrong_caret.caret = 7;
        assert!(matches!(
            plan_for_fixture(wrong_caret, true),
            Err(PlanError::WrongFixture)
        ));
        let mut selected = sample()?;
        selected.selection = Some((0, 6));
        assert!(matches!(
            plan_for_fixture(selected, true),
            Err(PlanError::WrongFixture)
        ));
        Ok(())
    }
}
