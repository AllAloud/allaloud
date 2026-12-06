//! Narrow UIA text-action adapter for the original registered C1 native owner.
//! Not a keyboard hook, new provider registration, or production activation.
//! Only independently resolved focused objects and explicitly supported UIA
//! patterns are eligible. Missing composition support is Unknown.
use okur_core::{
    editing::{
        verify_observed_replacement, verify_observed_selection, ObservedReplacement,
        ObservedSelection,
    },
    semantic_contract::*,
};
use okur_runtime::{
    command_admission::Composition,
    events::LiveContext,
    native_requests::{NativeBroker, NativeOwner, RequestTerminal},
};
use xa11y_windows::uia_text::{
    self, AutomationClient, AutomationElement, NativeComposition, UiaTextSnapshot,
};

/// The original owner supplies the registered element and independently
/// resolves its current scope and text revision. The adapter never creates
/// a provider identity or advances a revision from a requested action.
pub struct UiaTextOwner<'a> {
    pub owner: &'a NativeOwner,
    pub broker: &'a NativeBroker,
    pub automation: &'a AutomationClient,
    pub element: &'a AutomationElement,
    /// Fresh independent composition observation from the original native input owner.
    /// A provider returning a null composition range is not sufficient by itself.
    pub independent_composition: &'a dyn Fn() -> Composition,
}

/// The original provider's reported composition range. This is not an
/// independent input-owner witness and cannot alone authorize mutation.
pub fn observed_composition(element: &AutomationElement) -> Composition {
    match uia_text::observed_composition(element) {
        NativeComposition::Idle => Composition::Idle,
        NativeComposition::Active => Composition::Active,
        NativeComposition::Unknown => Composition::Unknown,
    }
}

fn semantic_view(
    snapshot: &UiaTextSnapshot,
    revision: TextRevisionRef,
) -> Result<LegacyTextView<'_>, ErrorCode> {
    let range = |start: usize, end: usize| {
        TextRange::numeric(revision, OffsetUnit::Utf8Byte, start as u64, end as u64)
    };
    let selection = if snapshot.selection.is_empty() {
        Selection::None
    } else {
        Selection::Range {
            range: range(snapshot.selection.start, snapshot.selection.end)?,
            direction: Fact::Known(if snapshot.caret == snapshot.selection.end {
                SelectionDirection::Forward
            } else {
                SelectionDirection::Backward
            }),
        }
    };
    Ok(LegacyTextView {
        revision,
        text: &snapshot.text,
        caret: range(snapshot.caret, snapshot.caret)?,
        selection,
    })
}

fn combined_composition(provider: Composition, independent: Composition) -> Composition {
    match (provider, independent) {
        (Composition::Active, _) | (_, Composition::Active) => Composition::Active,
        (Composition::Idle, Composition::Idle) => Composition::Idle,
        _ => Composition::Unknown,
    }
}

#[derive(Clone, Copy)]
enum TextIntent<'a> {
    Select,
    ReplacePlainValue(&'a str),
}

impl TextIntent<'_> {
    fn capability(self) -> Capability {
        match self {
            Self::Select => Capability::Select,
            Self::ReplacePlainValue(_) => Capability::Edit,
        }
    }
}

impl UiaTextOwner<'_> {
    fn current(&self) -> bool {
        uia_text::is_current_ordinary_focus(self.automation, self.element)
    }

    fn composition(&self) -> Composition {
        if !self.current() {
            return Composition::Unknown;
        }
        combined_composition(
            observed_composition(self.element),
            (self.independent_composition)(),
        )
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
            let before = resolve()?;
            // Retire the original request through the existing native ledger.
            // Unsupported direction must never leave a queued operation or
            // invoke a provider that only accepts ordered endpoints.
            return self.owner.text_action(
                id,
                before,
                CapabilityState::Unsupported,
                ActionAuthorization::Ordinary,
                Composition::Unknown,
                |_| (before, Composition::Unknown, None),
            );
        }
        self.perform(id, original, TextIntent::Select, resolve)
    }

    /// Original explicitly whole plain single-line value replacement.
    /// The registered owner must have independently established this field
    /// supports a plain value action (not rich text or an inferred edit role).
    /// Partial insertion/deletion cannot be emulated with ValuePattern.
    pub fn replace_plain_value(
        &self,
        id: RequestId,
        original: TextRange,
        replacement: &str,
        resolve: impl FnMut() -> Result<LiveContext, ErrorCode>,
    ) -> Result<RequestTerminal, ErrorCode> {
        self.perform(
            id,
            original,
            TextIntent::ReplacePlainValue(replacement),
            resolve,
        )
    }

    fn perform(
        &self,
        id: RequestId,
        original: TextRange,
        intent: TextIntent<'_>,
        mut resolve: impl FnMut() -> Result<LiveContext, ErrorCode>,
    ) -> Result<RequestTerminal, ErrorCode> {
        let before = resolve()?;
        let composition = if before.sensitivity == Sensitivity::Ordinary
            && before.permission == Permission::Granted
            && before.health == okur_runtime::events::ProviderHealth::Healthy
        {
            self.composition()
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
                let attempted =
                    self.perform_native(dispatch, before, original, intent, &mut resolve);
                let after = resolve().unwrap_or(LiveContext {
                    health: okur_runtime::events::ProviderHealth::Unknown,
                    ..before
                });
                let composition = if after.sensitivity == Sensitivity::Ordinary
                    && after.permission == Permission::Granted
                    && after.health == okur_runtime::events::ProviderHealth::Healthy
                {
                    self.composition()
                } else {
                    Composition::Unknown
                };
                let verified = attempted.and_then(|(old, new, receipt, observed_after)| {
                    if composition != Composition::Idle || after != observed_after {
                        return None;
                    }
                    let old_revision = before.resolved.text_revision?;
                    let new_revision = after.resolved.text_revision?;
                    let evidence = EffectEvidence {
                        request: id,
                        target: old_revision.object,
                        observed_at: self.broker.now(),
                        revision: after.resolved.revision,
                        text_revision: Some(new_revision),
                    };
                    let old = semantic_view(&old, old_revision).ok()?;
                    let new = semantic_view(&new, new_revision).ok()?;
                    match intent {
                        TextIntent::Select => verify_observed_selection(
                            dispatch,
                            &after.resolved,
                            receipt,
                            evidence,
                            ObservedSelection {
                                before: old,
                                after: new,
                                original_range: original,
                                direction: None,
                                sensitivity: Sensitivity::Ordinary,
                            },
                        ),
                        TextIntent::ReplacePlainValue(replacement) => verify_observed_replacement(
                            dispatch,
                            &after.resolved,
                            receipt,
                            evidence,
                            ObservedReplacement {
                                before: old,
                                after: new,
                                original_range: original,
                                replacement,
                                sensitivity: Sensitivity::Ordinary,
                            },
                        ),
                    }
                });
                (after, composition, verified)
            },
        )
    }

    fn perform_native(
        &self,
        dispatch: &ActionDispatch,
        before: LiveContext,
        original: TextRange,
        intent: TextIntent<'_>,
        resolve: &mut impl FnMut() -> Result<LiveContext, ErrorCode>,
    ) -> Option<(UiaTextSnapshot, UiaTextSnapshot, NativeReceipt, LiveContext)> {
        let request = dispatch.request();
        let revision = before.resolved.text_revision?;
        if request.capability != intent.capability()
            || request.text_revision != Some(revision)
            || original.revision != revision
            || request.target != RequestTarget::Object(revision.object)
            || request.scope.focus.is_none()
            || !self.current()
            || self.composition() != Composition::Idle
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
        let pattern = uia_text::text_pattern(self.element)?;
        let old = uia_text::snapshot(&pattern, limit)?;
        let wanted = original
            .byte_range(revision, &old.text, Sensitivity::Ordinary)
            .ok()?;
        // Select only exact original native endpoints, or the explicitly
        // authorized whole plain field. No partial-value rewrite or fallback.
        let range = match intent {
            TextIntent::Select => Some(uia_text::requested_range(
                &pattern, &old.text, wanted, limit,
            )?),
            TextIntent::ReplacePlainValue(replacement) => {
                if before.editable != Fact::Known(true)
                    || wanted != (0..old.text.len())
                    || old.text.contains(['\r', '\n', '\0'])
                    || replacement.contains(['\r', '\n', '\0'])
                    || replacement.encode_utf16().count() >= usize::try_from(limit).ok()?
                    || old.text == replacement
                {
                    return None;
                }
                None
            }
        };
        let value = match intent {
            TextIntent::Select => None,
            TextIntent::ReplacePlainValue(_) => Some(uia_text::plain_value_pattern(self.element)?),
        };
        if request.cancellation.is_cancelled()
            || !self.broker.now().before(request.deadline)
            || resolve().ok()? != before
            || !self.current()
            || self.composition() != Composition::Idle
        {
            return None;
        }
        // Recheck after potentially slow provider calls, immediately before
        // invoking the native mutation, not merely before acquisition.
        if request.cancellation.is_cancelled() || !self.broker.now().before(request.deadline) {
            return None;
        }
        let accepted = match (intent, range, value) {
            (TextIntent::Select, Some(range), None) => uia_text::select_range(&range),
            (TextIntent::ReplacePlainValue(replacement), None, Some(value)) => {
                uia_text::set_plain_value(&value, replacement)
            }
            _ => return None,
        };
        let receipt = if accepted {
            NativeReceipt::ReportedSuccess
        } else {
            NativeReceipt::ReportedFailure
        };
        // Never acquire a protected payload following a native operation.
        let after = resolve().ok()?;
        if after.permission != Permission::Granted
            || after.sensitivity != Sensitivity::Ordinary
            || after.health != okur_runtime::events::ProviderHealth::Healthy
            || after.resolved.object != before.resolved.object
            || after.resolved.scope != before.resolved.scope
            || !self.current()
            || self.composition() != Composition::Idle
        {
            return None;
        }
        let new = uia_text::snapshot(&pattern, limit)?;
        if resolve().ok()? != after || !self.current() {
            return None;
        }
        Some((old, new, receipt, after))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_requires_two_independent_composition_observations() {
        for provider in [Composition::Idle, Composition::Active, Composition::Unknown] {
            for independent in [Composition::Idle, Composition::Active, Composition::Unknown] {
                let result = combined_composition(provider, independent);
                assert_eq!(
                    result == Composition::Idle,
                    provider == Composition::Idle && independent == Composition::Idle
                );
                assert_eq!(
                    result == Composition::Active,
                    provider == Composition::Active || independent == Composition::Active
                );
            }
        }
    }
}
