//! Translate native UTF-16 code-unit offsets to the shared engine's Unicode scalar offsets.
//! Reject malformed ranges rather than silently selecting a different character.
use allaloud_core::event::TextContext;
pub const MAX_TEXT_UNITS: usize = 16_384;

pub fn scalar_offset(text: &str, units: usize) -> Option<usize> {
    let mut offset = 0usize;
    let mut scalars = 0usize;
    for ch in text.chars() {
        if offset == units {
            return Some(scalars);
        }
        offset = offset.checked_add(ch.len_utf16())?;
        if offset > units {
            return None;
        }
        scalars += 1;
    }
    (offset == units).then_some(scalars)
}

pub fn context(text: String, start: usize, length: usize) -> Option<TextContext> {
    context_with_line(text, start, length, None)
}

pub fn context_with_line(
    text: String,
    start: usize,
    length: usize,
    line: Option<(usize, usize)>,
) -> Option<TextContext> {
    if text.encode_utf16().count() > MAX_TEXT_UNITS {
        return None;
    }
    let end = start.checked_add(length)?;
    let start = scalar_offset(&text, start)?;
    let end = scalar_offset(&text, end)?;
    let line = line
        .and_then(|(start, length)| {
            let end = scalar_offset(&text, start.checked_add(length)?)?;
            let start = scalar_offset(&text, start)?;
            // Selection direction is not exposed; don't attach a visual line to
            // an inferred moving end of a noncollapsed selection.
            (length <= MAX_TEXT_UNITS && start <= end).then_some((start, end))
        })
        .filter(|&(a, b)| start == end && a <= end && end <= b);
    Some(TextContext {
        text,
        caret: end,
        selection: (start != end).then_some((start, end)),
        font: None,
        word: None,
        misspelled: Vec::new(),
        structure: None,
        line,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn utf16_boundaries_are_scalar_offsets() {
        let s = "A😀e\u{301} אב";
        assert_eq!(scalar_offset(s, 0), Some(0));
        assert_eq!(scalar_offset(s, 1), Some(1));
        assert_eq!(scalar_offset(s, 2), None); // interior of surrogate pair
        assert_eq!(scalar_offset(s, 3), Some(2));
        assert_eq!(scalar_offset(s, 5), Some(4)); // combining mark is a scalar
        assert_eq!(scalar_offset(s, 8), Some(7));
        assert_eq!(scalar_offset(s, 9), None);
        let selected = context(s.into(), 1, 2);
        assert_eq!(selected.as_ref().and_then(|x| x.selection), Some((1, 2)));
        assert_eq!(selected.map(|x| x.caret), Some(2));
    }
    #[test]
    fn visual_line_uses_native_utf16_ranges_without_guessing() -> Result<(), &'static str> {
        let s = "A😀e\u{301} אב second";
        let c =
            context_with_line(s.into(), 5, 0, Some((3, 5))).ok_or("valid native text context")?;
        assert_eq!(c.line, Some((2, 7)));
        assert_eq!(allaloud_core::editing::line_at(&c), "e\u{301} אב");
        assert_eq!(
            context_with_line(s.into(), 5, 0, Some((2, 6)))
                .ok_or("valid native text context")?
                .line,
            None
        );
        assert_eq!(
            context_with_line(s.into(), 3, 2, Some((3, 5)))
                .ok_or("valid native text context")?
                .line,
            None
        );
        assert_eq!(
            context_with_line(s.into(), 5, 0, Some((0, 1)))
                .ok_or("valid native text context")?
                .line,
            None
        );
        Ok(())
    }
    #[test]
    fn invalid_or_oversize_ranges_are_rejected() {
        assert!(context("😀".into(), 1, 0).is_none());
        assert!(context("x".into(), usize::MAX, 2).is_none());
        assert!(context("x".repeat(MAX_TEXT_UNITS + 1), 0, 0).is_none());
        assert!(context(String::new(), 0, 0).is_some());
    }
}

#[cfg(test)]
mod replay {
    use super::*;
    use crate::commands::{passive_edit, Command};
    use allaloud_core::event::{AccessibilityEvent, FocusEvent};
    use allaloud_core::speech::SpeechOutput;
    use allaloud_core::{AomNode, Role, ScreenReaderEngine, VirtualBuffer, VirtualCursor};
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Capture(Arc<Mutex<Vec<String>>>);
    impl SpeechOutput for Capture {
        fn speak(&mut self, text: &str, _interrupt: bool) {
            if let Ok(mut lines) = self.0.lock() {
                lines.push(text.to_owned());
            }
        }
        fn stop(&mut self) {}
    }
    impl Capture {
        fn take(&self) -> String {
            self.0
                .lock()
                .map(|mut lines| std::mem::take(&mut *lines).join(" "))
                .unwrap_or_default()
        }
    }
    #[test]
    fn shared_engine_reads_the_converted_native_caret() {
        let capture = Capture::default();
        let root = AomNode::new(0, Role::Document);
        let mut engine = ScreenReaderEngine::new(
            VirtualCursor::new(VirtualBuffer::from_aom(&root)),
            Box::new(capture.clone()),
        );
        engine.app_mode = allaloud_core::engine::AppMode::NativeControl;
        let mut focus = FocusEvent::new(Role::Edit).with_name("Synthetic TextEdit");
        focus.multi_line = true;
        focus.text = context("Alpha beta.\nSecond line.".to_owned(), 6, 0);
        engine.handle_accessibility_event(&AccessibilityEvent::Focus(focus));
        capture.take();
        for (command, expected) in [
            (Command::Character, "b"),
            (Command::Word, "beta"),
            (Command::Line, "Alpha beta"),
        ] {
            let mut key = match command.engine_key() {
                Some(key) => key,
                None => return assert_eq!(command, Command::Exit),
            };
            key.time_ms = 1000 * (command as u64 + 1);
            engine.handle_key_event(&key);
            let speech = capture.take().to_lowercase();
            assert!(
                speech.contains(&expected.to_lowercase()),
                "{command:?}: {speech}"
            );
        }
        let Some(mut key) = passive_edit(124, 0) else {
            assert!(passive_edit(124, 0).is_some());
            return;
        };
        key.time_ms = 10_000;
        engine.handle_key_event(&key);
        if let Some(after) = context("Alpha beta.\nSecond line.".into(), 7, 0) {
            engine.handle_accessibility_event(&AccessibilityEvent::TextContext(after));
        }
        let speech = capture.take().to_lowercase();
        assert!(speech.contains("e"), "{speech}");
    }
}
