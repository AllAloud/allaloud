//! Bounded native UIA text observations and private-range construction.
//! This provider layer never creates an Okur request, scope or revision.
pub use windows::Win32::UI::Accessibility::{
    IUIAutomation as AutomationClient, IUIAutomationElement as AutomationElement,
};
use windows::{
    core::{Interface, BOOL},
    Win32::UI::Accessibility::{
        IUIAutomationTextEditPattern, IUIAutomationTextPattern2, IUIAutomationTextRange,
        TextPatternRangeEndpoint_End, TextPatternRangeEndpoint_Start, TextUnit_Character,
        UIA_TextEditPatternId, UIA_TextPattern2Id,
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeComposition {
    Idle,
    Active,
    Unknown,
}

/// UIA returns S_OK and a nullable range. The generated Rust wrapper
/// cannot represent a successful null interface, so retain the HRESULT
/// and the actual nullable output separately. No composition text is read.
pub fn observed_composition(element: &AutomationElement) -> NativeComposition {
    // SAFETY: queries a valid UIA element on its owning COM lane.
    let Ok(pattern) = (unsafe {
        element.GetCurrentPatternAs::<IUIAutomationTextEditPattern>(UIA_TextEditPatternId)
    }) else {
        return NativeComposition::Unknown;
    };
    let mut range = std::ptr::null_mut();
    // SAFETY: the COM out-pointer is initialized and any returned interface
    // reference is released on this lane. Missing pattern/error is not idle.
    let status =
        unsafe { (Interface::vtable(&pattern).GetActiveComposition)(pattern.as_raw(), &mut range) };
    let active = !range.is_null();
    if active {
        // SAFETY: UIA returned an owned IUIAutomationTextRange reference.
        drop(unsafe { IUIAutomationTextRange::from_raw(range) });
    }
    if status.0 != 0 {
        NativeComposition::Unknown
    } else if active {
        NativeComposition::Active
    } else {
        NativeComposition::Idle
    }
}

pub struct UiaTextSnapshot {
    pub text: String,
    pub caret: usize,
    pub selection: std::ops::Range<usize>,
}

pub fn is_current_ordinary_focus(
    automation: &AutomationClient,
    element: &AutomationElement,
) -> bool {
    // SAFETY: queries valid UIA interfaces on the registered owner's lane.
    unsafe {
        element.CurrentIsPassword().is_ok_and(|v| !v.as_bool())
            && element.CurrentIsEnabled().is_ok_and(|v| v.as_bool())
            && element.CurrentHasKeyboardFocus().is_ok_and(|v| v.as_bool())
            && automation.GetFocusedElement().is_ok_and(|focus| {
                automation
                    .CompareElements(&focus, element)
                    .is_ok_and(|v| v.as_bool())
            })
    }
}

/// Resolve an ordinary focused element with the exact independent fixture name.
pub fn focused_named(automation: &AutomationClient, name: &str) -> Option<AutomationElement> {
    // SAFETY: actual focused element and content-free role/name properties.
    let element = unsafe { automation.GetFocusedElement() }.ok()?;
    if !is_current_ordinary_focus(automation, &element) {
        return None;
    }
    let actual = unsafe { element.CurrentName() }.ok()?;
    (actual.to_string() == name).then_some(element)
}

/// Acquire the original native text/caret pattern; no fallback from an
/// unavailable active caret to sorted legacy selection endpoints.
pub fn text_pattern(element: &AutomationElement) -> Option<IUIAutomationTextPattern2> {
    // SAFETY: caller retains original COM element on its owner lane.
    unsafe { element.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id) }.ok()
}

/// A native method return is not proof of a changed selection.
pub fn select_range(range: &IUIAutomationTextRange) -> bool {
    // SAFETY: original provider range, on the same COM lane; caller owns
    // dispatch authorization and independent postcondition verification.
    unsafe { range.Select() }.is_ok()
}

/// Only a provider's explicit plain ValuePattern mutation is available here.
/// Do not emulate partial editing, rich-text replacement, or undo by rewriting
/// a field. The calling owner must establish that a whole-value operation is
/// the original intent for a plain single-line edit.
pub fn plain_value_pattern(
    element: &AutomationElement,
) -> Option<windows::Win32::UI::Accessibility::IUIAutomationValuePattern> {
    use windows::Win32::UI::Accessibility::{
        IUIAutomationValuePattern, UIA_EditControlTypeId, UIA_ValuePatternId,
    };
    // SAFETY: read-only native capability and explicit ordinary edit checks.
    unsafe {
        if element.CurrentControlType().ok()? != UIA_EditControlTypeId
            || element.CurrentIsPassword().ok()?.as_bool()
        {
            return None;
        }
        let value = element
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .ok()?;
        if value.CurrentIsReadOnly().ok()?.as_bool() {
            return None;
        }
        Some(value)
    }
}

/// Execute an explicitly authorized whole-value mutation. The method
/// return is only a provider receipt, not text or caret effect evidence.
pub fn set_plain_value(
    pattern: &windows::Win32::UI::Accessibility::IUIAutomationValuePattern,
    replacement: &str,
) -> bool {
    let value: windows::core::BSTR = replacement.into();
    // SAFETY: provider's original ValuePattern on its registered COM lane;
    // authorization and independent effect validation remain with the caller.
    unsafe {
        pattern.CurrentIsReadOnly().is_ok_and(|v| !v.as_bool()) && pattern.SetValue(&value).is_ok()
    }
}

fn read_text(range: &IUIAutomationTextRange, limit: i32) -> Option<String> {
    // SAFETY: provider range and positive, bounded maximum.
    let value = unsafe { range.GetText(limit) }.ok()?;
    if value.len() >= usize::try_from(limit).ok()? {
        return None;
    }
    String::from_utf16(&value).ok()
}

fn prefix(
    document: &IUIAutomationTextRange,
    at: &IUIAutomationTextRange,
    endpoint: windows::Win32::UI::Accessibility::TextPatternRangeEndpoint,
    limit: i32,
) -> Option<String> {
    // SAFETY: the private cloned range belongs to the same provider.
    unsafe {
        let range = document.Clone().ok()?;
        range
            .MoveEndpointByRange(TextPatternRangeEndpoint_End, at, endpoint)
            .ok()?;
        read_text(&range, limit)
    }
}

pub fn snapshot(pattern: &IUIAutomationTextPattern2, limit: i32) -> Option<UiaTextSnapshot> {
    // SAFETY: native read-only calls on the original provider's pattern.
    unsafe {
        let document = pattern.DocumentRange().ok()?;
        let text = read_text(&document, limit)?;
        let selection = pattern.GetSelection().ok()?;
        if selection.Length().ok()? != 1 {
            return None;
        }
        let selection = selection.GetElement(0).ok()?;
        let mut active = BOOL(0);
        let caret = pattern.GetCaretRange(&mut active).ok()?;
        if !active.as_bool()
            || caret
                .CompareEndpoints(
                    TextPatternRangeEndpoint_Start,
                    &caret,
                    TextPatternRangeEndpoint_End,
                )
                .ok()?
                != 0
        {
            return None;
        }
        let offset = |range, endpoint| {
            let bytes = prefix(&document, range, endpoint, limit)?;
            text.starts_with(&bytes).then_some(bytes.len())
        };
        let start = offset(&selection, TextPatternRangeEndpoint_Start)?;
        let end = offset(&selection, TextPatternRangeEndpoint_End)?;
        let caret = offset(&caret, TextPatternRangeEndpoint_Start)?;
        if start > end || (caret != start && caret != end) {
            return None;
        }
        // Verify both endpoints are genuinely within the complete text and
        // the selection is not a projected, differently normalized string.
        if read_text(&selection, limit)?.as_str() != text.get(start..end)? {
            return None;
        }
        Some(UiaTextSnapshot {
            text,
            caret,
            selection: start..end,
        })
    }
}

pub fn requested_range(
    pattern: &IUIAutomationTextPattern2,
    text: &str,
    wanted: std::ops::Range<usize>,
    limit: i32,
) -> Option<IUIAutomationTextRange> {
    // SAFETY: only private range handles are moved until the exact original
    // endpoints have been verified; no selection or application mutation.
    unsafe {
        let document = pattern.DocumentRange().ok()?;
        let point = |byte: usize| {
            let expected = text.get(..byte)?;
            for count in [expected.chars().count(), expected.encode_utf16().count()] {
                let at = document.Clone().ok()?;
                at.MoveEndpointByRange(
                    TextPatternRangeEndpoint_End,
                    &document,
                    TextPatternRangeEndpoint_Start,
                )
                .ok()?;
                let count = i32::try_from(count).ok()?;
                if at
                    .MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, count)
                    .ok()?
                    != count
                {
                    continue;
                }
                at.MoveEndpointByRange(
                    TextPatternRangeEndpoint_Start,
                    &at,
                    TextPatternRangeEndpoint_End,
                )
                .ok()?;
                if prefix(&document, &at, TextPatternRangeEndpoint_Start, limit)?.as_str()
                    == expected
                {
                    return Some(at);
                }
            }
            None
        };
        let range = point(wanted.start)?;
        let end = point(wanted.end)?;
        range
            .MoveEndpointByRange(
                TextPatternRangeEndpoint_End,
                &end,
                TextPatternRangeEndpoint_End,
            )
            .ok()?;
        if read_text(&range, limit)?.as_str() != text.get(wanted)? {
            return None;
        }
        Some(range)
    }
}
