//! Narrow desktop-reader adapter: bounded focus queries and notification wakeups.
//! Reuses the vendored exception-safe AX primitives, without screenshot access or a tree cache.
use super::*;
use core_foundation::runloop::{kCFRunLoopDefaultMode, CFRunLoop};

/// A partial, privacy-filtered focus snapshot. It does not contain editable field contents.
#[derive(Clone, Debug)]
pub struct ReaderFocus {
    pub element: ElementData,
    pub application_pid: i32,
    pub application_name: Option<String>,
    pub window_title: Option<String>,
    pub window_generation: u64,
    pub focus_generation: u64,
    pub password: bool,
}

pub fn reader_accessibility_trusted() -> bool {
    unsafe { safe_ax_is_process_trusted() }
}

/// This session must remain on its owner thread (observer source and AX objects).
pub struct ReaderSession {
    system: AXElement,
    observed_pid: i32,
    previous_pid: i32,
    observer: Option<AXElement>,
    previous_focus: Option<AXElement>,
    previous_window: Option<AXElement>,
    focus_generation: u64,
    window_generation: u64,
    _thread_affinity: std::marker::PhantomData<std::rc::Rc<()>>,
}

fn object_attr(element: &AXElement, attribute: &str) -> Option<AXElement> {
    ax_attr(element.as_ptr(), attribute).map(AXElement::from_owned)
}

fn same(a: Option<&AXElement>, b: Option<&AXElement>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => unsafe { safe_cf_equal(a.as_ptr(), b.as_ptr()) },
        (None, None) => true,
        _ => false,
    }
}

// Do not read, allocate, block, or send potentially sensitive contents in a callback.
// Returning from the CFRunLoop source wakes the owner, which re-queries the current focus.
unsafe extern "C" fn wake(
    _observer: CFTypeRef,
    _element: AXUIElementRef,
    _notification: CFTypeRef,
    _context: *mut c_void,
) {
}

impl ReaderSession {
    pub fn new() -> Result<Self> {
        if !reader_accessibility_trusted() {
            return Err(Error::PermissionDenied {
                instructions: accessibility_grant_instructions(),
            });
        }
        let system = AXElement::from_owned(unsafe { safe_ax_create_system_wide() });
        if system.is_null() {
            return Err(Error::Platform {
                code: -1,
                message: "Cannot create system-wide AX object".into(),
            });
        }
        // System-wide timeout is process-local and bounds calls on all AX elements.
        let status = unsafe { safe_ax_set_messaging_timeout(system.as_ptr(), 0.15) };
        if status != AX_ERROR_SUCCESS {
            return Err(Error::Platform {
                code: status as i64,
                message: "Cannot bound AX messaging".into(),
            });
        }
        Ok(Self {
            system,
            observed_pid: 0,
            previous_pid: 0,
            observer: None,
            previous_focus: None,
            previous_window: None,
            focus_generation: 0,
            window_generation: 0,
            _thread_affinity: std::marker::PhantomData,
        })
    }

    fn observe(&mut self, pid: i32, app: &AXElement) {
        if pid == self.observed_pid {
            return;
        }
        self.observer = None; // releasing the observer removes its run-loop source
        self.observed_pid = pid;
        let mut ptr: CFTypeRef = std::ptr::null();
        if unsafe { safe_ax_observer_create(pid, wake, &mut ptr) } != AX_ERROR_SUCCESS
            || ptr.is_null()
        {
            return; // polling remains available
        }
        let observer = AXElement::from_owned(ptr);
        let mut registered = false;
        // Support is application-specific. Do not discard supported notifications merely
        // because another notification is unsupported.
        for name in [
            "AXFocusedUIElementChanged",
            "AXFocusedWindowChanged",
            "AXValueChanged",
            "AXSelectedChildrenChanged",
        ] {
            let notification = CFString::new(name);
            let status = unsafe {
                safe_ax_observer_add_notification(
                    observer.as_ptr(),
                    app.as_ptr(),
                    notification.as_concrete_TypeRef() as CFTypeRef,
                    std::ptr::null_mut(),
                )
            };
            registered |= status == AX_ERROR_SUCCESS;
        }
        if registered {
            let source = unsafe { safe_ax_observer_get_run_loop_source(observer.as_ptr()) };
            if !source.is_null() {
                unsafe { safe_cf_run_loop_add_source(source) };
                self.observer = Some(observer);
            }
        }
    }

    /// Sleep at most one poll interval; notifications can wake it earlier.
    pub fn wait(&self, interval: Duration) {
        if self.observer.is_some() {
            let start = Instant::now();
            let result = CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, interval, true);
            if matches!(
                result,
                core_foundation::runloop::CFRunLoopRunResult::Finished
            ) {
                std::thread::sleep(interval.saturating_sub(start.elapsed()));
            }
        } else {
            std::thread::sleep(interval);
        }
    }

    /// Re-read the system's current focus; discard a sample if focus changed during reads.
    pub fn snapshot(&mut self) -> Option<ReaderFocus> {
        let app = object_attr(&self.system, "AXFocusedApplication")?;
        let mut pid = 0;
        if unsafe { safe_ax_get_pid(app.as_ptr(), &mut pid) } != AX_ERROR_SUCCESS || pid <= 0 {
            return None;
        }
        self.observe(pid, &app);
        let focus = object_attr(&app, "AXFocusedUIElement")?;
        let window = object_attr(&app, "AXFocusedWindow");
        let ptr = focus.as_ptr();
        let role_name = ax_string(ptr, "AXRole")?;
        let subrole = ax_string(ptr, "AXSubrole");
        let role = map_ax_role(&role_name, subrole.as_deref());
        // No editable contents or generic raw attribute dumps in this foundation.
        let password =
            role_name == "AXSecureTextField" || subrole.as_deref() == Some("AXSecureTextField");
        let mut element = ElementData::for_role(role);
        if !password {
            element.name = ax_string(ptr, "AXTitle").filter(|s| !s.is_empty());
        }
        if !password && element.name.is_none() && !matches!(role, Role::TextField | Role::TextArea)
        {
            element.name = ax_string(ptr, "AXDescription").filter(|s| !s.is_empty());
        }
        if !password && matches!(role, Role::StaticText | Role::Slider | Role::ProgressBar) {
            element.value = ax_string(ptr, "AXValue")
                .or_else(|| ax_number_f64(ptr, "AXValue").map(|v| v.to_string()));
        }
        element.states.focused = true;
        element.states.focusable = true;
        element.states.enabled = ax_bool(ptr, "AXEnabled").unwrap_or(true);
        element.states.selected = ax_bool(ptr, "AXSelected").unwrap_or(false);
        element.states.expanded = ax_bool(ptr, "AXExpanded");
        if matches!(role, Role::CheckBox | Role::RadioButton | Role::Switch) {
            element.states.checked = match ax_number_i32(ptr, "AXValue") {
                Some(0) => Some(Toggled::Off),
                Some(1) => Some(Toggled::On),
                Some(2) => Some(Toggled::Mixed),
                _ => None,
            };
        }
        let application_name = ax_string(app.as_ptr(), "AXTitle");
        let window_title = window
            .as_ref()
            .and_then(|w| ax_string(w.as_ptr(), "AXTitle"));
        let current_app = object_attr(&self.system, "AXFocusedApplication")?;
        let current_focus = object_attr(&current_app, "AXFocusedUIElement")?;
        let current_window = object_attr(&current_app, "AXFocusedWindow");
        if !same(Some(&app), Some(&current_app))
            || !same(Some(&focus), Some(&current_focus))
            || !same(window.as_ref(), current_window.as_ref())
        {
            return None;
        }
        if !same(self.previous_focus.as_ref(), Some(&focus)) {
            self.focus_generation = self.focus_generation.wrapping_add(1);
        }
        if self.previous_pid != pid || !same(self.previous_window.as_ref(), window.as_ref()) {
            self.window_generation = self.window_generation.wrapping_add(1);
        }
        self.previous_focus = Some(focus);
        self.previous_window = window;
        self.previous_pid = pid;
        Some(ReaderFocus {
            element,
            application_pid: pid,
            application_name,
            window_title,
            window_generation: self.window_generation,
            focus_generation: self.focus_generation,
            password,
        })
    }
}
