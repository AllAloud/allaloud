//! Native UIA range operations for DOC-P01 synthetic capability fixtures.
//! This seam deliberately cannot establish a revision or issue a shared
//! continuation. Native units are opaque and need not be UTF-16 units.
//! Caller owns the initialized COM apartment and fixture. Production use
//! requires independent permission, lifetime/revision and credit validation.

use std::{marker::PhantomData, rc::Rc};
use windows::core::BSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::{
    IUIAutomation, IUIAutomationTextPattern, IUIAutomationTextRange,
    TextPatternRangeEndpoint_End as END, TextPatternRangeEndpoint_Start as START,
    TextUnit_Character, UIA_TextPatternId,
};

pub const FIXTURE_RANGE_LIMIT: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeError {
    InvalidBudget,
    InvalidBoundary,
    Partial,
    NativeFailure,
}

impl From<windows::core::Error> for RangeError {
    fn from(_: windows::core::Error) -> Self {
        Self::NativeFailure
    }
}

/// An owner-thread native range, not an authority or a portable token.
/// No raw interface or arbitrary target rediscovery is exposed.
pub struct FixtureTextRange {
    range: IUIAutomationTextRange,
    _owner: PhantomData<Rc<()>>,
}

impl FixtureTextRange {
    fn new(range: IUIAutomationTextRange) -> Self {
        Self {
            range,
            _owner: PhantomData,
        }
    }

    /// Caller-owned synthetic control only. No foreground lookup or fallback.
    pub fn open(uia: &IUIAutomation, fixture: HWND) -> Result<Self, RangeError> {
        // SAFETY: valid client in caller's COM apartment, fixture HWND supplied.
        unsafe {
            let element = uia.ElementFromHandle(fixture)?;
            let pattern: IUIAutomationTextPattern =
                element.GetCurrentPatternAs(UIA_TextPatternId)?;
            Ok(Self::new(pattern.DocumentRange()?))
        }
    }

    /// Read at most a bounded request plus a sentinel. The BSTR owner is
    /// retained until caller validation, with no second allocation.
    /// An opaque provider may internally allocate more; do not equate a
    /// bounded request with bounded provider-side memory.
    pub fn read_fixture(&self, max_units: usize) -> Result<BSTR, RangeError> {
        if max_units == 0 || max_units > FIXTURE_RANGE_LIMIT {
            return Err(RangeError::InvalidBudget);
        }
        let cap = i32::try_from(max_units + 1).map_err(|_| RangeError::InvalidBudget)?;
        // SAFETY: read-only call on caller-owned native range.
        let text = unsafe { self.range.GetText(cap) }?;
        if text.len() > max_units {
            return Err(RangeError::Partial);
        }
        Ok(text)
    }

    pub fn is_empty(&self) -> Result<bool, RangeError> {
        // SAFETY: compare endpoints of the exact same valid native range.
        let comparison = unsafe { self.range.CompareEndpoints(START, &self.range, END) }?;
        if comparison > 0 {
            return Err(RangeError::InvalidBoundary);
        }
        Ok(comparison == 0)
    }

    /// Select a prefix and remainder on cloned native ranges. Verify exact
    /// adjacency, strict forward progress, and containment in the source
    /// interval. Return no successor on an invalid/native failure. Never
    /// derive offsets from a moved character-unit count.
    ///
    /// This is fixture capability only. The caller must independently
    /// validate original revision before/after acquisition in production.
    pub fn split_prefix(&self, native_units: usize) -> Result<(Self, Self), RangeError> {
        if native_units == 0 || native_units > FIXTURE_RANGE_LIMIT {
            return Err(RangeError::InvalidBudget);
        }
        if self.is_empty()? {
            return Err(RangeError::InvalidBoundary);
        }
        let count = i32::try_from(native_units).map_err(|_| RangeError::InvalidBudget)?;
        // SAFETY: clones are local to this owner and valid native operations.
        unsafe {
            let prefix = self.range.Clone()?;
            prefix.MoveEndpointByRange(END, &self.range, START)?;
            let moved = prefix.MoveEndpointByUnit(END, TextUnit_Character, count)?;
            if moved <= 0
                || moved > count
                || prefix.CompareEndpoints(START, &self.range, START)? != 0
                || prefix.CompareEndpoints(END, &self.range, START)? <= 0
                || prefix.CompareEndpoints(END, &self.range, END)? > 0
            {
                return Err(RangeError::InvalidBoundary);
            }
            let remainder = self.range.Clone()?;
            remainder.MoveEndpointByRange(START, &prefix, END)?;
            if remainder.CompareEndpoints(START, &prefix, END)? != 0
                || remainder.CompareEndpoints(END, &self.range, END)? != 0
                || remainder.CompareEndpoints(START, &remainder, END)? > 0
            {
                return Err(RangeError::InvalidBoundary);
            }
            Ok((Self::new(prefix), Self::new(remainder)))
        }
    }
}
