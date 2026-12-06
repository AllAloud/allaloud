//! Resumable plain-paragraph primitive of the existing JAWS linearizer.
//! No AOM copy, normalized paragraph String, whole-line allocation or Vec.
//! Rich marks, ancestor context, tables and semantic units are separate
//! obligations: this primitive must not be used as an arbitrary window
//! linearizer or as permission to speak a transport fragment.
use crate::semantic_contract::{ErrorCode, DOCUMENT_PAGE_BYTES};

pub(super) fn is_plain_separator(c: char) -> bool {
    c.is_whitespace() || c.is_control()
}

/// The legacy wrap semantics, with no temporary vector when a consumer
/// needs only the next borrowed line.
pub(super) fn wrapped_lines(mut rest: &str, max: usize) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        if let Some((limit, _)) = rest.char_indices().nth(max) {
            if let Some(space) = rest.get(limit..).and_then(|tail| tail.find(' ')) {
                let (line, tail) = rest.split_at(limit + space);
                rest = tail.trim_start();
                return Some(line);
            }
        }
        Some(std::mem::take(&mut rest))
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlainLineProgress {
    /// Number of original UTF-8 bytes consumed from this input slice.
    pub consumed: usize,
    /// Initialized UTF-8 bytes in the caller's output slice.
    pub written: usize,
    /// A real legacy line boundary; output pieces without this flag must
    /// remain part of one logical line (even a very long unbroken word).
    pub line_end: bool,
    pub finished: bool,
}

/// Constant-space plain paragraph normalization/wrapping. Preserves the
/// legacy leading/trailing whitespace rule and wraps at the first ASCII
/// space at or after MAX_LINE_LENGTH Unicode scalars. All positions are
/// scalar boundaries; combining sequences are unchanged. The caller owns
/// input/output allocations and the original revision/fragment proof.
#[derive(Clone, Copy, Default)]
pub struct PlainParagraphStream {
    raw_started: bool,
    leading_space: bool,
    has_text: bool,
    pending_space: bool,
    last_whitespace: bool,
    line_chars: usize,
    line_nonempty: bool,
    finished: bool,
}

enum Emission {
    Written,
    Boundary,
    Full,
}

impl PlainParagraphStream {
    fn emit(&mut self, ch: char, output: &mut [u8], written: &mut usize) -> Emission {
        if ch == ' ' && self.line_chars >= super::MAX_LINE_LENGTH {
            self.line_chars = 0;
            self.line_nonempty = false;
            return Emission::Boundary;
        }
        let mut scalar = [0u8; 4];
        let bytes = ch.encode_utf8(&mut scalar).as_bytes();
        let Some(end) = written.checked_add(bytes.len()) else {
            return Emission::Full;
        };
        let Some(destination) = output.get_mut(*written..end) else {
            return Emission::Full;
        };
        destination.copy_from_slice(bytes);
        *written = end;
        // Only the threshold matters; arbitrarily long words remain bounded.
        self.line_chars = self
            .line_chars
            .saturating_add(1)
            .min(super::MAX_LINE_LENGTH);
        self.line_nonempty = true;
        Emission::Written
    }

    /// Process at most one bounded input page and one output slice. On
    /// partial progress retry with the unconsumed suffix, including an
    /// empty final suffix when trailing whitespace still needs output.
    /// Input is the raw field, not a separately allocated normalized copy.
    /// This supports ordinary plain text only; encountering a rich flow
    /// sentinel is an explicit unsupported outcome, not a clipped success.
    pub fn push(
        &mut self,
        input: &str,
        end_of_field: bool,
        output: &mut [u8],
    ) -> Result<PlainLineProgress, ErrorCode> {
        if output.len() < 4
            || output.len() > DOCUMENT_PAGE_BYTES
            || input.len() > DOCUMENT_PAGE_BYTES
        {
            return Err(ErrorCode::InvalidBudget);
        }
        if self.finished {
            return Err(ErrorCode::InvalidBoundary);
        }
        let mut progress = PlainLineProgress {
            consumed: 0,
            written: 0,
            line_end: false,
            finished: false,
        };
        for ch in input.chars() {
            if super::is_flow_mark(ch) {
                return Err(ErrorCode::Unsupported);
            }
            if is_plain_separator(ch) {
                if !self.raw_started {
                    self.leading_space = ch.is_whitespace();
                    self.raw_started = true;
                }
                if self.has_text {
                    self.pending_space = true;
                }
                self.last_whitespace = ch.is_whitespace();
                progress.consumed += ch.len_utf8();
                continue;
            }
            if self.leading_space || self.pending_space {
                match self.emit(' ', output, &mut progress.written) {
                    Emission::Full => return Ok(progress),
                    Emission::Written => {}
                    Emission::Boundary => {
                        self.leading_space = false;
                        self.pending_space = false;
                        progress.line_end = true;
                        return Ok(progress);
                    }
                }
                self.leading_space = false;
                self.pending_space = false;
            }
            match self.emit(ch, output, &mut progress.written) {
                Emission::Written => {}
                Emission::Full => return Ok(progress),
                // A non-separator scalar cannot be a wrap boundary.
                Emission::Boundary => return Err(ErrorCode::Fault),
            }
            self.raw_started = true;
            self.has_text = true;
            self.last_whitespace = false;
            progress.consumed += ch.len_utf8();
        }
        if !end_of_field {
            return Ok(progress);
        }
        if self.has_text && self.pending_space && self.last_whitespace {
            match self.emit(' ', output, &mut progress.written) {
                Emission::Full => return Ok(progress),
                Emission::Written => {}
                Emission::Boundary => progress.line_end = true,
            }
        }
        progress.line_end |= self.line_nonempty;
        progress.finished = true;
        self.finished = true;
        Ok(progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AomNode, Role, VirtualBuffer};

    fn compare(text: &str, chunk: usize, output_size: usize) -> Result<(), ErrorCode> {
        // Whole-tree reference and whole result are test-only allocations.
        let root = AomNode::new(1, Role::Paragraph).with_text(text);
        let reference = VirtualBuffer::from_aom_owned(root);
        let mut stream = PlainParagraphStream::default();
        let mut rest = text;
        let mut output = vec![0; output_size];
        let mut lines = Vec::new();
        let mut line = String::new();
        loop {
            let input = crate::semantic_contract::document_fragment_prefix(rest, chunk)?;
            let final_chunk = input.len() == rest.len();
            let step = stream.push(input, final_chunk, &mut output)?;
            let written = output.get(..step.written).ok_or(ErrorCode::Fault)?;
            line.push_str(std::str::from_utf8(written).map_err(|_| ErrorCode::InvalidBoundary)?);
            if step.line_end {
                lines.push(std::mem::take(&mut line));
            }
            rest = rest.get(step.consumed..).ok_or(ErrorCode::Fault)?;
            if step.finished {
                break;
            }
            assert!(step.consumed != 0 || step.written != 0 || step.line_end);
        }
        assert!(rest.is_empty());
        assert!(line.is_empty());
        assert_eq!(
            lines,
            reference
                .lines
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>()
        );
        Ok(())
    }

    #[test]
    fn plain_stream_matches_existing_paragraph_at_unicode_and_wrap_boundaries(
    ) -> Result<(), ErrorCode> {
        let cases = [
            String::new(),
            " \t\u{2} ".to_owned(),
            " leading  spaces\t\ntrailing ".to_owned(),
            "\u{2}leading control\u{2}".to_owned(),
            "e\u{301}😀 \u{2003}words-5.99 ".repeat(500),
            format!("{} ", "x".repeat(150)),
            format!("{} next", "x".repeat(150)),
            format!("{}{}", "x".repeat(151), "\t\u{2}"),
            "x".repeat(40_000),
        ];
        for text in &cases {
            for chunk in [4, 7, 97, 4093] {
                for output in [4, 13, 257] {
                    compare(text, chunk, output)?;
                }
            }
        }
        Ok(())
    }

    #[test]
    fn oversized_single_line_is_not_truncated_or_split_into_logical_lines() -> Result<(), ErrorCode>
    {
        let mut stream = PlainParagraphStream::default();
        let input = "😀".repeat(1024);
        let mut output = [0; 127];
        let mut total = 0usize;
        let mut boundaries = 0;
        // >1 MiB of a single word, never accumulate that word.
        for page in 0..300 {
            let mut rest = input.as_str();
            loop {
                let progress = stream.push(rest, page == 299, &mut output)?;
                let bytes = output.get(..progress.written).ok_or(ErrorCode::Fault)?;
                assert!(std::str::from_utf8(bytes)
                    .map_err(|_| ErrorCode::InvalidBoundary)?
                    .chars()
                    .all(|ch| ch == '😀'));
                total += bytes.len();
                boundaries += usize::from(progress.line_end);
                rest = rest.get(progress.consumed..).ok_or(ErrorCode::Fault)?;
                if rest.is_empty() && (page != 299 || progress.finished) {
                    break;
                }
                assert!(progress.consumed != 0 || progress.written != 0 || progress.line_end);
            }
        }
        assert_eq!(total, input.len() * 300);
        assert!(total > DOCUMENT_PAGE_BYTES);
        assert_eq!(boundaries, 1);
        Ok(())
    }
}
