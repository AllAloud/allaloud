//! Narrow UIA text-action adapter for the original registered C1 native owner.
//! Not a keyboard hook, new provider registration, or production activation.
//! Only independently resolved focused objects and explicitly supported UIA
//! patterns are eligible. Missing composition support is Unknown.
use okur_core::{
    editing::{verify_observed_selection, ObservedSelection},
    semantic_contract::*,
};
use okur_runtime::{
    command_admission::Composition,
    events::LiveContext,
    native_requests::{NativeBroker, NativeOwner, RequestTerminal},
};
use windows::{
    core::{Interface, BOOL},
    Win32::UI::Accessibility::{
        IUIAutomation, IUIAutomationElement, IUIAutomationTextEditPattern,
        IUIAutomationTextPattern2, IUIAutomationTextRange, TextPatternRangeEndpoint_End,
        TextPatternRangeEndpoint_Start, TextUnit_Character, UIA_TextEditPatternId,
        UIA_TextPattern2Id,
    },
};

/// The original owner supplies the registered element and independently
/// resolves its current scope and text revision. The adapter never creates
/// a provider identity or advances a revision from a requested action.
pub struct UiaTextOwner<'a> {
    pub owner: &'a NativeOwner,
    pub broker: &'a NativeBroker,
    pub automation: &'a IUIAutomation,
    pub element: &'a IUIAutomationElement,
}

/// UIA returns S_OK and a nullable range. The generated Rust wrapper
/// cannot represent a successful null interface, so retain the HRESULT
/// and the actual nullable output separately. No composition text is read.
pub fn observed_composition(element: &IUIAutomationElement) -> Composition {
    // SAFETY: queries a valid UIA element on its owning COM lane.
    let Ok(pattern) = (unsafe {
        element.GetCurrentPatternAs::<IUIAutomationTextEditPattern>(UIA_TextEditPatternId)
    }) else {
        return Composition::Unknown;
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
        Composition::Unknown
    } else if active {
        Composition::Active
    } else {
        Composition::Idle
    }
}

struct Snapshot {
    text: String,
    caret: usize,
    selection: std::ops::Range<usize>,
}

impl Snapshot {
    fn view(&self, revision: TextRevisionRef) -> Result<LegacyTextView<'_>, ErrorCode> {
        let range = |start: usize, end: usize| {
            TextRange::numeric(revision, OffsetUnit::Utf8Byte, start as u64, end as u64)
        };
        let selection = if self.selection.is_empty() {
            Selection::None
        } else {
            Selection::Range {
                range: range(self.selection.start, self.selection.end)?,
                direction: Fact::Known(if self.caret == self.selection.end {
                    SelectionDirection::Forward
                } else {
                    SelectionDirection::Backward
                }),
            }
        };
        Ok(LegacyTextView {
            revision,
            text: &self.text,
            caret: range(self.caret, self.caret)?,
            selection,
        })
    }
}

impl UiaTextOwner<'_> {
    fn current(&self) -> bool {
        // SAFETY: queries valid UIA interfaces on the registered owner's lane.
        unsafe {
            self.element.CurrentIsPassword().is_ok_and(|v| !v.as_bool())
                && self.element.CurrentIsEnabled().is_ok_and(|v| v.as_bool())
                && self
                    .element
                    .CurrentHasKeyboardFocus()
                    .is_ok_and(|v| v.as_bool())
                && self.automation.GetFocusedElement().is_ok_and(|focus| {
                    self.automation
                        .CompareElements(&focus, self.element)
                        .is_ok_and(|v| v.as_bool())
                })
        }
    }

    /// Execute the original Select request on a real UIA range. The original
    /// owner must independently resolve the same original object/revisions
    /// immediately before and after the provider call. No native registration
    /// or lease renewal is performed here. Direction is checked from the
    /// provider's actual active caret, never from sorted endpoints.
    pub fn select(
        &self,
        id: RequestId,
        original: TextRange,
        direction: Option<SelectionDirection>,
        mut resolve: impl FnMut() -> Result<LiveContext, ErrorCode>,
    ) -> Result<RequestTerminal, ErrorCode> {
        // UIA Select specifies ordered endpoints, not anchor direction.
        // Never dispatch a direction-constrained command this provider cannot
        // express. The observed active endpoint may still be reported.
        if direction.is_some() {
            return Err(ErrorCode::Unsupported);
        }
        let before = resolve()?;
        let composition = if before.sensitivity == Sensitivity::Ordinary && self.current() {
            observed_composition(self.element)
        } else {
            Composition::Unknown
        };
        self.owner.text_action(
            id,
            before,
            CapabilityState::Supported,
            ActionAuthorization::Ordinary,
            composition,
            |dispatch| {
                let attempted = self.select_native(dispatch, before, original, &mut resolve);
                let after = resolve().unwrap_or_else(|_| LiveContext {
                    health: okur_runtime::events::ProviderHealth::Unknown,
                    ..before
                });
                let composition = if after.sensitivity == Sensitivity::Ordinary && self.current() {
                    observed_composition(self.element)
                } else {
                    Composition::Unknown
                };
                let verified = attempted.and_then(|(old, new, receipt, observed_after)| {
                    if composition != Composition::Idle || after != observed_after {
                        return None;
                    }
                    let old_revision = before.resolved.text_revision?;
                    let new_revision = after.resolved.text_revision?;
                    verify_observed_selection(
                        dispatch,
                        &after.resolved,
                        receipt,
                        EffectEvidence {
                            request: id,
                            target: old_revision.object,
                            observed_at: self.broker.now(),
                            revision: after.resolved.revision,
                            text_revision: Some(new_revision),
                        },
                        ObservedSelection {
                            before: old.view(old_revision).ok()?,
                            after: new.view(new_revision).ok()?,
                            original_range: original,
                            direction,
                            sensitivity: Sensitivity::Ordinary,
                        },
                    )
                });
                (after, composition, verified)
            },
        )
    }

    fn select_native(
        &self,
        dispatch: &ActionDispatch,
        before: LiveContext,
        original: TextRange,
        resolve: &mut impl FnMut() -> Result<LiveContext, ErrorCode>,
    ) -> Option<(Snapshot, Snapshot, NativeReceipt, LiveContext)> {
        let request = dispatch.request();
        let revision = before.resolved.text_revision?;
        if request.capability != Capability::Select
            || request.text_revision != Some(revision)
            || original.revision != revision
            || request.target != RequestTarget::Object(revision.object)
            || request.scope.focus.is_none()
            || !self.current()
            || observed_composition(self.element) != Composition::Idle
        {
            return None;
        }
        // Each snapshot acquires the complete document and three prefixes.
        // Conservative cap accounts for all native UTF-16 buffers, UTF-8
        // conversions and both snapshots; never read an unbounded range.
        let limit = i32::try_from((request.budget.max_bytes / 128).min(4096)).ok()?;
        if limit <= 1 {
            return None;
        }
        // SAFETY: provider pattern and ranges stay on the original owner lane.
        let pattern = unsafe {
            self.element
                .GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id)
        }
        .ok()?;
        let old = snapshot(&pattern, limit)?;
        let wanted = original
            .byte_range(revision, &old.text, Sensitivity::Ordinary)
            .ok()?;
        // Construct native endpoints by moving only private range handles.
        // Their exact prefix bytes must agree, regardless of native unit size.
        let range = requested_range(&pattern, &old.text, wanted, limit)?;
        if request.cancellation.is_cancelled()
            || !self.broker.now().before(request.deadline)
            || resolve().ok()? != before
            || !self.current()
            || observed_composition(self.element) != Composition::Idle
        {
            return None;
        }
        // SAFETY: the original dispatch is current, and the range was checked
        // against the same provider's complete, unnormalized native text.
        let receipt = if unsafe { range.Select() }.is_ok() {
            NativeReceipt::ReportedSuccess
        } else {
            NativeReceipt::ReportedFailure
        };
        // Never acquire a protected payload following a native operation.
        let after = resolve().ok()?;
        if after.permission != Permission::Granted
            || after.sensitivity != Sensitivity::Ordinary
            || after.resolved.object != before.resolved.object
            || after.resolved.scope != before.resolved.scope
            || !self.current()
            || observed_composition(self.element) != Composition::Idle
        {
            return None;
        }
        let new = snapshot(&pattern, limit)?;
        if resolve().ok()? != after || !self.current() {
            return None;
        }
        Some((old, new, receipt, after))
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

fn snapshot(pattern: &IUIAutomationTextPattern2, limit: i32) -> Option<Snapshot> {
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
        Some(Snapshot {
            text,
            caret,
            selection: start..end,
        })
    }
}

fn requested_range(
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
