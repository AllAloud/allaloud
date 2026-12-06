//! Owner-local UI Automation metadata for native focus observation.
//! No text/name/value reads, no action or native interception authority.
//! This module does not own a semantic source registry or lifecycle lease.
use std::{
    marker::PhantomData,
    rc::Rc,
    time::{Duration, Instant},
};
use windows::core::Interface;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    AccessibleObjectFromWindow, CUIAutomation8, IAccessible, IUIAutomation, IUIAutomation2,
    IUIAutomationElement, UIA_DocumentControlTypeId, UIA_IsPasswordPropertyId,
    UIA_ValueIsReadOnlyPropertyId, WindowFromAccessibleObject,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FocusMetadataError {
    Stale,
    Protected,
    PermissionDenied,
    Deadline,
    NativeFailure,
    Unsupported,
}

#[derive(PartialEq, Eq)]
pub struct FocusMetadata {
    pub provider_pid: u32,
    pub root: Vec<i32>,
    pub focus: Vec<i32>,
    pub document: Option<Vec<i32>>,
    pub read_only: Option<bool>,
    pub control_type: i32,
    pub msaa: Option<MsaaEvidence>,
}

/// The caller owns the initialized COM apartment and must drop this
/// client first. No Send/Sync and no hidden worker or fallback provider.
pub struct FocusMetadataClient {
    uia: IUIAutomation,
    _local: PhantomData<Rc<()>>,
}

impl FocusMetadataClient {
    pub fn new(connection_ms: u32, transaction_ms: u32) -> Result<Self, FocusMetadataError> {
        if connection_ms == 0 || transaction_ms == 0 {
            return Err(FocusMetadataError::Deadline);
        }
        // SAFETY: caller initialized COM on this thread. Fail closed if the
        // requested native client timeouts cannot be configured.
        let uia: IUIAutomation =
            unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }
                .map_err(|_| FocusMetadataError::NativeFailure)?;
        let uia2 = uia
            .cast::<IUIAutomation2>()
            .map_err(|_| FocusMetadataError::Unsupported)?;
        unsafe {
            uia2.SetConnectionTimeout(connection_ms)
                .map_err(|_| FocusMetadataError::NativeFailure)?;
            uia2.SetTransactionTimeout(transaction_ms)
                .map_err(|_| FocusMetadataError::NativeFailure)?;
        }
        Ok(Self {
            uia,
            _local: PhantomData,
        })
    }

    /// Verify the supplied exact top-level and native focus HWND before
    /// returning metadata. The caller independently verifies foreground,
    /// desktop, process incarnation and session before/after acquisition;
    /// verify_process is called with the provider's observed PID twice.
    /// The elapsed deadline is an acceptance bound, not a guarantee that
    /// every opaque MSAA/COM call returns within it.
    pub fn observe(
        &self,
        window: HWND,
        native_focus: HWND,
        started: Instant,
        limit: Duration,
        mut verify_process: impl FnMut(u32) -> Result<(), FocusMetadataError>,
    ) -> Result<FocusMetadata, FocusMetadataError> {
        within_sample(started, limit)?;
        if window.is_invalid() || native_focus.is_invalid() {
            return Err(FocusMetadataError::Stale);
        }
        let uia = &self.uia;
        // SAFETY: property-only queries on the owner-local valid client.
        unsafe {
            let element = uia
                .GetFocusedElement()
                .map_err(|_| FocusMetadataError::Stale)?;
            within_sample(started, limit)?;
            let pid = u32::try_from(
                element
                    .CurrentProcessId()
                    .map_err(|_| FocusMetadataError::NativeFailure)?,
            )
            .map_err(|_| FocusMetadataError::Stale)?;
            verify_process(pid)?;
            within_sample(started, limit)?;
            if !element
                .CurrentHasKeyboardFocus()
                .map_err(|_| FocusMetadataError::Stale)?
                .as_bool()
            {
                return Err(FocusMetadataError::Stale);
            }
            within_sample(started, limit)?;
            let password = element
                .GetCurrentPropertyValueEx(UIA_IsPasswordPropertyId, true)
                .ok()
                .and_then(|value| bool::try_from(&value).ok());
            if password != Some(false) {
                return Err(FocusMetadataError::Protected);
            }
            within_sample(started, limit)?;
            let read_only = element
                .GetCurrentPropertyValueEx(UIA_ValueIsReadOnlyPropertyId, true)
                .ok()
                .and_then(|value| bool::try_from(&value).ok());
            within_sample(started, limit)?;
            let root_element = uia
                .ElementFromHandle(window)
                .map_err(|_| FocusMetadataError::Stale)?;
            within_sample(started, limit)?;
            let root =
                crate::uia_element::runtime_id(&root_element).ok_or(FocusMetadataError::Stale)?;
            within_sample(started, limit)?;
            let focus =
                crate::uia_element::runtime_id(&element).ok_or(FocusMetadataError::Stale)?;
            within_sample(started, limit)?;
            let control_type = element
                .CurrentControlType()
                .map_err(|_| FocusMetadataError::Stale)?
                .0;
            let document = root_and_document(uia, &element, &root_element, started, limit)?;
            let msaa = exact_msaa_evidence(uia, &element, native_focus, started, limit)?;
            within_sample(started, limit)?;
            let current = uia
                .GetFocusedElement()
                .map_err(|_| FocusMetadataError::Stale)?;
            within_sample(started, limit)?;
            if !uia
                .CompareElements(&element, &current)
                .map_err(|_| FocusMetadataError::Stale)?
                .as_bool()
            {
                return Err(FocusMetadataError::Stale);
            }
            within_sample(started, limit)?;
            if crate::uia_element::runtime_id(&current).as_ref() != Some(&focus) {
                return Err(FocusMetadataError::Stale);
            }
            within_sample(started, limit)?;
            let after_pid = u32::try_from(
                current
                    .CurrentProcessId()
                    .map_err(|_| FocusMetadataError::Stale)?,
            )
            .map_err(|_| FocusMetadataError::Stale)?;
            if after_pid != pid {
                return Err(FocusMetadataError::Stale);
            }
            verify_process(after_pid)?;
            within_sample(started, limit)?;
            if !current
                .CurrentHasKeyboardFocus()
                .map_err(|_| FocusMetadataError::Stale)?
                .as_bool()
            {
                return Err(FocusMetadataError::Stale);
            }
            within_sample(started, limit)?;
            if current
                .GetCurrentPropertyValueEx(UIA_ValueIsReadOnlyPropertyId, true)
                .ok()
                .and_then(|value| bool::try_from(&value).ok())
                != read_only
            {
                return Err(FocusMetadataError::Stale);
            }
            within_sample(started, limit)?;
            if current
                .GetCurrentPropertyValueEx(UIA_IsPasswordPropertyId, true)
                .ok()
                .and_then(|value| bool::try_from(&value).ok())
                != Some(false)
            {
                return Err(FocusMetadataError::Protected);
            }
            within_sample(started, limit)?;
            let after_root = uia
                .ElementFromHandle(window)
                .map_err(|_| FocusMetadataError::Stale)?;
            within_sample(started, limit)?;
            if !uia
                .CompareElements(&root_element, &after_root)
                .map_err(|_| FocusMetadataError::Stale)?
                .as_bool()
            {
                return Err(FocusMetadataError::Stale);
            }
            within_sample(started, limit)?;
            if crate::uia_element::runtime_id(&after_root).as_ref() != Some(&root)
                || root_and_document(uia, &current, &after_root, started, limit)? != document
            {
                return Err(FocusMetadataError::Stale);
            }
            within_sample(started, limit)?;
            if current
                .CurrentControlType()
                .map_err(|_| FocusMetadataError::Stale)?
                .0
                != control_type
                || exact_msaa_evidence(uia, &current, native_focus, started, limit)? != msaa
            {
                return Err(FocusMetadataError::Stale);
            }
            within_sample(started, limit)?;
            Ok(FocusMetadata {
                provider_pid: pid,
                root,
                focus,
                document,
                read_only,
                control_type,
                msaa,
            })
        }
    }
}

fn within_sample(started: Instant, limit: Duration) -> Result<(), FocusMetadataError> {
    if started.elapsed() >= limit {
        Err(FocusMetadataError::Deadline)
    } else {
        Ok(())
    }
}

/// Exact HWND client-object evidence. UIA and MSAA may share a provider
/// proxy; even agreement does not establish independent C1 authority.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MsaaEvidence {
    pub role: i32,
    pub state: u32,
}

fn exact_msaa_evidence(
    uia: &IUIAutomation,
    element: &IUIAutomationElement,
    focus: HWND,
    started: Instant,
    limit: Duration,
) -> Result<Option<MsaaEvidence>, FocusMetadataError> {
    use crate::ia2::msaa_states as states;
    within_sample(started, limit)?;
    // Only a native object independently corroborated by the exact
    // focused HWND, not a guessed descendant or a window's arbitrary child.
    // SAFETY: read-only queries on valid native/UIA references.
    unsafe {
        if element.CurrentNativeWindowHandle().ok() != Some(focus) {
            return Ok(None);
        }
        within_sample(started, limit)?;
        let Ok(own) = uia.ElementFromHandle(focus) else {
            return Ok(None);
        };
        within_sample(started, limit)?;
        if !uia
            .CompareElements(element, &own)
            .is_ok_and(|same| same.as_bool())
        {
            return Ok(None);
        }
        within_sample(started, limit)?;
        const OBJID_CLIENT: u32 = 0xffff_fffc;
        let mut raw = std::ptr::null_mut();
        if AccessibleObjectFromWindow(focus, OBJID_CLIENT, &IAccessible::IID, &mut raw).is_err()
            || raw.is_null()
        {
            return Ok(None);
        }
        let acc = IAccessible::from_raw(raw);
        within_sample(started, limit)?;
        let mut hwnd = HWND::default();
        if WindowFromAccessibleObject(&acc, Some(&mut hwnd)).is_err() || hwnd != focus {
            return Ok(None);
        }
        within_sample(started, limit)?;
        let child = VARIANT::from(0i32);
        let Some(state) = acc
            .get_accState(&child)
            .ok()
            .and_then(|state| i32::try_from(&state).ok())
        else {
            return Ok(None);
        };
        let state = state as u32;
        if state & states::STATE_SYSTEM_PROTECTED != 0 {
            return Err(FocusMetadataError::Protected);
        }
        within_sample(started, limit)?;
        if state & states::STATE_SYSTEM_FOCUSED == 0
            || state & states::STATE_SYSTEM_UNAVAILABLE != 0
        {
            return Ok(None);
        }
        let Some(role) = acc
            .get_accRole(&child)
            .ok()
            .and_then(|role| i32::try_from(&role).ok())
        else {
            return Ok(None);
        };
        within_sample(started, limit)?;
        if role <= 0 {
            return Ok(None);
        }
        // Transient selection/toggle state is not native identity.
        let mask = states::STATE_SYSTEM_FOCUSED
            | states::STATE_SYSTEM_PROTECTED
            | states::STATE_SYSTEM_READONLY
            | states::STATE_SYSTEM_UNAVAILABLE
            | states::STATE_SYSTEM_FOCUSABLE;
        Ok(Some(MsaaEvidence {
            role,
            state: state & mask,
        }))
    }
}

fn root_and_document(
    uia: &IUIAutomation,
    focus: &IUIAutomationElement,
    root: &IUIAutomationElement,
    started: Instant,
    limit: Duration,
) -> Result<Option<Vec<i32>>, FocusMetadataError> {
    within_sample(started, limit)?;
    // SAFETY: metadata-only walk over native references, no content reads.
    unsafe {
        let walker = uia
            .RawViewWalker()
            .map_err(|_| FocusMetadataError::NativeFailure)?;
        let mut node = focus.clone();
        let mut document = None;
        for _ in 0..40 {
            within_sample(started, limit)?;
            if document.is_none()
                && node
                    .CurrentControlType()
                    .map_err(|_| FocusMetadataError::Stale)?
                    == UIA_DocumentControlTypeId
            {
                within_sample(started, limit)?;
                document =
                    Some(crate::uia_element::runtime_id(&node).ok_or(FocusMetadataError::Stale)?);
            }
            within_sample(started, limit)?;
            if uia
                .CompareElements(&node, root)
                .map_err(|_| FocusMetadataError::Stale)?
                .as_bool()
            {
                within_sample(started, limit)?;
                return Ok(document);
            }
            within_sample(started, limit)?;
            node = walker
                .GetParentElement(&node)
                .map_err(|_| FocusMetadataError::Stale)?;
        }
    }
    Err(FocusMetadataError::Stale)
}
