//! DOC-P01 capability probe for indexed MSAA child acquisition (the base
//! interface used by IA2). This is not a document producer or a continuation
//! authority. Only structural observations are returned; no names, text,
//! values or accessible objects leave this probe. Use only on a caller-owned
//! synthetic fixture until the shared credit and lifecycle contract is wired.
use okur_core::semantic_contract::{CancellationToken, ErrorCode};
use windows::Win32::System::Variant::{VARIANT, VT_DISPATCH, VT_I4};
use windows::Win32::UI::Accessibility::{AccessibleChildren, IAccessible};

/// Bounds native handles and reader scratch for this capability experiment,
/// not the logical child count or production document size.
pub const MAX_PROBE_CHILDREN: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ChildBatchObservation {
    pub child_count: i32,
    pub start: i32,
    pub obtained: usize,
    pub simple_children: usize,
    pub dispatch_children: usize,
}

fn requested_count(total: i32, start: i32, limit: usize) -> Result<usize, ErrorCode> {
    if limit == 0 || limit > MAX_PROBE_CHILDREN {
        return Err(ErrorCode::InvalidBudget);
    }
    if total < 0 || start < 0 || start > total {
        return Err(ErrorCode::InvalidBoundary);
    }
    Ok(limit.min((total - start) as usize))
}

fn check_cancel(cancel: &CancellationToken) -> Result<(), ErrorCode> {
    if cancel.is_cancelled() {
        Err(ErrorCode::Cancelled)
    } else {
        Ok(())
    }
}

/// One indexed read against the exact object supplied by the fixture, with
/// no rediscovery of a replacement parent and no retry on a partial reply.
/// MSAA may represent a child as a positive child ID or a dispatch object;
/// neither representation is an owner-issued C0 identity. Equal before/after
/// child count is only evidence about extent, not a revision witness.
/// Opaque provider-side allocations and blocking time remain unqualified.
pub fn probe_fixture_children(
    parent: &IAccessible,
    start: i32,
    limit: usize,
    cancel: &CancellationToken,
) -> Result<ChildBatchObservation, ErrorCode> {
    probe_children_with(parent, start, limit, cancel, |_, _| Ok(()))
}

fn probe_children_with(
    parent: &IAccessible,
    start: i32,
    limit: usize,
    cancel: &CancellationToken,
    mut verify: impl FnMut(usize, &VARIANT) -> Result<(), ErrorCode>,
) -> Result<ChildBatchObservation, ErrorCode> {
    if limit == 0 || limit > MAX_PROBE_CHILDREN {
        return Err(ErrorCode::InvalidBudget);
    }
    if start < 0 {
        return Err(ErrorCode::InvalidBoundary);
    }
    check_cancel(cancel)?;
    // SAFETY: read-only call on the caller's valid fixture interface.
    let before = unsafe { parent.accChildCount() }.map_err(|_| ErrorCode::NativeFailure)?;
    let requested = requested_count(before, start, limit)?;
    check_cancel(cancel)?;
    let mut batch = ChildBatchObservation {
        child_count: before,
        start,
        obtained: 0,
        simple_children: 0,
        dispatch_children: 0,
    };
    if requested != 0 {
        // A fixed-capacity, initialized buffer. Only the requested prefix is
        // given to MSAA, and VARIANT drops release owned interface references.
        let mut children: [VARIANT; MAX_PROBE_CHILDREN] =
            std::array::from_fn(|_| VARIANT::default());
        let mut obtained = 0i32;
        // SAFETY: the output slice has exactly the requested length.
        let output = children
            .get_mut(..requested)
            .ok_or(ErrorCode::InvalidBudget)?;
        unsafe { AccessibleChildren(parent, start, output, &mut obtained) }
            .map_err(|_| ErrorCode::NativeFailure)?;
        check_cancel(cancel)?;
        let obtained = usize::try_from(obtained).map_err(|_| ErrorCode::InvalidBoundary)?;
        if obtained > requested {
            return Err(ErrorCode::InvalidBoundary);
        }
        if obtained != requested {
            // A short reply is not verified end-of-document.
            return Err(ErrorCode::Partial);
        }
        let returned = children.get(..obtained).ok_or(ErrorCode::InvalidBoundary)?;
        for (index, child) in returned.iter().enumerate() {
            check_cancel(cancel)?;
            // SAFETY: VARIANT's active field is selected by its discriminant.
            unsafe {
                match child.Anonymous.Anonymous.vt {
                    VT_I4 if i32::try_from(child).is_ok_and(|id| id > 0) => {
                        batch.simple_children += 1
                    }
                    VT_DISPATCH => {
                        let dispatch: &Option<windows::Win32::System::Com::IDispatch> =
                            &child.Anonymous.Anonymous.Anonymous.pdispVal;
                        if dispatch.is_none() {
                            return Err(ErrorCode::Unsupported);
                        }
                        batch.dispatch_children += 1;
                    }
                    _ => return Err(ErrorCode::Unsupported),
                }
            }
            verify(index, child)?;
            check_cancel(cancel)?;
        }
        batch.obtained = obtained;
    }
    check_cancel(cancel)?;
    // SAFETY: same caller-owned parent, no silent retargeting.
    let after = unsafe { parent.accChildCount() }.map_err(|_| ErrorCode::NativeFailure)?;
    check_cancel(cancel)?;
    if before != after {
        return Err(ErrorCode::Stale);
    }
    Ok(batch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_extent_is_not_a_maximum_document_length() {
        assert_eq!(requested_count(100_001, 0, 64), Ok(64));
        assert_eq!(requested_count(100_001, 50_000, 64), Ok(64));
        assert_eq!(requested_count(100_001, 100_000, 64), Ok(1));
        assert_eq!(requested_count(100_001, 100_001, 64), Ok(0));
        assert_eq!(
            requested_count(100_001, 100_002, 64),
            Err(ErrorCode::InvalidBoundary)
        );
        assert_eq!(
            requested_count(100_001, 0, 65),
            Err(ErrorCode::InvalidBudget)
        );
        assert_eq!(requested_count(-1, 0, 64), Err(ErrorCode::InvalidBoundary));
        assert_eq!(requested_count(5, -1, 64), Err(ErrorCode::InvalidBoundary));
    }

    /// Independent, owned synthetic Win32 control. Does not change focus,
    /// install hooks, read another app or depend on browser/reader startup.
    #[test]
    fn native_msaa_listbox_indexed_batches() -> Result<(), Box<dyn std::error::Error>> {
        use windows::core::{w, Interface, PCWSTR};
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::Accessibility::AccessibleObjectFromWindow;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, SendMessageW, LB_ADDSTRING, LB_DELETESTRING,
            LB_INSERTSTRING, WINDOW_EX_STYLE, WS_POPUP,
        };

        struct FixtureWindow(HWND);
        impl Drop for FixtureWindow {
            fn drop(&mut self) {
                // SAFETY: this test created the window on this same thread.
                let _ = unsafe { DestroyWindow(self.0) };
            }
        }

        let _apartment = crate::com::Mta::enter()?;
        // SAFETY: standard system control, hidden, on this test thread.
        let window = FixtureWindow(unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("LISTBOX"),
                w!("AllAloud synthetic indexed children"),
                WS_POPUP,
                0,
                0,
                200,
                200,
                None,
                None,
                None,
                None,
            )?
        });
        const CHILDREN: i32 = 257;
        for index in 0..CHILDREN {
            let label: Vec<u16> = format!("Synthetic item {index:04}")
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            // SAFETY: this synchronous message is sent only to our owned
            // listbox; the UTF-16 string remains valid for the call.
            let inserted = unsafe {
                SendMessageW(
                    window.0,
                    LB_ADDSTRING,
                    None,
                    Some(LPARAM(PCWSTR(label.as_ptr()).0 as isize)),
                )
            };
            assert_eq!(inserted.0, index as isize);
        }
        let mut raw = std::ptr::null_mut();
        // SAFETY: request MSAA client interface of this test's own control.
        unsafe {
            AccessibleObjectFromWindow(window.0, (-4i32) as u32, &IAccessible::IID, &mut raw)?;
        }
        if raw.is_null() {
            return Err(ErrorCode::NativeFailure.into());
        }
        // SAFETY: successful call transferred this interface reference.
        let parent = unsafe { IAccessible::from_raw(raw) };
        let cancel = CancellationToken::new();
        for (start, expected) in [(0, 64), (128, 64), (256, 1), (257, 0)] {
            let observation = probe_children_with(&parent, start, 64, &cancel, |index, child| {
                // The independently generated fixture labels establish order,
                // not count or coincident native numeric identity.
                // SAFETY: the child VARIANT is owned by the current probe.
                let label = unsafe {
                    if child.Anonymous.Anonymous.vt == VT_I4 {
                        parent.get_accName(child)
                    } else {
                        let dispatch: &Option<windows::Win32::System::Com::IDispatch> =
                            &child.Anonymous.Anonymous.Anonymous.pdispVal;
                        let object: IAccessible = dispatch
                            .as_ref()
                            .ok_or(ErrorCode::Unsupported)?
                            .cast()
                            .map_err(|_| ErrorCode::Unsupported)?;
                        object.get_accName(&VARIANT::from(0i32))
                    }
                }
                .map_err(|_| ErrorCode::NativeFailure)?;
                let expected = format!("Synthetic item {:04}", start as usize + index);
                if !label.iter().copied().eq(expected.encode_utf16()) {
                    return Err(ErrorCode::Stale);
                }
                Ok(())
            })?;
            assert_eq!(observation.child_count, CHILDREN);
            assert_eq!(observation.start, start);
            assert_eq!(observation.obtained, expected);
            assert_eq!(
                observation.simple_children + observation.dispatch_children,
                expected
            );
        }
        assert_eq!(
            probe_fixture_children(&parent, 0, 65, &cancel),
            Err(ErrorCode::InvalidBudget)
        );
        // A separate fixture journal witnesses a mutation that preserves
        // count; the before/after count probe alone cannot prove continuity.
        let revision = std::cell::Cell::new(1u64);
        let original = revision.get();
        let observed = probe_children_with(&parent, 0, 1, &cancel, |_, _| {
            // SAFETY: synchronous messages to this owned fixture only.
            unsafe {
                assert_eq!(
                    SendMessageW(window.0, LB_DELETESTRING, Some(WPARAM(0)), None).0,
                    (CHILDREN - 1) as isize
                );
                assert_eq!(
                    SendMessageW(
                        window.0,
                        LB_INSERTSTRING,
                        Some(WPARAM(0)),
                        Some(LPARAM(w!("Replacement item").0 as isize))
                    )
                    .0,
                    0
                );
            }
            revision.set(original + 1);
            Ok(())
        })?;
        assert_eq!(observed.child_count, CHILDREN);
        let fenced = (revision.get() == original)
            .then_some(observed)
            .ok_or(ErrorCode::Stale);
        assert_eq!(fenced, Err(ErrorCode::Stale));
        // This fixture journal is not the production provider's revision.
        assert_eq!(
            probe_fixture_children(&parent, 0, 1, &cancel)?.child_count,
            CHILDREN
        );
        // Cancellation after native return must discard the result even
        // when the request and response were otherwise valid.
        assert_eq!(
            probe_children_with(&parent, 0, 1, &cancel, |_, _| {
                let _ = cancel.cancel();
                Ok(())
            }),
            Err(ErrorCode::Cancelled)
        );
        assert_eq!(
            probe_fixture_children(&parent, 0, 64, &cancel),
            Err(ErrorCode::Cancelled)
        );
        Ok(())
    }

    #[test]
    fn cancelled_probe_cannot_start() {
        let cancel = CancellationToken::new();
        assert_eq!(check_cancel(&cancel), Ok(()));
        let _ = cancel.cancel();
        assert_eq!(check_cancel(&cancel), Err(ErrorCode::Cancelled));
    }
}
