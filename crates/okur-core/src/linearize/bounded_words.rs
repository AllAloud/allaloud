//! The existing word segmentation semantics, with at most one delayed
//! scalar and two predecessor scalars. No whole-line character vector.
//! A fragment boundary is not a word or line boundary.
use crate::semantic_contract::{ErrorCode, DOCUMENT_PAGE_BYTES};

#[derive(Clone, Copy, Default)]
pub struct WordBoundaryStream {
    offset: u64,
    start: Option<u64>,
    pending: Option<(u64, char)>,
    previous: Option<char>,
    before_previous: Option<char>,
    finished: bool,
}

impl WordBoundaryStream {
    fn scalar(
        &mut self,
        offset: u64,
        c: char,
        next: Option<char>,
        emit: &mut impl FnMut(u64, u64),
    ) {
        if c.is_whitespace() {
            if let Some(start) = self.start.take() {
                emit(start, offset);
            }
        } else {
            let separator = (c == '.' || c == '-')
                && !(self.previous.is_some_and(|p| p.is_ascii_digit())
                    && next.is_some_and(|n| n.is_ascii_digit()));
            let in_time =
                c.is_ascii_digit() && self.before_previous.is_some_and(|b| b.is_ascii_digit());
            let after_colons = self.previous == Some(':') && c.is_alphanumeric() && !in_time;
            if separator {
                if let Some(start) = self.start.take() {
                    emit(start, offset);
                }
                emit(offset, offset + c.len_utf8() as u64);
            } else if after_colons {
                if let Some(start) = self.start.replace(offset) {
                    emit(start, offset);
                }
            } else if self.start.is_none() {
                self.start = Some(offset);
            }
        }
        self.before_previous = self.previous;
        self.previous = Some(c);
    }

    fn consume(&mut self, text: &str, end_of_line: bool, mut emit: impl FnMut(u64, u64)) {
        let base = self.offset;
        for (at, c) in text.char_indices() {
            if let Some((offset, pending)) = self.pending.replace((base + at as u64, c)) {
                self.scalar(offset, pending, Some(c), &mut emit);
            }
        }
        self.offset += text.len() as u64;
        if end_of_line {
            if let Some((offset, pending)) = self.pending.take() {
                self.scalar(offset, pending, None, &mut emit);
            }
            if let Some(start) = self.start.take() {
                emit(start, self.offset);
            }
            self.finished = true;
        }
    }

    /// Accept already-normalized line fragments in their original logical
    /// order. Emit only complete word ranges, in line-relative UTF-8 bytes.
    /// The callback must not retain uncharged text or issue output authority.
    /// A caller starts a new scanner only at a verified logical line end.
    pub fn push(
        &mut self,
        text: &str,
        end_of_line: bool,
        emit: impl FnMut(u64, u64),
    ) -> Result<(), ErrorCode> {
        if self.finished {
            return Err(ErrorCode::InvalidBoundary);
        }
        if text.len() > DOCUMENT_PAGE_BYTES || self.offset.checked_add(text.len() as u64).is_none()
        {
            return Err(ErrorCode::InvalidBudget);
        }
        self.consume(text, end_of_line, emit);
        Ok(())
    }

    /// Legacy whole-line caller: no temporary character allocation, and
    /// the output vector is still owned by the original VirtualBuffer.
    pub(super) fn scan_complete(&mut self, text: &str, emit: impl FnMut(u64, u64)) {
        *self = Self::default();
        self.consume(text, true, emit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Independent previous algorithm, retained in test only as an oracle.
    fn reference(text: &str) -> Vec<(u64, u64)> {
        let chars: Vec<_> = text.char_indices().collect();
        let mut words = Vec::new();
        let mut start = None;
        for (i, &(offset, c)) in chars.iter().enumerate() {
            let prev = i.checked_sub(1).and_then(|p| chars.get(p)).map(|&(_, c)| c);
            let next = chars.get(i + 1).map(|&(_, c)| c);
            let before = i.checked_sub(2).and_then(|p| chars.get(p)).map(|&(_, c)| c);
            if c.is_whitespace() {
                if let Some(s) = start.take() {
                    words.push((s, offset as u64));
                }
                continue;
            }
            let separator = (c == '.' || c == '-')
                && !(prev.is_some_and(|p| p.is_ascii_digit())
                    && next.is_some_and(|n| n.is_ascii_digit()));
            let in_time = c.is_ascii_digit() && before.is_some_and(|b| b.is_ascii_digit());
            if separator {
                if let Some(s) = start.take() {
                    words.push((s, offset as u64));
                }
                words.push((offset as u64, (offset + c.len_utf8()) as u64));
            } else if prev == Some(':') && c.is_alphanumeric() && !in_time {
                if let Some(s) = start.replace(offset as u64) {
                    words.push((s, offset as u64));
                }
            } else if start.is_none() {
                start = Some(offset as u64);
            }
        }
        if let Some(s) = start {
            words.push((s, text.len() as u64));
        }
        words
    }

    #[test]
    fn fragments_match_previous_word_rules() -> Result<(), ErrorCode> {
        let text = " std::io 10:30 3.5% 555-0142 e\u{301}😀-אב:ג １２.３ -- . a:9 1:9 1::9\tend ";
        let expected = reference(text);
        for size in [4, 5, 7, 16, 127] {
            let mut stream = WordBoundaryStream::default();
            let mut actual = Vec::new();
            let mut rest = text;
            while !rest.is_empty() {
                let part = crate::semantic_contract::document_fragment_prefix(rest, size)?;
                stream.push(part, false, |s, e| actual.push((s, e)))?;
                rest = rest.get(part.len()..).ok_or(ErrorCode::Fault)?;
            }
            stream.push("", true, |s, e| actual.push((s, e)))?;
            assert_eq!(actual, expected);
            assert_eq!(
                stream.push("", true, |_, _| {}),
                Err(ErrorCode::InvalidBoundary)
            );
        }
        let actual: Vec<_> = super::super::segment_words(text)
            .into_iter()
            .map(|(s, e)| (s as u64, e as u64))
            .collect();
        assert_eq!(actual, expected);
        Ok(())
    }

    #[test]
    fn megabyte_word_has_no_fragment_boundaries() -> Result<(), ErrorCode> {
        let page = "😀".repeat(1024);
        let mut stream = WordBoundaryStream::default();
        let mut count = 0;
        for _ in 0..300 {
            stream.push(&page, false, |_, _| count += 1)?;
        }
        assert_eq!(count, 0);
        stream.push("", true, |s, e| {
            assert_eq!((s, e), (0, 1_228_800));
            count += 1;
        })?;
        assert_eq!(count, 1);
        Ok(())
    }
}
