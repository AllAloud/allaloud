//! Native notification registration on an explicitly owned synthetic button.
//! Caller owns permission, original observation tickets and semantic admission.
//! No desktop-wide capture, native input, runtime dependency or general provider grant.
use std::{marker::PhantomData, rc::Rc, sync::Arc};
use windows::core::{implement, Interface, BSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomation5, IUIAutomationElement,
    IUIAutomationNotificationEventHandler, IUIAutomationNotificationEventHandler_Impl,
    NotificationKind, NotificationKind_ActionCompleted, NotificationProcessing,
    NotificationProcessing_ImportantMostRecent, TreeScope_Element, UIA_ButtonControlTypeId,
};

fn failure(error: impl std::fmt::Debug) -> String {
    format!("{error:?}")
}

pub struct ScopedNotification<'a> {
    sender: Option<&'a IUIAutomationElement>,
    kind: NotificationKind,
    processing: NotificationProcessing,
    display: &'a BSTR,
    pid: u32,
    runtime_id: &'a [i32],
}

impl ScopedNotification<'_> {
    /// Called only after the caller validates its original pre-acquisition
    /// ticket. Check source metadata independently, before copying content.
    pub fn verify_source(&self) -> Result<(), String> {
        let sender = self.sender.ok_or("native sender absent")?;
        // SAFETY: read-only properties of the actual scoped callback.
        let pid = unsafe { sender.CurrentProcessId() }.map_err(failure)?;
        let same_pid = u32::try_from(pid).map_err(failure)? == self.pid;
        if !same_pid {
            return Err("native notification source process mismatch".into());
        }
        let id = crate::uia_element::runtime_id(sender);
        let same_id = id.as_deref() == Some(self.runtime_id);
        let password = unsafe { sender.CurrentIsPassword() }
            .map_err(failure)?
            .as_bool();
        let role = unsafe { sender.CurrentControlType() }.map_err(failure)?;
        let button = role == UIA_ButtonControlTypeId;
        let same_kind = self.kind == NotificationKind_ActionCompleted;
        let same_processing = self.processing == NotificationProcessing_ImportantMostRecent;
        if !same_id || password || !button || !same_kind || !same_processing {
            // Only content-free diagnostics from this private synthetic
            // source. In particular, do not log IDs, HWNDs or text.
            return Err(format!(
                "native notification source mismatch: runtime_id={same_id} id_present={} password={password} button={button} role={} kind={} processing={} expected_kind={same_kind} expected_processing={same_processing}",
                id.is_some(), role.0, self.kind.0, self.processing.0
            ));
        }
        Ok(())
    }

    /// Copy only a bounded independently known synthetic payload. The
    /// incoming BSTR was allocated by UIA, outside caller accounting.
    /// This is not an arbitrary production notification capture API.
    pub fn copy_exact_text(&self, expected: &str) -> Result<String, String> {
        if expected.is_empty()
            || expected.len() > 128
            || !self.display.iter().copied().eq(expected.encode_utf16())
        {
            return Err("native synthetic payload mismatch".into());
        }
        String::from_utf16(self.display).map_err(failure)
    }
}

type Callback = dyn for<'a> Fn(ScopedNotification<'a>) + Send + Sync;

#[implement(IUIAutomationNotificationEventHandler)]
struct Handler {
    pid: u32,
    runtime_id: Vec<i32>,
    callback: Arc<Callback>,
}

impl IUIAutomationNotificationEventHandler_Impl for Handler_Impl {
    fn HandleNotificationEvent(
        &self,
        sender: windows::core::Ref<IUIAutomationElement>,
        kind: NotificationKind,
        processing: NotificationProcessing,
        display: &BSTR,
        _activity: &BSTR,
    ) -> windows::core::Result<()> {
        (self.callback)(ScopedNotification {
            sender: sender.as_ref(),
            kind,
            processing,
            display,
            pid: self.pid,
            runtime_id: &self.runtime_id,
        });
        Ok(())
    }
}

/// The same installing MTA owner must unregister and release this client.
/// Explicit close result is authoritative, not Drop or logical retirement.
pub struct ScopedNotificationRegistration {
    uia: IUIAutomation5,
    root: IUIAutomationElement,
    handler: IUIAutomationNotificationEventHandler,
    active: bool,
    _owner: PhantomData<Rc<()>>,
}

impl ScopedNotificationRegistration {
    pub fn open(
        button: HWND,
        pid: u32,
        callback: impl for<'a> Fn(ScopedNotification<'a>) + Send + Sync + 'static,
    ) -> Result<Self, String> {
        if button.is_invalid() || pid == 0 {
            return Err("invalid private button".into());
        }
        // SAFETY: caller owns initialized MTA and an exact private HWND.
        let uia: IUIAutomation =
            unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }
                .map_err(failure)?;
        let timeouts = uia.cast::<IUIAutomation2>().map_err(failure)?;
        // SAFETY: original local UIA client only.
        unsafe {
            timeouts.SetConnectionTimeout(1000).map_err(failure)?;
            timeouts.SetTransactionTimeout(1000).map_err(failure)?;
        }
        let root = unsafe { uia.ElementFromHandle(button) }.map_err(failure)?;
        if u32::try_from(unsafe { root.CurrentProcessId() }.map_err(failure)?).map_err(failure)?
            != pid
            || unsafe { root.CurrentIsPassword() }
                .map_err(failure)?
                .as_bool()
            || unsafe { root.CurrentControlType() }.map_err(failure)? != UIA_ButtonControlTypeId
        {
            return Err("private button metadata mismatch".into());
        }
        let runtime_id = crate::uia_element::runtime_id(&root).ok_or("native runtime ID absent")?;
        let uia = uia.cast::<IUIAutomation5>().map_err(failure)?;
        let handler: IUIAutomationNotificationEventHandler = Handler {
            pid,
            runtime_id,
            callback: Arc::new(callback),
        }
        .into();
        // SAFETY: exact owned element, not root desktop or subtree.
        unsafe { uia.AddNotificationEventHandler(&root, TreeScope_Element, None, &handler) }
            .map_err(failure)?;
        Ok(Self {
            uia,
            root,
            handler,
            active: true,
            _owner: PhantomData,
        })
    }

    pub fn close(&mut self) -> Result<(), String> {
        if self.active {
            // SAFETY: original registration and original MTA owner.
            unsafe {
                self.uia
                    .RemoveNotificationEventHandler(&self.root, &self.handler)
            }
            .map_err(failure)?;
            self.active = false;
        }
        Ok(())
    }
}
impl Drop for ScopedNotificationRegistration {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
