//! Explicit half-open text coordinates; no normalization, no implicit native conversion.
use super::*;
use std::ops::Range;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OffsetUnit {
    Utf16,
    UnicodeScalar,
    Utf8Byte,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RangeCoordinate {
    Numeric {
        unit: OffsetUnit,
        start: u64,
        end: u64,
    },
    NativeToken(ProviderRangeToken),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TextRange {
    pub revision: TextRevisionRef,
    pub coordinate: RangeCoordinate,
}
impl TextRange {
    pub fn numeric(
        revision: TextRevisionRef,
        unit: OffsetUnit,
        start: u64,
        end: u64,
    ) -> Result<Self, ErrorCode> {
        if start > end {
            return Err(ErrorCode::InvalidBoundary);
        }
        Ok(Self {
            revision,
            coordinate: RangeCoordinate::Numeric { unit, start, end },
        })
    }
    pub fn byte_range(
        self,
        current: TextRevisionRef,
        text: &str,
        sensitivity: Sensitivity,
    ) -> Result<Range<usize>, ErrorCode> {
        if matches!(sensitivity, Sensitivity::Protected | Sensitivity::Unknown) {
            return Err(ErrorCode::Protected);
        }
        if self.revision != current {
            return Err(ErrorCode::Stale);
        }
        match self.coordinate {
            RangeCoordinate::Numeric { unit, start, end } if start <= end => {
                Ok(offset_to_byte(text, unit, start)?..offset_to_byte(text, unit, end)?)
            }
            RangeCoordinate::Numeric { .. } => Err(ErrorCode::InvalidBoundary),
            RangeCoordinate::NativeToken(_) => Err(ErrorCode::Unsupported),
        }
    }
}
pub fn offset_to_byte(text: &str, unit: OffsetUnit, offset: u64) -> Result<usize, ErrorCode> {
    if unit == OffsetUnit::Utf8Byte {
        let offset = usize::try_from(offset).map_err(|_| ErrorCode::InvalidBoundary)?;
        return text
            .is_char_boundary(offset)
            .then_some(offset)
            .ok_or(ErrorCode::InvalidBoundary);
    }
    let mut pos = 0_u64;
    for (byte, ch) in text.char_indices() {
        if pos == offset {
            return Ok(byte);
        }
        pos += if unit == OffsetUnit::Utf16 {
            ch.len_utf16() as u64
        } else {
            1
        };
        if pos > offset {
            return Err(ErrorCode::InvalidBoundary);
        }
    }
    if pos == offset {
        Ok(text.len())
    } else {
        Err(ErrorCode::InvalidBoundary)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SelectionDirection {
    Forward,
    Backward,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Selection {
    None,
    Range {
        range: TextRange,
        direction: Fact<SelectionDirection>,
    },
    Unavailable,
}
/// Borrowed view of existing scalar TextContext. Never copied or serialized by
/// this adapter. Missing legacy selection has no direction/absence provenance.
pub struct LegacyTextView<'a> {
    pub revision: TextRevisionRef,
    pub text: &'a str,
    pub caret: TextRange,
    pub selection: Selection,
}
