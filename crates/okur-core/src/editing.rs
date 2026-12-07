//! What JAWS speaks for keys in a text field.
//!
//! JAWS speaks after the application has handled the key, from the field's text, caret and
//! selection before and after it ([`TextContext`]). The engine keeps the last context
//! and pairs the next one with the key that was pressed. Observations are from
//! `305-desktop-edit-review` (a WinForms edit, 5 trials), cited as `305/sN`.

use crate::event::TextContext;
use crate::input::{Key, KeyEvent};
use crate::messages::msg;
use unicode_segmentation::UnicodeSegmentation;

/// A key whose effect on a text field JAWS speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKey {
    /// Left/Right: the character at the caret (305/s2).
    Character,
    /// Ctrl+Left/Right: the word at the caret.
    Word,
    /// Up/Down, PageUp/PageDown, Ctrl+Home/End: the line at the caret.
    Line,
    /// Home/End: silent in a single-line edit (305/s1, s5, s7).
    Silent,
    /// End in a page's field: the line's end, said as its line break, "blank", out of the
    /// history [obs, 1146/s3, 1147/s3]. The field's caret read at once still stood where it
    /// was (1147's traces), so the end is said from the key, not the caret read.
    LineEnd,
    /// Home in a page's field: the character at the start of the caret's line, "I" [obs, 1147/s4,
    /// 1149/s7], said from the key as End is: after typing, the caret read at once still
    /// stood at the text's end (1149's traces).
    LineStart,
    /// Shift+Left/Right: the character added to the selection, then "selected" (305/s3).
    SelectCharacter,
    /// Ctrl+Shift+Left/Right: the word added to the selection, then "selected"; the word taken
    /// out, then "Unselected" [obs, 529/s12-s14].
    SelectWord,
    /// Other Shift+ moves: "selected", then the text added (305/s4); "Unselected", then the
    /// text taken out [obs, 529/s3, s7].
    SelectMore,
    /// Backspace: the character it deleted (305/s6).
    DeleteBackward,
    /// Ctrl+Backspace: the word it deleted (JAWS 2025, Windows 11 Notepad, dev box: "test").
    DeleteWordBackward,
    /// Delete: the character now at the caret (305/s8).
    DeleteForward,
    /// Insert+Up (Say Line): the field's name and role, then the line (305/s9, s15).
    SayLine,
    /// Ctrl+A: "selected", then the whole selection. User report: JAWS reads everything
    /// selected in Notepad. In a WinForms edit JAWS read only the first line (313/s7),
    /// apparently a fallback for that control.
    SelectAll,
    /// Word's Shift+F3: the selection as the key leaves it, its case changed ("LIBRARY HOURS")
    /// [obs, 1078/s3-s5].
    ChangeCase,
    /// Ctrl+C: "Copied selection to clipboard" when text is selected (313/s8).
    Copy,
    /// Ctrl+X: "cut selection to clipboard", in JAWS's lower case, when text was selected
    /// [obs, 504/s19].
    Cut,
    /// Ctrl+V: "Pasted from clipboard" [obs, 504/s6].
    Paste,
    /// Ctrl+Z: "Undo" [obs, 504/s7, s20].
    Undo,
    /// Ctrl+Home in a multi-line document: "top of file", then the line (JAWS 2025, Windows
    /// 11 Notepad, dev box: "top of file | First line of the viewer test").
    TopOfFile,
    /// Ctrl+End in a multi-line document: "Bottom of file", then the line when it has text
    /// (dev box, onto an empty last line: "Bottom of file"; the line after it is assumed).
    BottomOfFile,
    /// Tab, or JAWS's table keys (Ctrl+Alt+arrows, Home, End), in a table of Word's: the cell
    /// moved to, said for the way it was reached [obs, 1034/s10-s12; 518/s15; 1035].
    TableCell(crate::document::CellMove),
    /// Tab or Shift+Tab among a document's form fields (a form of Word's protected for filling
    /// in): the field moved to, "Member: check box not checked" [obs, 1056/s2-s4].
    FormField,
    /// Space on a check box form field: its new state, "checked" [obs, 1057/s2, s5].
    FormFieldState,
    /// Word's Ctrl+PageDown and Ctrl+PageUp, to its next or previous page: the way, then the
    /// line, "Next page | page 2 | heading level 1 Borrowing" [obs, 1113/s1-s4].
    BrowsePage { next: bool },
}

impl EditKey {
    /// The key as a multi-line document reads it, where that differs from a single-line
    /// field (JAWS, Windows 11 Notepad, dev box): Home reads the character it lands on ("S";
    /// a single-line field is silent, 305/s1), and Ctrl+Home/Ctrl+End name the file's ends.
    pub fn in_document(self, key: Key, ctrl: bool) -> Self {
        match (self, key, ctrl) {
            (Self::Silent, Key::Home, false) => Self::Character,
            (Self::Line, Key::Home, true) => Self::TopOfFile,
            (Self::Line, Key::End, true) => Self::BottomOfFile,
            (other, _, _) => other,
        }
    }
}

impl EditKey {
    /// The edit key a key press is, if any.
    pub fn of(event: &KeyEvent) -> Option<Self> {
        let m = &event.modifiers;
        if m.alt || m.win {
            return None;
        }
        if m.insert {
            return (event.key == Key::UpArrow && !m.ctrl && !m.shift).then_some(Self::SayLine);
        }
        let horizontal = matches!(event.key, Key::LeftArrow | Key::RightArrow);
        let vertical = matches!(
            event.key,
            Key::UpArrow | Key::DownArrow | Key::PageUp | Key::PageDown
        );
        let ends = matches!(event.key, Key::Home | Key::End);
        Some(match (m.shift, m.ctrl) {
            (true, false) if horizontal => Self::SelectCharacter,
            (true, true) if horizontal => Self::SelectWord,
            (true, _) if horizontal || vertical || ends => Self::SelectMore,
            (false, false) if horizontal => Self::Character,
            (false, true) if horizontal => Self::Word,
            (false, _) if vertical => Self::Line,
            (false, true) if ends => Self::Line,
            (false, false) if ends => Self::Silent,
            (false, false) if event.key == Key::Backspace => Self::DeleteBackward,
            (false, true) if event.key == Key::Backspace => Self::DeleteWordBackward,
            (false, false) if event.key == Key::Delete => Self::DeleteForward,
            (false, true) if event.key == Key::Alpha('A') => Self::SelectAll,
            (false, true) if event.key == Key::Alpha('C') => Self::Copy,
            (false, true) if event.key == Key::Alpha('X') => Self::Cut,
            (false, true) if event.key == Key::Alpha('V') => Self::Paste,
            (false, true) if event.key == Key::Alpha('Z') => Self::Undo,
            _ => return None,
        })
    }
}

fn chars(text: &str) -> Vec<char> {
    text.chars().collect()
}

/// Whether `c` ends a line. Win32 edits use `\r\n`, RichEdit (Windows 11 Notepad, WordPad)
/// a bare `\r`, browsers `\n`; Unicode adds its line and paragraph separators.
pub fn is_line_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// `text` split into lines at any line break (`\r\n` counts once).
pub fn text_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if is_line_break(c) {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            lines.push(std::mem::take(&mut line));
        } else {
            line.push(c);
        }
    }
    lines.push(line);
    lines
}

/// The character at `caret` (a line break too, which JAWS's history records as an empty
/// entry and speaks as "blank" [obs, 307/s36]), or `None` at the end of the text.
pub(crate) fn char_at(context: &TextContext) -> Option<char> {
    context.text.chars().nth(context.caret)
}

/// Locate a whole extended grapheme in original scalar coordinates.
pub(crate) fn grapheme_at_scalar(text: &str, offset: usize) -> Option<(usize, &str)> {
    let mut start = 0;
    for grapheme in text.graphemes(true) {
        let end = start + grapheme.chars().count();
        if offset < end {
            return Some((start, grapheme));
        }
        start = end;
    }
    None
}

/// Presentation of the original observed caret. Preserve native line-break
/// behavior; a cluster can span several scalars without changing its offset.
fn grapheme_at_caret(context: &TextContext) -> Option<String> {
    let scalar = char_at(context)?;
    if is_line_break(scalar) {
        return Some(scalar.to_string());
    }
    grapheme_at_scalar(&context.text, context.caret).map(|(_, text)| text.to_owned())
}

pub(crate) fn single_grapheme(text: &str) -> bool {
    !text.is_empty() && text.graphemes(true).nth(1).is_none()
}

/// Step over complete extended graphemes, retaining scalar review columns.
/// This is logical review, not a native visual caret operation.
pub(crate) fn review_grapheme_step(
    text: &str,
    column: Option<usize>,
    right: bool,
) -> Option<(usize, &str)> {
    if column.is_none() && !right {
        return None;
    }
    let mut previous = None;
    let mut start = 0;
    for grapheme in text.graphemes(true) {
        let end = start + grapheme.chars().count();
        let current = (start, grapheme);
        match column {
            None => return Some(current),
            Some(column) if right && start > column => return Some(current),
            Some(column) if !right && column < end => return previous.or(Some(current)),
            _ => {}
        }
        previous = Some(current);
        start = end;
    }
    previous
}

/// Legacy provider offsets are scalars, not UTF-16 or grapheme ordinals.
pub(crate) fn valid_text_positions(context: &TextContext) -> bool {
    let length = context.text.chars().count();
    context.caret <= length
        && context
            .selection
            .is_none_or(|(start, end)| start <= end && end <= length)
}

/// The caret's line by the field's own line unit, where the platform read it: Word's lines,
/// wrapped or ended by a table cell [obs, 518], a browser's text area's lines as shown [obs,
/// 1208/s3, s4].
fn own_line(context: &TextContext) -> Option<(usize, usize)> {
    let count = context.text.chars().count();
    if let Some(line) = context
        .structure
        .as_ref()
        .map(|s| s.line)
        .filter(|&(start, end)| start <= end && start <= count)
    {
        return Some(line);
    }
    // The platform's line only where it still holds the caret, with no line break inside it:
    // the engine moves its caret itself (Alt+Down's sentence, Say All, a selection's moving
    // end), and a line read for another place is not the caret's (the code review of
    // 2026-11-10, third pass, 1).
    context.line.filter(|&(start, end)| {
        let line: Vec<char> = context
            .text
            .chars()
            .skip(start)
            .take(end.saturating_sub(start))
            .collect();
        // The line's own break at its end, "\r\n" in a Win32 or WPF edit (the code review of
        // 2026-11-10, fourth pass, 3), is not one inside it.
        let body = line.strip_suffix(&['\n']).unwrap_or(&line);
        let body = body.strip_suffix(&['\r']).unwrap_or(body);
        let body = if body.len() == line.len() {
            line.strip_suffix(&['\u{2028}'])
                .or_else(|| line.strip_suffix(&['\u{2029}']))
                .unwrap_or(&line)
        } else {
            body
        };
        let ends_with_break = body.len() < line.len();
        let inside = body.iter().any(|&c| is_line_break(c));
        let holds_caret = start <= context.caret
            && (context.caret < end || (context.caret == end && !ends_with_break));
        start <= end && end <= count && holds_caret && !inside
    })
}

/// The line containing the caret, without its line break: the field's own line where the
/// platform read it ([`own_line`]), else the text between line breaks.
pub fn line_at(context: &TextContext) -> String {
    if let Some((start, end)) = own_line(context) {
        let line: String = context
            .text
            .chars()
            .skip(start)
            .take(end.saturating_sub(start))
            .collect();
        return line.trim_matches(char::is_control).to_owned();
    }
    let (start, _, end) = line_bytes(context);
    context.text.get(start..end).unwrap_or_default().to_owned()
}

/// Where the caret's line starts, where the caret is and where the line ends, as byte offsets
/// into the text, without the line's break; the caret past the text is at its end. Found
/// within the line: each edit key made the field's whole text a vector of characters two to
/// four times for these (performance review 2026-10-23, C4).
fn line_bytes(context: &TextContext) -> (usize, usize, usize) {
    let text = &context.text;
    let caret = text
        .char_indices()
        .nth(context.caret)
        .map_or(text.len(), |(at, _)| at);
    let start = text
        .get(..caret)
        .and_then(|before| {
            before
                .char_indices()
                .rev()
                .find(|&(_, c)| is_line_break(c))
                .map(|(at, c)| at + c.len_utf8())
        })
        .unwrap_or(0);
    let end = text
        .get(caret..)
        .and_then(|after| after.find(is_line_break))
        .map_or(text.len(), |at| caret + at);
    (start, caret, end)
}

/// Where the caret's line starts and ends, in characters, without its line break: the field's
/// own line where the platform read it.
fn line_range(context: &TextContext) -> (usize, usize) {
    if let Some(line) = own_line(context) {
        return line;
    }
    let (start, caret, end) = line_bytes(context);
    let text = &context.text;
    let count = |from: usize, to: usize| text.get(from..to).map_or(0, |s| s.chars().count());
    let caret_chars = if caret < text.len() {
        context.caret
    } else {
        text.chars().count()
    };
    (
        caret_chars - count(start, caret),
        caret_chars + count(caret, end),
    )
}

/// JAWS's mark before a field's line that holds a word the field marks misspelled, "
/// ‹Misspelled › ada" [obs, 284/s9, s12]; `None` without one.
pub fn misspelled_mark(context: &TextContext) -> Option<String> {
    let (start, end) = line_range(context);
    context
        .misspelled
        .iter()
        .any(|&(s, e)| s < end.max(start + 1) && e > start)
        .then(|| format!("\u{1d}{} \u{1e} ", msg::misspelled()))
}

/// JAWS's mark before a word the field marks misspelled, the caret at it: "‹Misspelled › teh"
/// [obs, 567/s7].
pub fn misspelled_word_mark(context: &TextContext) -> Option<String> {
    context
        .misspelled
        .iter()
        .any(|&(s, e)| s <= context.caret && context.caret < e)
        .then(|| format!("\u{1d}{} \u{1e} ", msg::misspelled()))
}

/// The first line of the caret's paragraph, the lines between blank lines: JAWS's paragraph
/// keys in a text field read it [obs, 510/s4-s6, 504/s15].
pub fn paragraph_first_line(context: &TextContext) -> String {
    let lines = text_lines(&context.text);
    let before = chars(&context.text);
    let before = before
        .get(..context.caret.min(before.len()))
        .unwrap_or_default();
    let mut index = 0;
    let mut previous = None;
    for &c in before {
        if is_line_break(c) && !(c == '\n' && previous == Some('\r')) {
            index += 1;
        }
        previous = Some(c);
    }
    let blank = |i: usize| lines.get(i).is_none_or(|line| line.trim().is_empty());
    while index > 0 && !blank(index - 1) && !blank(index) {
        index -= 1;
    }
    lines.get(index).cloned().unwrap_or_default()
}

/// The caret's line before the caret, and from the caret to its end: Say To Cursor and Say From
/// Cursor [obs, 504/s9, s10].
pub fn line_around_caret(context: &TextContext) -> (String, String) {
    let text = chars(&context.text);
    let caret = context.caret.min(text.len());
    let start = text
        .get(..caret)
        .and_then(|before| before.iter().rposition(|c| is_line_break(*c)))
        .map_or(0, |i| i + 1);
    let end = text
        .get(caret..)
        .and_then(|after| after.iter().position(|c| is_line_break(*c)))
        .map_or(text.len(), |i| caret + i);
    let part = |from: usize, to: usize| text.get(from..to).unwrap_or_default().iter().collect();
    (part(start, caret), part(caret, end))
}

/// A text's lines, a Windows line break counting once, and the index of the line the caret is
/// on: what the Okur cursor moves over in a text field.
pub fn lines_and_caret_line(context: &TextContext) -> (Vec<String>, usize) {
    let text = chars(&context.text);
    let mut lines = Vec::new();
    let mut caret_line = 0;
    let mut start = 0;
    let mut i = 0;
    while i <= text.len() {
        let at_break = text.get(i).is_some_and(|c| is_line_break(*c));
        if at_break || i == text.len() {
            if context.caret >= start {
                caret_line = lines.len();
            }
            lines.push(text.get(start..i).unwrap_or_default().iter().collect());
            i += 1;
            if at_break && text.get(i - 1) == Some(&'\r') && text.get(i) == Some(&'\n') {
                i += 1;
            }
            start = i;
            continue;
        }
        i += 1;
    }
    (lines, caret_line)
}

/// The character offset each line of `context`'s text starts at, the lines as
/// [`lines_and_caret_line`] splits them.
pub fn line_starts(context: &TextContext) -> Vec<usize> {
    let text = chars(&context.text);
    let mut starts = vec![0];
    let mut i = 0;
    while i < text.len() {
        if text.get(i).is_some_and(|c| is_line_break(*c)) {
            i += 1;
            if text.get(i - 1) == Some(&'\r') && text.get(i) == Some(&'\n') {
                i += 1;
            }
            starts.push(i);
            continue;
        }
        i += 1;
    }
    starts
}

/// Scalar review column in the logical line returned by lines_and_caret_line.
/// Keep a CRLF separator associated with the preceding line until both scalars
/// have been crossed. Snap an interior grapheme position only in review, not
/// in the original native caret. The line's end remains a distinct position.
pub(crate) fn review_line_column(context: &TextContext, line: usize, text: &str) -> Option<usize> {
    if !valid_text_positions(context) {
        return None;
    }
    let start = line_starts(context).get(line).copied()?;
    let column = context.caret.checked_sub(start)?.min(text.chars().count());
    Some(grapheme_at_scalar(text, column).map_or(column, |(start, _)| start))
}

/// The sentences from the one the caret is in to the end of the text, each with the
/// character offset it starts at: what Say All reads in a text field by sentence (Say All
/// Reads). A sentence ends at a line's end too; a line without a sentence mark is one.
pub fn sentences_from_caret(context: &TextContext) -> Vec<(usize, String)> {
    let text = chars(&context.text);
    let text = &text;
    let pieces: Vec<(usize, String)> = lines_from_caret(context)
        .into_iter()
        .flat_map(|(start, _)| {
            let end = text
                .get(start..)
                .and_then(|rest| rest.iter().position(|c| is_line_break(*c)))
                .map_or(text.len(), |i| start + i);
            let line: String = text.get(start..end).unwrap_or_default().iter().collect();
            sentences(&line)
                .into_iter()
                .map(|(s, e)| {
                    let offset = start + line.get(..s).map_or(0, |b| b.chars().count());
                    (offset, line.get(s..e).unwrap_or_default().to_owned())
                })
                .collect::<Vec<_>>()
        })
        .collect();
    // From the sentence the caret is in.
    let first = pieces
        .iter()
        .rposition(|(offset, _)| *offset <= context.caret)
        .unwrap_or(0);
    pieces.into_iter().skip(first).collect()
}

/// The lines from the caret's line to the end of the text, without empty ones, each with the
/// character offset it starts at: what Say All reads in a document (JAWS in Google Docs'
/// document, dev box 2026-10-16: each line from the caret's, to the last), the caret going
/// to each line's start as it is read.
pub fn lines_from_caret(context: &TextContext) -> Vec<(usize, String)> {
    let text = chars(&context.text);
    let caret = context.caret.min(text.len());
    let mut start = text
        .get(..caret)
        .and_then(|before| before.iter().rposition(|c| is_line_break(*c)))
        .map_or(0, |i| i + 1);
    let mut lines = Vec::new();
    loop {
        let end = text
            .get(start..)
            .and_then(|rest| rest.iter().position(|c| is_line_break(*c)))
            .map_or(text.len(), |i| start + i);
        let line: String = text.get(start..end).unwrap_or_default().iter().collect();
        if !line.trim().is_empty() {
            lines.push((start, line.trim().to_owned()));
        }
        if end >= text.len() {
            return lines;
        }
        // Past the line break, `\r\n` counting once.
        start = end + 1;
        if text.get(end) == Some(&'\r') && text.get(start) == Some(&'\n') {
            start += 1;
        }
    }
}

/// A page field's word around `caret` (in characters), as Chrome moves by words and JAWS
/// reads them (dev box, 2026-10-16): letters, digits and `_` make a word, and so does a run
/// of punctuation ("dog", ","; "std", "::", "collections"); an apostrophe between letters
/// and a point or comma between digits stay inside ("can't", "3.5"). `None` on a space.
pub fn web_word_at(text: &str, caret: usize) -> Option<(usize, usize)> {
    let text = chars(text);
    let at = |i: usize| text.get(i).copied();
    let joins = |i: usize| {
        let (before, after) = (i.checked_sub(1).and_then(at), at(i + 1));
        match at(i) {
            Some('\'' | '\u{2019}') => {
                before.is_some_and(char::is_alphabetic) && after.is_some_and(char::is_alphabetic)
            }
            Some('.' | ',') => {
                before.is_some_and(|c| c.is_ascii_digit())
                    && after.is_some_and(|c| c.is_ascii_digit())
            }
            _ => false,
        }
    };
    // Some(true) for a word character, Some(false) for punctuation, None for a space.
    let class = |i: usize| -> Option<bool> {
        let c = at(i)?;
        if c.is_whitespace() {
            None
        } else {
            Some(c.is_alphanumeric() || c == '_' || joins(i))
        }
    };
    let kind = class(caret)?;
    let start = (0..caret)
        .rev()
        .find(|&i| class(i) != Some(kind))
        .map_or(0, |i| i + 1);
    let end = (caret..text.len())
        .find(|&i| class(i) != Some(kind))
        .unwrap_or(text.len());
    Some((start, end))
}

/// The field's own word around the caret, when it reports one that holds the caret.
fn field_word(context: &TextContext) -> Option<(usize, usize)> {
    context
        .word
        .filter(|&(start, end)| start <= context.caret && context.caret < end)
}

/// The word at the caret (where Ctrl+Left/Right leave it): to the end of the field's word; in a
/// plain Win32 edit (`plain_edit`), or a field that reports no words, the whole run around the
/// caret between spaces and hyphens.
fn word_at(context: &TextContext, plain_edit: bool) -> String {
    let text = chars(&context.text);
    if let Some((_, end)) = field_word(context).filter(|_| !plain_edit) {
        let word: String = text
            .get(context.caret..end)
            .unwrap_or_default()
            .iter()
            .collect();
        return word.trim().to_owned();
    }
    // JAWS says the whole run around the caret, between spaces and hyphens, wherever in it a
    // plain edit stopped: "C:\Users\Ada\Downloads" at each of classic Notepad's three stops in
    // it, "https://example.org/a", then "b" [obs, 1037/s5-s11].
    // At the end of the text, or on a space or line break, nothing [obs, 1037/s14-s28].
    let caret = context.caret.min(text.len());
    let apart = |c: &char| c.is_whitespace() || *c == '-';
    if text.get(caret).is_none_or(apart) {
        return String::new();
    }
    let start = text
        .get(..caret)
        .and_then(|before| before.iter().rposition(apart))
        .map_or(0, |i| i + 1);
    text.get(start..)
        .unwrap_or_default()
        .iter()
        .take_while(|c| !apart(c))
        .collect()
}

/// The word around the caret, whole (Say Word reads it wherever in the word the caret is): in
/// a field that reports words (UI Automation's, a page's), as JAWS splits words, letters and
/// digits apart from punctuation ("println" in "println!(" [obs, 756/s9]), else the field's
/// word; in one that reports none (a WinForms edit, read by window messages) the run between
/// spaces, "Hello," [obs, 974/s22]; nothing on a space [obs, 974/s15].
pub fn word_around(context: &TextContext) -> String {
    let text = chars(&context.text);
    if text.get(context.caret).is_some_and(|c| c.is_whitespace()) {
        return String::new();
    }
    if context.word.is_some() {
        if let Some((start, end)) = web_word_at(&context.text, context.caret) {
            return text.get(start..end).unwrap_or_default().iter().collect();
        }
    }
    if let Some((start, end)) = field_word(context) {
        let word: String = text.get(start..end).unwrap_or_default().iter().collect();
        return word.trim().to_owned();
    }
    let caret = context.caret.min(text.len());
    let start = text
        .get(..caret)
        .and_then(|before| before.iter().rposition(|c| c.is_whitespace()))
        .map_or(0, |i| i + 1);
    let end = text
        .get(caret..)
        .and_then(|after| after.iter().position(|c| c.is_whitespace()))
        .map_or(text.len(), |i| caret + i);
    text.get(start..end).unwrap_or_default().iter().collect()
}

pub(crate) fn selected_text(context: &TextContext) -> String {
    let text = chars(&context.text);
    match context.selection {
        Some((start, end)) if start < end => {
            text.get(start..end).unwrap_or_default().iter().collect()
        }
        _ => String::new(),
    }
}

/// What a selection key added to the selection and what it took out of it, from the field
/// before and after (one end moves). A selection that turned over is all added.
fn selection_change(before: Option<&TextContext>, after: &TextContext) -> (String, String) {
    // Selection movement must not be inferred across changed text.
    if !valid_text_positions(after)
        || before.is_some_and(|b| !valid_text_positions(b) || b.text != after.text)
    {
        return (String::new(), String::new());
    }
    let range = |c: &TextContext| c.selection.filter(|(start, end)| start < end);
    let part = |c: &TextContext, start: usize, end: usize| -> String {
        chars(&c.text)
            .get(start..end)
            .unwrap_or_default()
            .iter()
            .collect()
    };
    let none = String::new;
    match (before.and_then(range), range(after)) {
        (_, Some((start, end))) if before.is_none() => (part(after, start, end), none()),
        (None, Some((start, end))) => (part(after, start, end), none()),
        (Some(was), Some(now)) if was == now => (none(), none()),
        (Some((start, end)), None) => (none(), before.map_or_else(none, |b| part(b, start, end))),
        (Some((ws, we)), Some((ns, ne))) if ns == ws && ne > we => (part(after, we, ne), none()),
        (Some((ws, we)), Some((ns, ne))) if ns == ws && ne < we => {
            (none(), before.map_or_else(none, |b| part(b, ne, we)))
        }
        (Some((ws, we)), Some((ns, ne))) if ne == we && ns < ws => (part(after, ns, ws), none()),
        (Some((ws, we)), Some((ns, ne))) if ne == we && ns > ws => {
            (none(), before.map_or_else(none, |b| part(b, ws, ns)))
        }
        (Some(_), Some((start, end))) => (part(after, start, end), none()),
        (_, None) => (none(), none()),
    }
}

/// `text`'s lines that are not blank, or only the first in a plain Win32 edit, where JAWS
/// reads no further [obs, 313/s7, 529/s6, s9, s10]; elsewhere it reads them all (Windows 11
/// Notepad, the owner's report and the dev box).
pub(crate) fn selection_lines(text: &str, plain_edit: bool) -> Vec<String> {
    let mut lines: Vec<String> = text_lines(text)
        .into_iter()
        .filter(|l| !l.trim().is_empty())
        .collect();
    if plain_edit {
        lines.truncate(1);
    }
    lines
}

/// The text Backspace removed: what `before` has and `after` lacks, ending at the caret.
fn deleted_before_caret(before: Option<&TextContext>, after: &TextContext) -> String {
    let Some(before) = before else {
        return String::new();
    };
    // A backward selection may have its caret at the lower endpoint. Verify
    // the actual selected text disappeared instead of using caret displacement.
    if let Some((start, end)) = before.selection.filter(|(start, end)| start != end) {
        return deleted_selection(before, after, start, end).unwrap_or_default();
    }
    let was = chars(&before.text);
    // What the text lost, or how far the caret came back where a console's rows, padded to
    // its width, keep the text's length (Windows Terminal: Backspace in "echo abc" deleted
    // "b"; dev box, 2026-10-17).
    let removed = was
        .len()
        .saturating_sub(chars(&after.text).len())
        .max(before.caret.saturating_sub(after.caret));
    let end = before.caret.min(was.len());
    was.get(end.saturating_sub(removed)..end)
        .unwrap_or_default()
        .iter()
        .collect()
}

/// Content-free proof of the exact independently observed text effect.
/// Only the semantic verifiers construct it. The original C1 owner consumes
/// it at its existing completion fence; it neither renews nor consumes the
/// action dispatch and never holds text.
pub struct VerifiedTextEffect {
    evidence: crate::semantic_contract::EffectEvidence,
    original_scope: crate::semantic_contract::Scope,
    original_revision: crate::semantic_contract::TextRevisionRef,
    current: crate::semantic_contract::ScopeState,
}

impl VerifiedTextEffect {
    /// Rebind to the same original request and independently resolved poststate.
    /// C0's final deadline/cancellation/scope fence still must run exactly once.
    pub fn into_evidence(
        self,
        dispatch: &crate::semantic_contract::ActionDispatch,
        current: &crate::semantic_contract::ScopeState,
    ) -> Option<crate::semantic_contract::EffectEvidence> {
        let request = dispatch.request();
        (request.id == self.evidence.request
            && request.scope == self.original_scope
            && request.text_revision == Some(self.original_revision)
            && current == &self.current)
            .then_some(self.evidence)
    }
}

/// A borrowed native edit observation, without copying or logging text.
/// The native owner must establish the original target and revision and
/// must never acquire a protected payload to construct this value.
pub struct ObservedReplacement<'a> {
    pub before: crate::semantic_contract::LegacyTextView<'a>,
    pub after: crate::semantic_contract::LegacyTextView<'a>,
    pub original_range: crate::semantic_contract::TextRange,
    pub replacement: &'a str,
    pub sensitivity: crate::semantic_contract::Sensitivity,
}

/// Finish the existing C0 dispatch only after verifying the exact observed
/// text replacement and collapsed native selection. This does not execute a
/// native edit, and a native success receipt alone is never an observed effect.
pub fn finish_observed_replacement(
    dispatch: crate::semantic_contract::ActionDispatch,
    current: &crate::semantic_contract::ScopeState,
    now: crate::semantic_contract::MonoInstant,
    receipt: crate::semantic_contract::NativeReceipt,
    evidence: crate::semantic_contract::EffectEvidence,
    observation: ObservedReplacement<'_>,
) -> crate::semantic_contract::ActionOutcome {
    let verified = verify_observed_replacement(&dispatch, current, receipt, evidence, observation)
        .and_then(|proof| proof.into_evidence(&dispatch, current));
    dispatch.finish(current, now, verified)
}

/// Verify without consuming the dispatch. Native owners can supply this
/// proof to the original C1 request ledger's single completion fence.
pub fn verify_observed_replacement(
    dispatch: &crate::semantic_contract::ActionDispatch,
    current: &crate::semantic_contract::ScopeState,
    receipt: crate::semantic_contract::NativeReceipt,
    evidence: crate::semantic_contract::EffectEvidence,
    observation: ObservedReplacement<'_>,
) -> Option<VerifiedTextEffect> {
    use crate::semantic_contract::*;
    let before = &observation.before;
    let after = &observation.after;
    let request = dispatch.request();
    let verified = observation.sensitivity == Sensitivity::Ordinary
        && receipt == NativeReceipt::ReportedSuccess
        && request.capability == Capability::Edit
        && request.text_revision == Some(before.revision)
        && request.target == RequestTarget::Object(before.revision.object)
        && request.scope.focus.is_some()
        && request.scope.focus == current.scope.focus
        && after.revision.object == before.revision.object
        && after.revision.revision.get() > before.revision.revision.get()
        && evidence.request == request.id
        && evidence.target == after.revision.object
        && evidence.text_revision == Some(after.revision)
        && current.text_revision == evidence.text_revision
        && before
            .text
            .len()
            .checked_add(after.text.len())
            .and_then(|n| n.checked_add(observation.replacement.len()))
            .is_some_and(|n| n <= request.budget.max_bytes as usize)
        && before.text != after.text
        && replacement_postcondition(&observation).is_some();
    verified.then_some(VerifiedTextEffect {
        evidence,
        original_scope: request.scope,
        original_revision: before.revision,
        current: *current,
    })
}

fn replacement_postcondition(observation: &ObservedReplacement<'_>) -> Option<()> {
    use crate::semantic_contract::Selection;
    let before = &observation.before;
    let after = &observation.after;
    let sensitivity = observation.sensitivity;
    let prior_caret = before
        .caret
        .byte_range(before.revision, before.text, sensitivity)
        .ok()?;
    if !prior_caret.is_empty() {
        return None;
    }
    let range = observation
        .original_range
        .byte_range(before.revision, before.text, sensitivity)
        .ok()?;
    let prefix = before.text.get(..range.start)?;
    let suffix = before.text.get(range.end..)?;
    if after
        .text
        .strip_prefix(prefix)?
        .strip_prefix(observation.replacement)?
        != suffix
    {
        return None;
    }
    let expected = range.start.checked_add(observation.replacement.len())?;
    let caret = after
        .caret
        .byte_range(after.revision, after.text, sensitivity)
        .ok()?;
    if caret.start != expected || caret.end != expected {
        return None;
    }
    match after.selection {
        Selection::None => Some(()),
        Selection::Range { range, .. } => {
            let selected = range
                .byte_range(after.revision, after.text, sensitivity)
                .ok()?;
            (selected == caret).then_some(())
        }
        Selection::Unavailable => None,
    }
}

/// Original selection postcondition for a native caret or selection action.
/// Direction is required only when the original command specified it.
/// Sorted legacy endpoints do not prove native selection direction.
pub struct ObservedSelection<'a> {
    pub before: crate::semantic_contract::LegacyTextView<'a>,
    pub after: crate::semantic_contract::LegacyTextView<'a>,
    pub original_range: crate::semantic_contract::TextRange,
    pub direction: Option<crate::semantic_contract::SelectionDirection>,
    pub sensitivity: crate::semantic_contract::Sensitivity,
}

/// Consume the existing C0 dispatch after an independently observed native
/// selection or caret operation. A reported success or a matching key alone
/// cannot commit a caret. Numeric ranges are converted without normalization.
pub fn finish_observed_selection(
    dispatch: crate::semantic_contract::ActionDispatch,
    current: &crate::semantic_contract::ScopeState,
    now: crate::semantic_contract::MonoInstant,
    receipt: crate::semantic_contract::NativeReceipt,
    evidence: crate::semantic_contract::EffectEvidence,
    observation: ObservedSelection<'_>,
) -> crate::semantic_contract::ActionOutcome {
    let verified = verify_observed_selection(&dispatch, current, receipt, evidence, observation)
        .and_then(|proof| proof.into_evidence(&dispatch, current));
    dispatch.finish(current, now, verified)
}

/// Verify without consuming the dispatch. Native owners can supply this
/// proof to the original C1 request ledger's single completion fence.
pub fn verify_observed_selection(
    dispatch: &crate::semantic_contract::ActionDispatch,
    current: &crate::semantic_contract::ScopeState,
    receipt: crate::semantic_contract::NativeReceipt,
    evidence: crate::semantic_contract::EffectEvidence,
    observation: ObservedSelection<'_>,
) -> Option<VerifiedTextEffect> {
    use crate::semantic_contract::*;
    let before = &observation.before;
    let after = &observation.after;
    let request = dispatch.request();
    let verified = observation.sensitivity == Sensitivity::Ordinary
        && receipt == NativeReceipt::ReportedSuccess
        && request.capability == Capability::Select
        && request.text_revision == Some(before.revision)
        && request.target == RequestTarget::Object(before.revision.object)
        && request.scope.focus.is_some()
        && request.scope.focus == current.scope.focus
        && before.revision == after.revision
        && evidence.request == request.id
        && evidence.target == after.revision.object
        && evidence.text_revision == Some(after.revision)
        && current.text_revision == evidence.text_revision
        && before
            .text
            .len()
            .checked_add(after.text.len())
            .is_some_and(|n| n <= request.budget.max_bytes as usize)
        && before.text == after.text
        && selection_postcondition(&observation).is_some();
    verified.then_some(VerifiedTextEffect {
        evidence,
        original_scope: request.scope,
        original_revision: before.revision,
        current: *current,
    })
}

fn selection_postcondition(observation: &ObservedSelection<'_>) -> Option<()> {
    use crate::semantic_contract::*;
    let before = &observation.before;
    let after = &observation.after;
    let s = observation.sensitivity;
    let prior_caret = before
        .caret
        .byte_range(before.revision, before.text, s)
        .ok()?;
    let caret = after.caret.byte_range(after.revision, after.text, s).ok()?;
    if !prior_caret.is_empty() || !caret.is_empty() {
        return None;
    }
    let wanted = observation
        .original_range
        .byte_range(after.revision, after.text, s)
        .ok()?;
    // Require a valid prior selection fact as well, never infer it from the key.
    let prior = match before.selection {
        Selection::None => prior_caret.clone(),
        Selection::Range { range, .. } => range.byte_range(before.revision, before.text, s).ok()?,
        Selection::Unavailable => return None,
    };
    let (actual, direction) = match after.selection {
        Selection::None => (caret.clone(), Fact::Absent),
        Selection::Range { range, direction } => (
            range.byte_range(after.revision, after.text, s).ok()?,
            direction,
        ),
        Selection::Unavailable => return None,
    };
    if actual != wanted || ![actual.start, actual.end].contains(&caret.start) {
        return None;
    }
    let direction_valid = if actual.is_empty() {
        observation.direction.is_none() && matches!(direction, Fact::Absent | Fact::Unknown)
    } else {
        match direction {
            Fact::Known(SelectionDirection::Forward) => {
                caret.start == actual.end
                    && observation.direction != Some(SelectionDirection::Backward)
            }
            Fact::Known(SelectionDirection::Backward) => {
                caret.start == actual.start
                    && observation.direction != Some(SelectionDirection::Forward)
            }
            Fact::Unknown => observation.direction.is_none(),
            _ => false,
        }
    };
    // Same ordered range and active endpoint is not evidence of a new effect.
    (direction_valid && (prior != actual || prior_caret != caret)).then_some(())
}

/// Independently observed exact removal of the original selected range.
/// This is a necessary cut-feedback postcondition, not native authority.
pub(crate) fn selected_removal_observed(before: &TextContext, after: &TextContext) -> bool {
    before
        .selection
        .is_some_and(|(start, end)| deleted_selection(before, after, start, end).is_some())
}

/// Strict legacy ordinary-control removal witness. No typed native receipt is
/// inferred. Unlike console row padding, an ordinary native field must exhibit
/// the exact contiguous removal and collapsed caret, with unchanged prefix and
/// suffix. The selected range takes precedence over keyboard direction.
pub(crate) fn ordinary_removal_observed(
    before: &TextContext,
    after: &TextContext,
    backward: bool,
) -> bool {
    if !valid_text_positions(before) || !valid_text_positions(after) {
        return false;
    }
    if let Some((start, end)) = before.selection {
        if start != end {
            return deleted_selection(before, after, start, end).is_some();
        }
        if start != before.caret {
            return false;
        }
    }
    let (start, end) = if backward {
        (after.caret, before.caret)
    } else {
        if after.caret != before.caret {
            return false;
        }
        let Some(removed) = before
            .text
            .chars()
            .count()
            .checked_sub(after.text.chars().count())
        else {
            return false;
        };
        let Some(end) = before.caret.checked_add(removed) else {
            return false;
        };
        (before.caret, end)
    };
    deleted_selection(before, after, start, end).is_some()
}

/// Verify removal using legacy scalar snapshots, not a native action receipt.
fn deleted_selection(
    before: &TextContext,
    after: &TextContext,
    start: usize,
    end: usize,
) -> Option<String> {
    use crate::semantic_contract::{offset_to_byte, OffsetUnit};

    if start >= end
        || (before.caret != start && before.caret != end)
        || after.caret != start
        || after.selection.is_some_and(|range| range != (start, start))
    {
        return None;
    }
    let start = offset_to_byte(&before.text, OffsetUnit::UnicodeScalar, start as u64).ok()?;
    let end = offset_to_byte(&before.text, OffsetUnit::UnicodeScalar, end as u64).ok()?;
    let prefix = before.text.get(..start)?;
    let suffix = before.text.get(end..)?;
    if after.text.strip_prefix(prefix)? != suffix {
        return None;
    }
    Some(before.text.get(start..end)?.to_owned())
}

/// `text` trimmed, or a line break when nothing is left. JAWS's reading keys keep nothing of
/// an empty line or word in its history, and its synthesizer is given "blank"
/// ([`crate::pronounce::character`]) [obs, 315/s2, s7; 320/s7, s11]. "blank" goes into the
/// history only for an empty field's value (202-204).
fn or_line_break(text: String) -> String {
    let text = text.trim();
    if text.is_empty() {
        "\n".to_owned()
    } else {
        text.to_owned()
    }
}

/// How the verbosity level words what an edit key did: whether "selected" and "unselected"
/// are said (JAWS's Select output), whether JAWS's own messages are ("Copied selection to
/// clipboard", JAWS Message), and whether they take their short forms ("Copied").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wording {
    pub selection: bool,
    pub messages: bool,
    pub short: bool,
}

impl Default for Wording {
    /// JAWS's Beginner level: everything said, in its long form.
    fn default() -> Self {
        Self {
            selection: true,
            messages: true,
            short: false,
        }
    }
}

impl Wording {
    pub fn of(verbosity: &crate::settings::Verbosity) -> Self {
        use crate::settings::{MessageLength, OutputType};
        Self {
            selection: verbosity.is_on(OutputType::Select),
            messages: verbosity.is_on(OutputType::OkurMessage),
            short: verbosity.message_length() == MessageLength::Short,
        }
    }

    /// `text` with "selected" or "unselected" (`word`) on a line of its own before or after
    /// it, where the level says it.
    fn selection(self, word: impl std::fmt::Display, text: &str, word_first: bool) -> String {
        if !self.selection {
            text.to_owned()
        } else if word_first {
            format!("{word}\n{text}")
        } else {
            format!("{text}\n{word}")
        }
    }

    /// JAWS's message `long`, or its `short` form, or nothing where the level says none.
    fn message(self, long: String, short: String) -> Option<String> {
        if !self.messages {
            None
        } else if self.short {
            Some(short)
        } else {
            Some(long)
        }
    }
}

/// A document's top or bottom: its message where the level says one, then the line there.
fn edge_of_file(message: Option<String>, line: &str) -> Option<String> {
    let line = line.trim();
    match (message, line.is_empty()) {
        (Some(message), true) => Some(message),
        (Some(message), false) => Some(format!("{message}\n{line}")),
        (None, false) => Some(line.to_owned()),
        (None, true) => None,
    }
}

/// What JAWS speaks after `key`, given the field before and after it. `field` is the
/// field's name-and-role line, for Say Line. In a field that is not a plain Win32 edit.
pub fn speech(
    key: EditKey,
    before: Option<&TextContext>,
    after: &TextContext,
    field: &str,
) -> Option<String> {
    speech_in(key, before, after, field, false, Wording::default())
}

/// [`speech`] in a field that may be a plain Win32 edit (`plain_edit`), where JAWS reads a
/// selection's first line only, worded for the verbosity level ([`Wording`]).
pub fn speech_in(
    key: EditKey,
    before: Option<&TextContext>,
    after: &TextContext,
    field: &str,
    plain_edit: bool,
    wording: Wording,
) -> Option<String> {
    // A character key onto a footnote's or endnote's reference in Word says it, "end note i"
    // [obs, 1092/s6, s13].
    if key == EditKey::Character {
        if let Some(reference) = crate::document::reference_at_caret(after) {
            return Some(reference);
        }
    }
    // A form field of Word's at the caret is said as a control, "Name: Edit", whatever key
    // brought the caret there [obs, 1055/s4, s7; 1056].
    if let Some(field) = crate::document::form_field_at(after).filter(|_| {
        matches!(
            key,
            EditKey::Character
                | EditKey::Word
                | EditKey::Line
                | EditKey::SayLine
                | EditKey::FormField
                // End, silent on a line, says the field it lands on [obs, 1055/s4].
                | EditKey::Silent
                // Ctrl+Home onto a field: the field alone, as one trial of JAWS's says it
                // (the others three times over) [obs, 1057/s11].
                | EditKey::TopOfFile
                | EditKey::BottomOfFile
        )
    }) {
        return crate::document::around_line(
            key,
            before,
            after,
            crate::document::form_field_speech(after, field, key == EditKey::FormField),
        );
    }
    let said = match key {
        EditKey::Silent => return None,
        EditKey::LineEnd => "\n".to_owned(),
        // In a word the field marks misspelled, the mark first: "‹Misspelled › I" [obs,
        // 1148/s7, 1149/s7].
        EditKey::LineStart => {
            let (start, _) = line_range(after);
            let misspelled = after
                .misspelled
                .iter()
                .any(|&(s, e)| s <= start && start < e)
                .then(|| format!("\u{1d}{} \u{1e}\n", msg::misspelled()));
            let character = after
                .text
                .chars()
                .nth(start)
                .filter(|c| !is_line_break(*c))
                .map_or_else(|| "\n".to_owned(), |c| c.to_string());
            format!("{}{character}", misspelled.unwrap_or_default())
        }
        EditKey::TableCell(how) => return crate::document::cell_speech(before, after, how),
        EditKey::FormField => return None,
        EditKey::FormFieldState => return crate::document::form_field_state(after),
        // Delete at the end of a line with text on it deletes nothing and says nothing [obs,
        // 1146/s11].
        EditKey::DeleteForward if char_at(after).is_none() && !line_at(after).trim().is_empty() => {
            return None
        }
        // The text's end is read as a line break, "blank", which JAWS keeps out of its
        // history: Delete on the empty last line [obs, 1142/s7]; End in a page's field
        // [obs, 1147/s3].
        EditKey::Character | EditKey::DeleteForward => {
            grapheme_at_caret(after).unwrap_or_else(|| "\n".to_owned())
        }
        // A word move that stops at a line's end reads the line break, as a character move onto
        // it does [obs, 320/s7, s11].
        // A word in a revision Word tracks, what it changed after it: "eight | Inserted"
        // [obs, 1108/s7].
        EditKey::Word => format!(
            "{}{}{}",
            misspelled_word_mark(after).unwrap_or_default(),
            or_line_break(word_at(after, plain_edit)),
            crate::document::revision_mark(after)
                .map(|mark| format!(
                    "
{mark}"
                ))
                .unwrap_or_default()
        ),
        EditKey::Line | EditKey::BrowsePage { .. } => format!(
            "{}{}",
            misspelled_mark(after).unwrap_or_default(),
            or_line_break(crate::document::spoken_line(after, line_at(after)))
        ),
        EditKey::SelectCharacter | EditKey::SelectWord => {
            // A note's reference of Word's taken in, which the text does not show.
            if let Some(said) = crate::document::reference_selection(before, after) {
                return Some(said);
            }
            // The text, then the word: "Hello, selected", "world. Unselected" [obs, 529/s12,
            // s14]; a character taken out is read as a word is.
            match selection_change(before, after) {
                (added, _) if !added.is_empty() => {
                    wording.selection(msg::selection_added(), &added, false)
                }
                (_, removed) if !removed.is_empty() => {
                    wording.selection(msg::selection_removed_lines(), &removed, false)
                }
                _ => return None,
            }
        }
        EditKey::SelectMore => {
            // Text over several lines is read line by line (Ctrl+Shift+Home in Windows 11
            // Notepad, JAWS on the dev box: "selected | First line … | Second line …"), but for
            // a plain edit's first line.
            let (word, text) = match selection_change(before, after) {
                (added, _) if !added.is_empty() => (msg::selection_added(), added),
                (_, removed) if !removed.is_empty() => (msg::selection_removed_lines(), removed),
                _ => return None,
            };
            let lines = selection_lines(&text, plain_edit);
            let text = if lines.is_empty() {
                text
            } else {
                lines.join("\n")
            };
            wording.selection(word, &text, true)
        }
        // Ctrl+Home or Ctrl+End that moved nothing, the caret already at its edge and nothing
        // selected away, says nothing
        // [obs, 1208/s2: Ctrl+Home in a text area just entered at its start], where one that
        // moved says the edge and the line [obs, 1208/s11].
        EditKey::TopOfFile | EditKey::BottomOfFile
            if before.is_some_and(|b| {
                b.caret == after.caret && b.selection == after.selection && b.text == after.text
            }) =>
        {
            return None
        }
        // "top of file", "top" at Intermediate, nothing at Advanced, then the line [obs, 660/s4,
        // 668/s4, 669/s4].
        EditKey::TopOfFile => edge_of_file(
            wording.message(
                msg::text_top_of_file().to_string(),
                msg::text_top_of_file_short().to_string(),
            ),
            &crate::document::spoken_line(after, line_at(after)),
        )?,
        EditKey::BottomOfFile => edge_of_file(
            wording.message(
                msg::text_bottom_of_file().to_string(),
                msg::text_bottom_of_file_short().to_string(),
            ),
            &crate::document::spoken_line(after, line_at(after)),
        )?,
        EditKey::DeleteBackward => {
            let deleted = deleted_before_caret(before, after);
            if deleted.is_empty() {
                return None;
            }
            deleted
        }
        EditKey::DeleteWordBackward => {
            let deleted = deleted_before_caret(before, after);
            if deleted.trim().is_empty() {
                return None;
            }
            deleted.trim().to_owned()
        }
        EditKey::SelectAll => {
            let lines = selection_lines(&selected_text(after), plain_edit);
            if lines.is_empty() {
                return None;
            }
            wording.selection(msg::selection_added(), &lines.join("\n"), true)
        }
        EditKey::ChangeCase => {
            let lines = selection_lines(&selected_text(after), plain_edit);
            if lines.is_empty() {
                return None;
            }
            lines.join("\n")
        }
        // JAWS's messages: short above Beginner ("Copied", "cut", "Pasted" [obs, 599/s3, s19,
        // s6]), none at Advanced [obs, 609/s3, s6, s7, s19, s20].
        EditKey::Copy => {
            if selected_text(after).is_empty() {
                return None;
            }
            wording.message(
                msg::clipboard_copied_selection().to_string(),
                msg::clipboard_copied_selection_short().to_string(),
            )?
        }
        EditKey::Cut => {
            if before.is_none_or(|b| selected_text(b).is_empty()) {
                return None;
            }
            wording.message(
                msg::clipboard_cut_selection().to_string(),
                msg::clipboard_cut_selection_short().to_string(),
            )?
        }
        EditKey::Paste => wording.message(
            msg::clipboard_pasted().to_string(),
            msg::clipboard_pasted_short().to_string(),
        )?,
        EditKey::Undo => {
            wording.message(msg::edit_undo().to_string(), msg::edit_undo().to_string())?
        }
        EditKey::SayLine => {
            // A heading of Word's with its level [obs, 518/s1].
            let line = crate::document::spoken_line(after, line_at(after).trim().to_owned());
            if line.trim().is_empty() {
                field.to_owned()
            } else {
                // After the mark of a misspelled word in it [obs, 567/s3].
                format!(
                    "{field}\n{}{}",
                    misspelled_mark(after).unwrap_or_default(),
                    line.trim()
                )
            }
        }
    };
    crate::document::around_line(key, before, after, said)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(text: &str, caret: usize, selection: Option<(usize, usize)>) -> TextContext {
        TextContext {
            text: text.to_owned(),
            caret,
            selection,
            font: None,
            word: None,
            misspelled: Vec::new(),
            structure: None,
            line: None,
        }
    }

    #[test]
    fn ordinary_removal_requires_exact_contiguous_native_change() {
        for (before, after, backward, expected) in [
            (
                ctx("A😀e\u{301}Z", 4, None),
                ctx("A😀Z", 2, None),
                true,
                true,
            ),
            (
                ctx("A😀e\u{301}Z", 2, None),
                ctx("A😀Z", 2, None),
                false,
                true,
            ),
            (
                ctx("A😀e\u{301}Z", 1, Some((1, 4))),
                ctx("AZ", 1, None),
                true,
                true,
            ),
            (
                ctx("A😀e\u{301}Z", 4, Some((1, 4))),
                ctx("AZ", 1, None),
                false,
                true,
            ),
            (
                ctx("A😀e\u{301}Z", 4, None),
                ctx("A😀e\u{301}Z", 2, None),
                true,
                false,
            ),
            (
                ctx("A😀e\u{301}Z", 4, None),
                ctx("B😀Z", 2, None),
                true,
                false,
            ),
            (
                ctx("A😀e\u{301}Z", 4, None),
                ctx("A😀X", 2, None),
                true,
                false,
            ),
            (
                ctx("A😀e\u{301}Z", 2, None),
                ctx("A😀e\u{301}Z", 2, None),
                false,
                false,
            ),
            (
                ctx("A😀e\u{301}Z", 2, None),
                ctx("A😀Z", 1, None),
                false,
                false,
            ),
            (
                ctx("A😀e\u{301}Z", 4, Some((2, 2))),
                ctx("A😀Z", 2, None),
                true,
                false,
            ),
            (
                ctx("A😀e\u{301}Z", 4, None),
                ctx("A😀Z", 2, Some((1, 2))),
                true,
                false,
            ),
            (
                ctx("A😀e\u{301}Z", 6, None),
                ctx("A😀Z", 2, None),
                true,
                false,
            ),
        ] {
            assert_eq!(
                ordinary_removal_observed(&before, &after, backward),
                expected
            );
        }
    }

    /// Say Word: a field that reports no words (a WinForms edit) reads the run between spaces,
    /// "Hello,", one that does splits off punctuation, and a caret on a space reads nothing
    /// [obs, 974/s15, s22; 756/s9].
    #[test]
    fn say_word_follows_the_fields_words() {
        let mut field = ctx("Hello, world.", 1, None);
        assert_eq!(word_around(&field), "Hello,");
        field.word = Some((0, 5));
        assert_eq!(word_around(&field), "Hello");
        field.caret = 6;
        assert_eq!(word_around(&field), "");
    }

    /// The caret's line, its range and its character, found within the line, are what the
    /// whole text as characters gave: every caret of texts with `\r\n`, bare `\r` and `\n`
    /// breaks, empty lines, letters of several bytes, and a caret past the end.
    #[test]
    fn the_carets_line_is_found_within_it() {
        let oracle = |context: &TextContext| {
            let text: Vec<char> = context.text.chars().collect();
            let caret = context.caret.min(text.len());
            let start = text
                .get(..caret)
                .and_then(|before| before.iter().rposition(|c| is_line_break(*c)))
                .map_or(0, |i| i + 1);
            let end = text
                .get(caret..)
                .and_then(|after| after.iter().position(|c| is_line_break(*c)))
                .map_or(text.len(), |i| caret + i);
            let line: String = text.get(start..end).unwrap_or_default().iter().collect();
            ((start, end), line, text.get(context.caret).copied())
        };
        for text in [
            "",
            "one line",
            "first\r\nsecond\r\n\r\nfourth",
            "Türkçe ğüş\rikinci\r",
            "a\nb\u{2028}c 𝄞 d\n",
        ] {
            for caret in 0..text.chars().count() + 3 {
                let context = ctx(text, caret, None);
                let ((start, end), line, at) = oracle(&context);
                assert_eq!(line_range(&context), (start, end), "{text:?} {caret}");
                assert_eq!(line_at(&context), line, "{text:?} {caret}");
                assert_eq!(char_at(&context), at, "{text:?} {caret}");
            }
        }
    }

    /// Ctrl+Home says "top of file" and the line, "top" at Intermediate, the line alone at
    /// Advanced [obs, 660/s4, 668/s4, 669/s4].
    #[test]
    fn the_top_of_a_file_is_said_by_the_level() {
        let top = ctx("first\nsecond", 0, None);
        let level = |selection: bool, messages: bool, short: bool| Wording {
            selection,
            messages,
            short,
        };
        let said = |wording| speech_in(EditKey::TopOfFile, None, &top, "", true, wording);
        assert_eq!(
            said(Wording::default()).as_deref(),
            Some("top of file\nfirst")
        );
        assert_eq!(said(level(true, true, true)).as_deref(), Some("top\nfirst"));
        assert_eq!(said(level(false, false, true)).as_deref(), Some("first"));
    }

    /// A line holding a word the field marks misspelled is read after JAWS's mark, "‹Misspelled
    /// › ada"; the line before it, without [obs, 284/s9].
    #[test]
    fn a_misspelled_line_is_marked() {
        let mut field = ctx("Dear ada\nyours", 2, None);
        field.misspelled = vec![(5, 8)];
        assert_eq!(
            speech(EditKey::Line, None, &field, "").as_deref(),
            Some("\u{1d}Misspelled \u{1e} Dear ada")
        );
        field.caret = 10;
        assert_eq!(
            speech(EditKey::Line, None, &field, "").as_deref(),
            Some("yours")
        );
    }

    /// A selection that shrinks says what left it: "Unselected" and the line, the word and
    /// "Unselected"; a plain Win32 edit reads a selection's first line only [obs, 529/s3,
    /// s9, s14].
    #[test]
    fn a_shrinking_selection_says_what_was_unselected() {
        let text = "one two\nthree";
        let lines = speech(
            EditKey::SelectMore,
            Some(&ctx(text, 13, Some((0, 13)))),
            &ctx(text, 8, Some((0, 8))),
            "",
        );
        assert_eq!(lines.as_deref(), Some("Unselected\nthree"));
        let word = speech(
            EditKey::SelectWord,
            Some(&ctx(text, 7, Some((0, 7)))),
            &ctx(text, 4, Some((0, 4))),
            "",
        );
        assert_eq!(word.as_deref(), Some("two\nUnselected"));
        let unchanged = ctx(text, 4, Some((0, 4)));
        assert_eq!(
            speech(EditKey::SelectMore, Some(&unchanged), &unchanged, ""),
            None
        );
        let all = ctx(text, 13, Some((0, 13)));
        assert_eq!(
            speech_in(EditKey::SelectAll, None, &all, "", true, Wording::default()).as_deref(),
            Some("selected\none two")
        );
    }

    /// A paragraph is read from its first line, wherever in it the caret is; a blank line
    /// starts the next [obs, 504/s15].
    #[test]
    fn paragraphs_read_their_first_line() {
        let text = "one\r\ntwo\r\n\r\nthree\r\nfour";
        assert_eq!(paragraph_first_line(&ctx(text, 6, None)), "one");
        assert_eq!(paragraph_first_line(&ctx(text, 0, None)), "one");
        assert_eq!(paragraph_first_line(&ctx(text, 18, None)), "three");
        assert_eq!(paragraph_first_line(&ctx("a\rb", 2, None)), "a");
    }

    /// Ctrl+Backspace reads the word it deleted, without its space (JAWS on the dev box).
    #[test]
    fn ctrl_backspace_reads_the_deleted_word() {
        let before = ctx("of the viewer test ", 19, None);
        let after = ctx("of the viewer ", 14, None);
        assert_eq!(
            speech(EditKey::DeleteWordBackward, Some(&before), &after, "").as_deref(),
            Some("test")
        );
    }

    #[test]
    fn observed_caret_reads_complete_cluster_without_changing_scalar_coordinate() {
        let text = "Ae\u{301}👩\u{200d}💻נ\u{64e}\r\n";
        for (offset, expected) in [
            (1, "e\u{301}"),
            (2, "e\u{301}"),
            (3, "👩\u{200d}💻"),
            (5, "👩\u{200d}💻"),
            (6, "נ\u{64e}"),
            (7, "נ\u{64e}"),
            (8, "\r"),
            (9, "\n"),
        ] {
            let context = ctx(text, offset, None);
            assert_eq!(
                speech(EditKey::Character, None, &context, "").as_deref(),
                Some(expected)
            );
            assert_eq!(context.caret, offset);
        }
        assert!(single_grapheme("👩\u{200d}💻"));
        assert!(single_grapheme("e\u{301}"));
        assert!(!single_grapheme("ab"));
        assert!(!single_grapheme(""));
    }

    #[test]
    fn review_clusters_preserve_scalar_coordinates_in_mixed_script() {
        let text = "A😀e\u{301}אב👩\u{200d}💻";
        let expected = [
            (0, "A"),
            (1, "😀"),
            (2, "e\u{301}"),
            (4, "א"),
            (5, "ב"),
            (6, "👩\u{200d}💻"),
        ];
        let mut column = None;
        for (start, cluster) in expected {
            let actual = review_grapheme_step(text, column, true);
            assert_eq!(actual, Some((start, cluster)));
            column = actual.map(|(start, _)| start);
        }
        assert_eq!(
            review_grapheme_step(text, column, true),
            Some((6, "👩\u{200d}💻"))
        );
        for (start, cluster) in expected.into_iter().rev().skip(1) {
            let actual = review_grapheme_step(text, column, false);
            assert_eq!(actual, Some((start, cluster)));
            column = actual.map(|(start, _)| start);
        }
        assert_eq!(grapheme_at_scalar(text, 3), Some((2, "e\u{301}")));
        assert_eq!(grapheme_at_scalar(text, 7), Some((6, "👩\u{200d}💻")));
        assert_eq!(grapheme_at_scalar(text, 9), None);
        assert_eq!(review_grapheme_step("", None, true), None);
        assert_eq!(review_grapheme_step(text, None, false), None);
        assert_eq!(review_grapheme_step("🇮🇱🇺🇸", Some(0), true), Some((2, "🇺🇸")));
        assert_eq!(grapheme_at_scalar("ن\u{64e}", 1), Some((0, "ن\u{64e}")));
    }

    #[test]
    fn logical_review_line_column_handles_crlf_and_cluster_interiors() {
        let text = "Ae\u{301}\r\n😀ن\u{64e}";
        for (caret, expected_line, expected_column) in [
            (0, 0, 0),
            (1, 0, 1),
            (2, 0, 1),
            (3, 0, 3),
            (4, 0, 3),
            (5, 1, 0),
            (6, 1, 1),
            (7, 1, 1),
            (8, 1, 3),
        ] {
            let context = ctx(text, caret, None);
            let (lines, line) = lines_and_caret_line(&context);
            assert_eq!(line, expected_line);
            assert_eq!(
                lines
                    .get(line)
                    .and_then(|text| review_line_column(&context, line, text)),
                Some(expected_column)
            );
            assert_eq!(context.caret, caret);
        }
        let invalid = ctx(text, 9, None);
        assert_eq!(review_line_column(&invalid, 1, "😀ن\u{64e}"), None);
    }

    #[test]
    fn selection_feedback_does_not_claim_delta_across_changed_text() {
        let before = ctx("A😀e\u{301}אב", 1, Some((1, 4)));
        assert_eq!(
            selection_change(Some(&before), &ctx("A😀e\u{301}אב", 0, Some((0, 4)))),
            ("A".to_owned(), String::new())
        );
        assert_eq!(
            selection_change(Some(&before), &ctx("A😀e\u{301}אב", 4, Some((2, 4)))),
            (String::new(), "😀".to_owned())
        );
        for invalid in [
            ctx("B😀e\u{301}אב", 0, Some((0, 4))),
            ctx("A😀e\u{301}אב", 0, Some((0, 99))),
            ctx("A😀e\u{301}אב", 99, Some((0, 4))),
        ] {
            assert_eq!(
                selection_change(Some(&before), &invalid),
                (String::new(), String::new())
            );
        }
    }

    #[test]
    fn native_replacement_requires_original_receipt_and_observed_effect(
    ) -> Result<(), crate::semantic_contract::ErrorCode> {
        use crate::semantic_contract::*;
        let at = |nanos| MonoInstant {
            clock: ClockId::FIRST,
            nanos,
        };
        let scope = Scope {
            session: SessionId::FIRST,
            provider: Some(ProviderInstanceId::FIRST),
            process: Some(ProcessIncarnation::FIRST),
            window: Some(WindowIncarnation::FIRST),
            root: None,
            document: None,
            focus: Some(FocusGeneration::FIRST),
        };
        let object = ObjectRef {
            scope: ObjectScope {
                session: scope.session,
                provider: ProviderInstanceId::FIRST,
                process: ProcessIncarnation::FIRST,
                window: WindowIncarnation::FIRST,
                root: None,
                generation: ObjectGeneration::FIRST,
            },
            token: ObjectToken::FIRST,
        };
        let prior = TextRevisionRef {
            object,
            revision: TextRevision::FIRST,
        };
        let next = TextRevisionRef {
            object,
            revision: prior.revision.checked_next().ok_or(ErrorCode::Fault)?,
        };
        let initial = ScopeState {
            scope,
            object: Some(object),
            revision: None,
            text_revision: Some(prior),
        };
        let range = TextRange::numeric(prior, OffsetUnit::Utf16, 1, 5)?;
        for scenario in 0..9 {
            let request = RequestMeta {
                id: RequestId::FIRST,
                scope,
                target: RequestTarget::Object(object),
                required_match: ScopeMatch::TextRevision,
                revision: None,
                text_revision: Some(prior),
                deadline: at(100),
                budget: Budget {
                    max_items: 8,
                    max_bytes: 4096,
                    max_depth: 1,
                },
                cancellation: CancellationToken::new(),
                capability: Capability::Edit,
            };
            let dispatch = request.begin_action(
                &initial,
                at(10),
                CapabilityState::Supported,
                Permission::Granted,
                Sensitivity::Ordinary,
                ActionAuthorization::Ordinary,
            )?;
            let mut current = ScopeState {
                text_revision: Some(next),
                ..initial
            };
            if scenario == 5 {
                current.scope.focus = FocusGeneration::FIRST.checked_next();
            }
            let evidence = EffectEvidence {
                request: if scenario == 4 {
                    RequestId::FIRST.checked_next().ok_or(ErrorCode::Fault)?
                } else {
                    request.id
                },
                target: object,
                observed_at: at(20),
                revision: None,
                text_revision: Some(next),
            };
            let before = ctx("A😀e\u{301}אב", 1, Some((1, 4)));
            let after = ctx(
                match scenario {
                    1 => "Bאב",
                    2 => "A😀e\u{301}אב",
                    _ => "Aאב",
                },
                1,
                if scenario == 6 { None } else { Some((1, 1)) },
            );
            if scenario == 8 {
                request.cancellation.cancel();
            }
            let result = finish_observed_replacement(
                dispatch,
                &current,
                at(21),
                if scenario == 3 {
                    NativeReceipt::DispatchUnknown
                } else {
                    NativeReceipt::ReportedSuccess
                },
                evidence,
                ObservedReplacement {
                    before: before.semantic_text_view(prior, Sensitivity::Ordinary)?,
                    after: after.semantic_text_view(next, Sensitivity::Ordinary)?,
                    original_range: range,
                    replacement: "",
                    sensitivity: if scenario == 7 {
                        Sensitivity::Protected
                    } else {
                        Sensitivity::Ordinary
                    },
                },
            );
            assert_eq!(
                matches!(result, ActionOutcome::Observed(_)),
                scenario == 0,
                "scenario {scenario}"
            );
        }
        Ok(())
    }

    #[test]
    fn native_selection_requires_exact_range_direction_and_receipt(
    ) -> Result<(), crate::semantic_contract::ErrorCode> {
        use crate::semantic_contract::*;
        let at = |nanos| MonoInstant {
            clock: ClockId::FIRST,
            nanos,
        };
        let scope = Scope {
            session: SessionId::FIRST,
            provider: Some(ProviderInstanceId::FIRST),
            process: Some(ProcessIncarnation::FIRST),
            window: Some(WindowIncarnation::FIRST),
            root: None,
            document: None,
            focus: Some(FocusGeneration::FIRST),
        };
        let object = ObjectRef {
            scope: ObjectScope {
                session: scope.session,
                provider: ProviderInstanceId::FIRST,
                process: ProcessIncarnation::FIRST,
                window: WindowIncarnation::FIRST,
                root: None,
                generation: ObjectGeneration::FIRST,
            },
            token: ObjectToken::FIRST,
        };
        let revision = TextRevisionRef {
            object,
            revision: TextRevision::FIRST,
        };
        let initial = ScopeState {
            scope,
            object: Some(object),
            revision: None,
            text_revision: Some(revision),
        };
        let range = TextRange::numeric(revision, OffsetUnit::Utf16, 1, 5)?;
        for scenario in 0..10 {
            let request = RequestMeta {
                id: RequestId::FIRST,
                scope,
                target: RequestTarget::Object(object),
                required_match: ScopeMatch::TextRevision,
                revision: None,
                text_revision: Some(revision),
                deadline: at(100),
                budget: Budget {
                    max_items: 8,
                    max_bytes: 4096,
                    max_depth: 1,
                },
                cancellation: CancellationToken::new(),
                capability: Capability::Select,
            };
            let dispatch = request.begin_action(
                &initial,
                at(10),
                CapabilityState::Supported,
                Permission::Granted,
                Sensitivity::Ordinary,
                ActionAuthorization::Ordinary,
            )?;
            let mut current = initial;
            if scenario == 6 {
                current.scope.focus = FocusGeneration::FIRST.checked_next();
            }
            let evidence = EffectEvidence {
                request: request.id,
                target: object,
                observed_at: at(20),
                revision: None,
                text_revision: Some(revision),
            };
            let before = ctx("A😀e\u{301}אב", 4, Some((4, 4)));
            let after = ctx(
                if scenario == 4 {
                    "B😀e\u{301}אב"
                } else {
                    "A😀e\u{301}אב"
                },
                if scenario == 3 { 4 } else { 1 },
                Some((1, 4)),
            );
            let mut after_view = after.semantic_text_view(revision, Sensitivity::Ordinary)?;
            after_view.selection = Selection::Range {
                range: if scenario == 5 {
                    TextRange::numeric(revision, OffsetUnit::Utf16, 2, 5)?
                } else {
                    range
                },
                direction: match scenario {
                    1 | 2 => Fact::Unknown,
                    7 => Fact::Known(SelectionDirection::Forward),
                    _ => Fact::Known(SelectionDirection::Backward),
                },
            };
            if scenario == 8 {
                request.cancellation.cancel();
            }
            let result = finish_observed_selection(
                dispatch,
                &current,
                at(21),
                if scenario == 9 {
                    NativeReceipt::DispatchUnknown
                } else {
                    NativeReceipt::ReportedSuccess
                },
                evidence,
                ObservedSelection {
                    before: before.semantic_text_view(revision, Sensitivity::Ordinary)?,
                    after: after_view,
                    original_range: range,
                    direction: if scenario == 1 {
                        None
                    } else {
                        Some(SelectionDirection::Backward)
                    },
                    sensitivity: Sensitivity::Ordinary,
                },
            );
            assert_eq!(
                matches!(result, ActionOutcome::Observed(_)),
                scenario == 0 || scenario == 1,
                "selection scenario {scenario}"
            );
        }
        Ok(())
    }

    #[test]
    fn selected_backspace_reports_exact_unicode_removal_in_both_directions() {
        let text = "A😀e\u{301}אב";
        let after = ctx("Aאב", 1, None);
        for caret in [1, 4] {
            let before = ctx(text, caret, Some((1, 4)));
            assert_eq!(deleted_before_caret(Some(&before), &after), "😀e\u{301}");
            assert_eq!(
                speech(EditKey::DeleteBackward, Some(&before), &after, "").as_deref(),
                Some("😀e\u{301}")
            );
        }
    }

    #[test]
    fn selected_backspace_does_not_infer_removal_from_length_or_caret_alone() {
        let before = ctx("A😀e\u{301}אב", 1, Some((1, 4)));
        for after in [
            ctx("Bאב", 1, None),
            ctx("Aאג", 1, None),
            ctx("Aאב", 2, None),
            ctx("Aאב", 1, Some((1, 2))),
            ctx("A😀e\u{301}אב", 1, Some((1, 4))),
        ] {
            assert_eq!(deleted_before_caret(Some(&before), &after), "");
        }
        let invalid = ctx("abc", 1, Some((1, 99)));
        assert_eq!(deleted_before_caret(Some(&invalid), &ctx("a", 1, None)), "");
    }

    /// A word move says the word it reaches, and at a line's end the line break, which the
    /// synthesizer says as "blank" [obs, 320/s11-s12].
    #[test]
    fn a_word_move_to_a_line_end_reads_the_line_break() {
        let text = "fn main() {\r\n    let total";
        let at_end = speech(EditKey::Word, None, &ctx(text, 11, None), "");
        assert_eq!(at_end.as_deref(), Some("\n"));
        assert_eq!(crate::pronounce::character("\n"), "blank");
        assert_eq!(
            speech(EditKey::Word, None, &ctx(text, 17, None), "").as_deref(),
            Some("let")
        );
    }

    /// Say All in a document: from the caret's line, whatever the caret's column, to the last
    /// line, without empty lines.
    #[test]
    fn say_all_reads_from_the_carets_line() {
        let text = "First line\nSecond line\n\nLast line\n";
        assert_eq!(
            lines_from_caret(&ctx(text, 14, None)),
            vec![(11, "Second line".to_owned()), (24, "Last line".to_owned())]
        );
        // A Windows line break is one break.
        assert_eq!(
            lines_from_caret(&ctx("one\r\n\r\n  two", 0, None)),
            vec![(0, "one".to_owned()), (7, "two".to_owned())]
        );
        assert_eq!(lines_from_caret(&ctx(text, 0, None)).len(), 3);
        assert!(lines_from_caret(&ctx("", 0, None)).is_empty());
    }

    /// By sentence, Say All reads from the caret's sentence, each with its offset; a line
    /// without a sentence mark is one.
    #[test]
    fn say_all_by_sentence_reads_from_the_carets_sentence() {
        let text = "Intro\nSay All reads this. It has three sentences. The last one ends here.\n";
        assert_eq!(
            sentences_from_caret(&ctx(text, 0, None)),
            vec![
                (0, "Intro".to_owned()),
                (6, "Say All reads this.".to_owned()),
                (26, "It has three sentences.".to_owned()),
                (50, "The last one ends here.".to_owned()),
            ]
        );
        // The caret in the second sentence: from its start.
        assert_eq!(
            sentences_from_caret(&ctx(text, 30, None)).first(),
            Some(&(26, "It has three sentences.".to_owned()))
        );
    }

    /// Windows 11 Notepad (JAWS on the dev box): Home reads its character, Ctrl+Home and
    /// Ctrl+End name the file's ends.
    #[test]
    fn a_document_names_its_ends_and_reads_home() {
        let text = "First line\rSecond\r";
        assert_eq!(
            EditKey::Silent.in_document(Key::Home, false),
            EditKey::Character
        );
        assert_eq!(
            EditKey::Silent.in_document(Key::End, false),
            EditKey::Silent
        );
        let top = EditKey::Line.in_document(Key::Home, true);
        assert_eq!(
            speech(top, None, &ctx(text, 0, None), "").as_deref(),
            Some("top of file\nFirst line")
        );
        let bottom = EditKey::Line.in_document(Key::End, true);
        assert_eq!(
            speech(bottom, None, &ctx(text, 18, None), "").as_deref(),
            Some("Bottom of file")
        );
    }

    /// Windows 11 Notepad's words (UIA): Ctrl+Right stops at "line", then at "," alone
    /// (JAWS on the dev box: "line", ",", "with").
    #[test]
    fn a_fields_own_word_unit_decides_words() {
        let text = "Second line, with";
        let at = |caret: usize, word: (usize, usize)| TextContext {
            word: Some(word),
            misspelled: Vec::new(),
            ..ctx(text, caret, None)
        };
        assert_eq!(word_at(&at(7, (7, 11)), false), "line");
        assert_eq!(word_at(&at(11, (11, 13)), false), ",");
        assert_eq!(word_around(&at(9, (7, 11))), "line");
        // Without a word unit, a word runs to the next space.
        assert_eq!(word_at(&ctx(text, 7, None), false), "line,");
    }

    /// A plain Win32 edit's word is the whole run around the caret between spaces and hyphens,
    /// wherever in it the edit stopped; nothing at the text's end [obs, 1037/s5-s14].
    #[test]
    fn a_plain_edits_word_is_the_run_around_the_caret() {
        let text = "C:\\Users\\Ada\\Downloads or https://example.org/a-b";
        let at = |caret: usize| TextContext {
            word: Some((caret, caret + 1)),
            misspelled: Vec::new(),
            ..ctx(text, caret, None)
        };
        assert_eq!(word_at(&at(1), true), "C:\\Users\\Ada\\Downloads");
        assert_eq!(word_at(&at(9), true), "C:\\Users\\Ada\\Downloads");
        assert_eq!(word_at(&at(26), true), "https://example.org/a");
        assert_eq!(word_at(&at(48), true), "b");
        assert_eq!(word_at(&ctx(text, 49, None), true), "");
    }

    // The 305 sequence on the field "Ada" (caret at the end after the reset End key).
    #[test]
    fn edit_review_sequence() {
        let field = "Name:  \u{1d} Edit \u{1e} ";
        // s1 Home: silent.
        assert_eq!(
            speech(EditKey::Silent, None, &ctx("Ada", 0, None), field),
            None
        );
        // s2 Right: "d".
        assert_eq!(
            speech(EditKey::Character, None, &ctx("Ada", 1, None), field).as_deref(),
            Some("d")
        );
        // s3 Shift+Right: "d | selected".
        let s3 = ctx("Ada", 2, Some((1, 2)));
        assert_eq!(
            speech(
                EditKey::SelectCharacter,
                Some(&ctx("Ada", 1, None)),
                &s3,
                field
            )
            .as_deref(),
            Some("d\nselected")
        );
        // s4 Shift+End: "selected | a".
        let s4 = ctx("Ada", 3, Some((1, 3)));
        assert_eq!(
            speech(EditKey::SelectMore, Some(&s3), &s4, field).as_deref(),
            Some("selected\na")
        );
        // s6 Backspace at the end: "a".
        assert_eq!(
            speech(
                EditKey::DeleteBackward,
                Some(&ctx("Ada", 3, None)),
                &ctx("Ad", 2, None),
                field
            )
            .as_deref(),
            Some("a")
        );
        // s8 Delete at the start: the character now at the caret, "d".
        assert_eq!(
            speech(EditKey::DeleteForward, None, &ctx("d", 0, None), field).as_deref(),
            Some("d")
        );
        // s9 Insert+Up: "Name: ‹ Edit › | d".
        assert_eq!(
            speech(EditKey::SayLine, None, &ctx("d", 0, None), field).as_deref(),
            Some("Name:  \u{1d} Edit \u{1e} \nd")
        );
        // s15 Insert+Up on an empty field: the field alone.
        assert_eq!(
            speech(
                EditKey::SayLine,
                None,
                &ctx("", 0, None),
                "Notes:  \u{1d} Edit \u{1e} "
            )
            .as_deref(),
            Some("Notes:  \u{1d} Edit \u{1e} ")
        );
    }

    /// Ctrl+Right in a page's text area and in vscode.dev's editor, JAWS on the dev box:
    /// "lazy", "dog", ",", "then"; "use", "std", "::", "collections", "::", "HashMap", ";".
    #[test]
    fn a_page_fields_words_stop_at_punctuation() {
        let word = |text: &str, caret: usize| {
            let at = |c: usize| TextContext {
                word: web_word_at(text, c),
                misspelled: Vec::new(),
                ..ctx(text, c, None)
            };
            word_at(&at(caret), false)
        };
        let prose = "the lazy dog, then";
        assert_eq!(word(prose, 9), "dog");
        assert_eq!(word(prose, 12), ",");
        assert_eq!(word(prose, 14), "then");
        let code = "use std::collections::HashMap;";
        let stops: Vec<String> = [0, 4, 7, 9, 20, 22, 29]
            .iter()
            .map(|&c| word(code, c))
            .collect();
        assert_eq!(
            stops,
            ["use", "std", "::", "collections", "::", "HashMap", ";"]
        );
        assert_eq!(word("    let mut counts: usize", 12), "counts");
        assert_eq!(word("I can't stop", 2), "can't");
        assert_eq!(word("rose 3.5% last", 5), "3.5");
        assert_eq!(word("rose 3.5% last", 8), "%");
        assert_eq!(web_word_at("a b", 1), None);
    }

    /// Ctrl+Home that moved nothing says nothing [obs, 1208/s2]; one that moved the caret, or
    /// only took a selection away (after Ctrl+A), says the top and the line [obs, 660/s11].
    #[test]
    fn ctrl_home_that_moved_nothing_says_nothing() {
        let text = "first line\nsecond line";
        let top = ctx(text, 0, None);
        assert_eq!(speech(EditKey::TopOfFile, Some(&top), &top, ""), None);
        let selected = ctx(text, 0, Some((0, 22)));
        assert!(speech(EditKey::TopOfFile, Some(&selected), &top, "")
            .is_some_and(|s| s.contains("first line")));
        let below = ctx(text, 14, None);
        assert!(speech(EditKey::TopOfFile, Some(&below), &top, "")
            .is_some_and(|s| s.contains("first line")));
    }

    /// A text area's line as shown, where the platform reads the field's own line: its wrapped
    /// first line is two, "The reading room opens at", then "nine on weekdays." [obs,
    /// 1208/s3, s4]; without that read, the written line whole.
    #[test]
    fn a_wrapped_line_is_read_as_shown() {
        let text = "The reading room opens at nine on weekdays.\nQuiet please.";
        let shown = |caret: usize, line: (usize, usize)| TextContext {
            line: Some(line),
            ..ctx(text, caret, None)
        };
        assert_eq!(
            line_at(&shown(0, (0, 26))).trim_end(),
            "The reading room opens at"
        );
        assert_eq!(line_at(&shown(26, (26, 44))), "nine on weekdays.");
        assert_eq!(line_at(&shown(44, (44, 57))), "Quiet please.");
        assert_eq!(
            line_at(&ctx(text, 26, None)),
            "The reading room opens at nine on weekdays."
        );
        // A line past the text is not taken.
        assert_eq!(line_at(&shown(44, (90, 95))), "Quiet please.");
        // Nor one that no longer holds the caret, which the engine moved itself (Alt+Down,
        // Say All, a selection's end), nor one with a line break inside it (a provider's
        // paragraph for a line): the text between line breaks is read.
        assert_eq!(line_at(&shown(44, (0, 26))), "Quiet please.");
        assert_eq!(line_at(&shown(44, (26, 44))), "Quiet please.");
        assert_eq!(
            line_at(&shown(0, (0, 57))),
            "The reading room opens at nine on weekdays."
        );
        // A Win32 edit's line ends in "\r\n": its own break, not one inside it.
        let crlf = "Opens at nine on\r\nweekdays.";
        let edit = TextContext {
            line: Some((0, 18)),
            ..ctx(crlf, 3, None)
        };
        assert_eq!(line_at(&edit), "Opens at nine on");
        let wrapped = TextContext {
            line: Some((0, 9)),
            ..ctx(crlf, 3, None)
        };
        assert_eq!(line_at(&wrapped).trim_end(), "Opens at");
    }

    #[test]
    fn lines_and_words_in_multiline_text() {
        let text = "first line\r\nsecond line";
        assert_eq!(line_at(&ctx(text, 3, None)), "first line");
        assert_eq!(line_at(&ctx(text, 14, None)), "second line");
        assert_eq!(word_at(&ctx(text, 12, None), false), "second");
        // A line break is a character: an empty history entry, spoken "blank" [obs, 307/s36].
        let at_break = speech(EditKey::Character, None, &ctx(text, 10, None), "");
        assert_eq!(at_break.as_deref(), Some("\r"));
        assert_eq!(crate::pronounce::character("\r"), "blank");
    }

    /// Delete with nothing after the caret: "blank" on an empty line [obs, 1142/s7], nothing
    /// at the end of a line with text on it [obs, 1146/s11]. End in a page's field: the line
    /// break, whatever the caret read says [obs, 1147/s3].
    #[test]
    fn the_texts_end_is_said_only_on_an_empty_line() {
        let speech = |key, text: &str, caret| speech(key, None, &ctx(text, caret, None), "");
        assert_eq!(speech(EditKey::DeleteForward, "Izmir", 5), None);
        assert_eq!(
            speech(EditKey::DeleteForward, "Izmir\n", 6).as_deref(),
            Some("\n")
        );
        assert_eq!(speech(EditKey::LineEnd, "Izmir", 0).as_deref(), Some("\n"));
        // Home: the line's first character, whatever the caret read says [obs, 1149/s7]; the
        // misspelled mark first where the field marks the word.
        assert_eq!(
            speech(EditKey::LineStart, "Izmira ", 7).as_deref(),
            Some("I")
        );
        let mut marked = ctx("Izmira ", 7, None);
        marked.misspelled = vec![(0, 6)];
        let said = super::speech(EditKey::LineStart, None, &marked, "");
        assert_eq!(
            said.as_deref(),
            Some(format!("\u{1d}{} \u{1e}\nI", msg::misspelled()).as_str())
        );
    }

    /// RichEdit (Windows 11 Notepad) separates lines with a bare `\r`: Up and Down must read
    /// each line, not the first one.
    #[test]
    fn carriage_return_lines() {
        let text = "fn main() {\r    let x = 1;\r}";
        assert_eq!(line_at(&ctx(text, 0, None)), "fn main() {");
        assert_eq!(line_at(&ctx(text, 12, None)), "    let x = 1;");
        assert_eq!(line_at(&ctx(text, 27, None)), "}");
        assert_eq!(
            speech(EditKey::Line, None, &ctx(text, 12, None), "").as_deref(),
            Some("let x = 1;")
        );
        assert_eq!(text_lines(text), ["fn main() {", "    let x = 1;", "}"]);
        assert_eq!(text_lines("a\r\nb\nc"), ["a", "b", "c"]);
    }

    /// User report: selecting several lines (Ctrl+A, Ctrl+Shift+End) must speak all of them.
    #[test]
    fn multi_line_selections_are_spoken_whole() {
        let text = "first\rsecond\rthird";
        let all = ctx(text, 0, Some((0, 18)));
        assert_eq!(
            speech(EditKey::SelectAll, None, &all, "").as_deref(),
            Some("selected\nfirst\nsecond\nthird")
        );
        let before = ctx(text, 6, None);
        let to_end = ctx(text, 18, Some((6, 18)));
        assert_eq!(
            speech(EditKey::SelectMore, Some(&before), &to_end, "").as_deref(),
            Some("selected\nsecond\nthird")
        );
    }

    /// A console's rows are padded to its width: Backspace keeps the text's length, and the
    /// caret coming back tells what went (Windows Terminal, dev box, 2026-10-17).
    #[test]
    fn backspace_in_a_padded_console_row_says_the_deleted_character() {
        let before = ctx("> echo abc    ", 9, None);
        let after = ctx("> echo ac     ", 8, None);
        assert_eq!(
            speech(EditKey::DeleteBackward, Some(&before), &after, "").as_deref(),
            Some("b")
        );
    }
}

/// `text`'s sentences, as byte ranges without the spaces between them: a sentence ends at
/// ".", "!" or "?" before a space or the text's end ("Hello, world." | "Is it done?" | "Yes!"
/// | "Wait; maybe: no." [obs, 510/s1-s3]).
pub fn sentences(text: &str) -> Vec<(usize, usize)> {
    sentence_ranges(text).collect()
}

/// The existing sentence rules, lazily yielding UTF-8 byte ranges.
/// No vector of ranges is required by a bounded reading producer.
pub(crate) fn sentence_ranges(text: &str) -> impl Iterator<Item = (usize, usize)> + '_ {
    let mut chars = text.char_indices().peekable();
    std::iter::from_fn(move || {
        let mut start = None;
        while let Some((i, c)) = chars.next() {
            if start.is_none() && !c.is_whitespace() {
                start = Some(i);
            }
            let next_is_space = chars.peek().is_none_or(|(_, n)| n.is_whitespace());
            if matches!(c, '.' | '!' | '?') && next_is_space {
                if let Some(s) = start.take() {
                    return Some((s, i + c.len_utf8()));
                }
            }
        }
        start.and_then(|s| {
            let end = s + text.get(s..).unwrap_or_default().trim_end().len();
            (end > s).then_some((s, end))
        })
    })
}

#[cfg(test)]
mod sentence_tests {
    use super::sentences;

    #[test]
    fn sentences_end_at_their_marks() {
        let text = "Hello, world. Is it done? Yes! Wait; maybe: no.";
        let found: Vec<&str> = sentences(text)
            .into_iter()
            .filter_map(|(s, e)| text.get(s..e))
            .collect();
        assert_eq!(
            found,
            ["Hello, world.", "Is it done?", "Yes!", "Wait; maybe: no."]
        );
        assert_eq!(sentences("  no mark at the end  "), [(2, 20)]);
        assert!(sentences("   ").is_empty());
    }
}
