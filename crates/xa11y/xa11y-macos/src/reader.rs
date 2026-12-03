//! Narrow desktop-reader adapter: bounded focus queries and notification wakeups.
//! Reuses the vendored exception-safe AX primitives, without screenshot access or a tree cache.
use super::*;
use core_foundation::runloop::{kCFRunLoopDefaultMode, CFRunLoop};

extern "C" {
    fn safe_reader_is_element(value: CFTypeRef) -> bool;
    fn safe_reader_string_length(value: CFTypeRef) -> isize;
    fn safe_ax_copy_parameterized_attribute_value(
        element: AXUIElementRef,
        attribute: CFStringRef,
        parameter: CFTypeRef,
        value: *mut CFTypeRef,
    ) -> i32;
    fn safe_reader_extract_range(value: CFTypeRef, range: *mut NativeRange) -> bool;
}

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
    observer_retry_after: Option<Instant>,
    previous_pid: i32,
    observer: Option<AXElement>,
    observer_source: Option<AXElement>,
    observed_focus: Option<AXElement>,
    focus_notifications: u8,
    focus_retry_after: Option<Instant>,
    previous_focus: Option<AXElement>,
    previous_window: Option<AXElement>,
    focus_generation: u64,
    window_generation: u64,
    _thread_affinity: std::marker::PhantomData<std::rc::Rc<()>>,
}

fn object_attr(element: &AXElement, attribute: &str) -> Option<AXElement> {
    let value = AXElement::from_owned(ax_attr(element.as_ptr(), attribute)?);
    unsafe { safe_reader_is_element(value.as_ptr()) }.then_some(value)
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
            observer_retry_after: None,
            previous_pid: 0,
            observer: None,
            observer_source: None,
            observed_focus: None,
            focus_notifications: 0,
            focus_retry_after: None,
            previous_focus: None,
            previous_window: None,
            focus_generation: 0,
            window_generation: 0,
            _thread_affinity: std::marker::PhantomData,
        })
    }

    fn observe(&mut self, pid: i32, app: &AXElement) {
        if pid == self.observed_pid
            && (self.observer.is_some()
                || self
                    .observer_retry_after
                    .is_some_and(|deadline| Instant::now() < deadline))
        {
            return;
        }
        self.remove_observer();
        self.observed_pid = pid;
        // Failed registration must not permanently disable notifications for this PID.
        self.observer_retry_after = Some(Instant::now() + Duration::from_secs(2));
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
            "AXSelectedTextChanged",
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
        // Even if application-level notifications are all unsupported,
        // the focused element may support value/selection notifications.
        // Preserve the observer if it can supply a run-loop source.
        if registered || !observer.is_null() {
            let source = unsafe { safe_ax_observer_get_run_loop_source(observer.as_ptr()) };
            if !source.is_null() {
                unsafe { safe_cf_run_loop_add_source(source) };
                self.observer_source = Some(AXElement::from_borrowed(source));
                self.observer = Some(observer);
            }
        }
    }

    /// Observe the current element only. One owner and at most three focused
    /// subscriptions, replaced on focus change. Unsupported notifications use
    /// the existing polling fallback; retry only after a bounded interval.
    fn observe_focus(&mut self, focus: &AXElement) {
        const NAMES: [&str; 3] = ["AXValueChanged", "AXSelectedTextChanged", "AXTitleChanged"];
        if same(self.observed_focus.as_ref(), Some(focus))
            && (self.focus_notifications != 0
                || self
                    .focus_retry_after
                    .is_some_and(|deadline| Instant::now() < deadline))
        {
            return;
        }
        self.remove_focus_observer();
        let Some(observer) = self.observer.as_ref() else {
            return;
        };
        self.observed_focus = Some(focus.clone());
        self.focus_retry_after = Some(Instant::now() + Duration::from_secs(2));
        for (index, name) in NAMES.into_iter().enumerate() {
            let notification = CFString::new(name);
            let status = unsafe {
                safe_ax_observer_add_notification(
                    observer.as_ptr(),
                    focus.as_ptr(),
                    notification.as_concrete_TypeRef() as CFTypeRef,
                    std::ptr::null_mut(),
                )
            };
            if status == AX_ERROR_SUCCESS {
                self.focus_notifications |= 1u8 << index;
            }
        }
    }

    fn remove_focus_observer(&mut self) {
        let old = self.observed_focus.take();
        let registered = std::mem::take(&mut self.focus_notifications);
        self.focus_retry_after = None;
        if let (Some(observer), Some(old)) = (self.observer.as_ref(), old) {
            for (index, name) in ["AXValueChanged", "AXSelectedTextChanged", "AXTitleChanged"]
                .into_iter()
                .enumerate()
            {
                if registered & (1u8 << index) != 0 {
                    let notification = CFString::new(name);
                    // The element may have disappeared; removing the local
                    // observer source on app switch/drop is still mandatory.
                    let _ = unsafe {
                        safe_ax_observer_remove_notification(
                            observer.as_ptr(),
                            old.as_ptr(),
                            notification.as_concrete_TypeRef() as CFTypeRef,
                        )
                    };
                }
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
    pub fn system_focused_pid(&self) -> Option<i32> {
        let app = object_attr(&self.system, "AXFocusedApplication")?;
        let mut pid = 0;
        (unsafe { safe_ax_get_pid(app.as_ptr(), &mut pid) } == AX_ERROR_SUCCESS && pid > 0)
            .then_some(pid)
    }

    /// The workspace can identify a foreground application even when the
    /// system-wide AX query is unavailable. Conflicting identities are a
    /// transition, not permission to read an inactive application's contents.
    pub fn focused_pid(&self) -> Option<i32> {
        let ax = self.system_focused_pid();
        let workspace = crate::reader_frontmost_pid();
        reconcile_foreground(ax, workspace)
    }

    // The system's focused-application proxy is sufficient to identify the PID,
    // but some providers expose app-level attributes only on a freshly created root.
    fn focused_application(&self) -> Option<(i32, AXElement)> {
        let pid = self.focused_pid()?;
        let app = AXElement::from_owned(unsafe { safe_ax_create_application(pid) });
        (!app.is_null()).then_some((pid, app))
    }

    /// Lab-only structural diagnostics for a caller-authorized synthetic fixture.
    /// No text, names, window titles, tree dumps, or activation is performed.
    pub fn application_focus_available(&self, pid: i32) -> (bool, bool) {
        if pid <= 0 {
            return (false, false);
        }
        let app = AXElement::from_owned(unsafe { safe_ax_create_application(pid) });
        if app.is_null() {
            return (false, false);
        }
        (
            object_attr(&app, "AXFocusedWindow").is_some(),
            object_attr(&app, "AXFocusedUIElement").is_some(),
        )
    }

    /// Explicit read-only window traversal. No editable content, no actions, no
    /// background application reads. Refuse incomplete or stale snapshots.
    pub fn read_window(&self, generation: u64) -> Option<Vec<ElementData>> {
        const MAX_NODES: usize = 64;
        const MAX_DEPTH: usize = 12;
        let deadline = Instant::now() + Duration::from_millis(600);
        if generation != self.window_generation
            || generation == 0
            || !reader_accessibility_trusted()
        {
            return None;
        }
        let old = self.previous_window.as_ref()?;
        let (pid, app) = self.focused_application()?;
        if pid != self.previous_pid {
            return None;
        }
        let window = object_attr(&app, "AXFocusedWindow")?;
        if !same(Some(old), Some(&window)) {
            return None;
        }
        let mut stack = vec![(window, 0usize)];
        let mut visited: Vec<AXElement> = Vec::new();
        let mut result = Vec::new();
        while let Some((node, depth)) = stack.pop() {
            if Instant::now() >= deadline || depth > MAX_DEPTH || visited.len() >= MAX_NODES {
                return None;
            }
            if visited
                .iter()
                .any(|previous| same(Some(previous), Some(&node)))
            {
                continue;
            }
            let ptr = node.as_ptr();
            let mut owner = 0;
            if unsafe { safe_ax_get_pid(ptr, &mut owner) } != AX_ERROR_SUCCESS || owner != pid {
                return None;
            }
            let role_name = ax_string(ptr, "AXRole")?;
            let subrole = ax_string(ptr, "AXSubrole");
            let secure =
                role_name == "AXSecureTextField" || subrole.as_deref() == Some("AXSecureTextField");
            let role = map_ax_role(&role_name, subrole.as_deref());
            let mut element = ElementData::for_role(role);
            if !secure && !matches!(role, Role::TextField | Role::TextArea) {
                element.name = ax_string(ptr, "AXTitle")
                    .or_else(|| ax_string(ptr, "AXDescription"))
                    .filter(|s| s.len() <= 1024 && !s.is_empty());
                if role == Role::StaticText && element.name.is_none() {
                    element.name = ax_string(ptr, "AXValue").filter(|s| s.len() <= 1024);
                }
            }
            element.states.enabled = ax_bool(ptr, "AXEnabled").unwrap_or(true);
            element.states.visible = !ax_bool(ptr, "AXHidden").unwrap_or(false);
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
            // Never descend into editable or secure fields, including their
            // provider-specific text descendants.
            let children = if secure
                || !element.states.visible
                || matches!(role, Role::TextArea | Role::TextField)
            {
                Vec::new()
            } else {
                bounded_children(
                    ptr,
                    MAX_NODES.saturating_sub(visited.len() + stack.len() + 1),
                )?
            };
            visited.push(node);
            result.push(element);
            stack.extend(children.into_iter().rev().map(|child| (child, depth + 1)));
        }
        if Instant::now() >= deadline {
            return None;
        }
        let (current_pid, current_app) = self.focused_application()?;
        if current_pid != pid {
            return None;
        }
        let current_window = object_attr(&current_app, "AXFocusedWindow")?;
        if Instant::now() >= deadline
            || !reader_accessibility_trusted()
            || !same(Some(old), Some(&current_window))
        {
            return None;
        }
        Some(result)
    }

    pub fn snapshot(&mut self) -> Option<ReaderFocus> {
        self.snapshot_scoped(None)
    }

    /// For fixture tools: refuse other applications before collecting control attributes.
    pub fn snapshot_for_pid(&mut self, pid: i32) -> Option<ReaderFocus> {
        self.snapshot_scoped(Some(pid))
    }

    fn snapshot_scoped(&mut self, expected_pid: Option<i32>) -> Option<ReaderFocus> {
        let result = self.acquire_snapshot(expected_pid);
        if result.is_none() {
            // Failed or conflicting samples retire old focus/window leases.
            self.previous_focus = None;
            self.previous_window = None;
            self.previous_pid = 0;
            self.remove_focus_observer();
        }
        result
    }

    fn acquire_snapshot(&mut self, expected_pid: Option<i32>) -> Option<ReaderFocus> {
        if !reader_accessibility_trusted() {
            self.remove_observer();
            self.observed_pid = 0;
            return None;
        }
        let (pid, app) = self.focused_application()?;
        if expected_pid.is_some_and(|expected| expected != pid) {
            return None;
        }
        self.observe(pid, &app);
        let focus = object_attr(&app, "AXFocusedUIElement")?;
        let window = object_attr(&app, "AXFocusedWindow");
        let ptr = focus.as_ptr();
        let mut owner = 0;
        if unsafe { safe_ax_get_pid(ptr, &mut owner) } != AX_ERROR_SUCCESS || owner != pid {
            return None;
        }
        self.observe_focus(&focus);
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
        let (current_pid, current_app) = self.focused_application()?;
        if current_pid != pid {
            return None;
        }
        let current_focus = object_attr(&current_app, "AXFocusedUIElement")?;
        let current_window = object_attr(&current_app, "AXFocusedWindow");
        if !same(Some(&focus), Some(&current_focus))
            || !same(window.as_ref(), current_window.as_ref())
        {
            return None;
        }
        if self.previous_pid != pid || !same(self.previous_focus.as_ref(), Some(&focus)) {
            self.focus_generation = self.focus_generation.checked_add(1)?;
        }
        if self.previous_pid != pid || !same(self.previous_window.as_ref(), window.as_ref()) {
            self.window_generation = self.window_generation.checked_add(1)?;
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

/// A bounded native text sample; offsets use AX UTF-16 units, not Rust byte offsets.
pub struct ReaderText {
    pub text: String,
    pub start: usize,
    pub length: usize,
    /// Provider visual-line range, UTF-16 start and length. No inferred selection direction.
    pub line: Option<(usize, usize)>,
}

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct NativeRange {
    location: isize,
    length: isize,
}

fn selected_range(element: &AXElement) -> Option<NativeRange> {
    let value = AXElement::from_owned(ax_attr(element.as_ptr(), "AXSelectedTextRange")?);
    extract_range(&value)
}

fn extract_range(value: &AXElement) -> Option<NativeRange> {
    let mut range = NativeRange::default();
    let ok = unsafe { safe_reader_extract_range(value.as_ptr(), &mut range) };
    (ok && range.location >= 0 && range.length >= 0).then_some(range)
}

fn parameterized(
    element: &AXElement,
    name: &str,
    parameter: CFTypeRef,
) -> std::result::Result<AXElement, i32> {
    let name = CFString::new(name);
    let mut value: CFTypeRef = std::ptr::null();
    let status = unsafe {
        safe_ax_copy_parameterized_attribute_value(
            element.as_ptr(),
            name.as_concrete_TypeRef() as CFTypeRef,
            parameter,
            &mut value,
        )
    };
    let owned = AXElement::from_owned(value);
    if status == AX_ERROR_SUCCESS && !owned.is_null() {
        Ok(owned)
    } else {
        Err(if status == AX_ERROR_SUCCESS {
            AX_ERROR_NO_VALUE
        } else {
            status
        })
    }
}

fn bounded_string(value: &AXElement, count: usize) -> Option<String> {
    // Inspect UTF-16 length before allocating the Rust copy. A native provider
    // can still return an unexpectedly large IPC result; this caps our copy.
    if usize::try_from(unsafe { safe_reader_string_length(value.as_ptr()) }).ok()? != count {
        return None;
    }
    let string = unsafe { CFString::wrap_under_get_rule(value.as_ptr() as *const _) }.to_string();
    (string.encode_utf16().count() == count).then_some(string)
}

fn read_bounded_text(focus: &AXElement, count: usize) -> Option<String> {
    if count == 0 {
        return Some(String::new());
    }
    let range = AXElement::from_owned(unsafe {
        safe_ax_value_create_cf_range(0, isize::try_from(count).ok()?)
    });
    if range.is_null() {
        return None;
    }
    match parameterized(focus, "AXStringForRange", range.as_ptr()) {
        Ok(value) => bounded_string(&value, count),
        // Only missing/unsupported parameterized API permits fallback, never
        // transient errors or denied permission. Caller already bounds count.
        Err(AX_ERROR_ATTRIBUTE_UNSUPPORTED | AX_ERROR_NO_VALUE | -25213) => {
            let value = AXElement::from_owned(ax_attr(focus.as_ptr(), "AXValue")?);
            bounded_string(&value, count)
        }
        Err(_) => None,
    }
}

fn visual_line(focus: &AXElement, caret: usize, count: usize) -> Option<(usize, usize)> {
    let index = CFNumber::from(i64::try_from(caret).ok()?);
    let line = parameterized(
        focus,
        "AXLineForIndex",
        index.as_concrete_TypeRef() as CFTypeRef,
    )
    .ok()?;
    let mut number = 0i64;
    if unsafe {
        safe_cf_get_type_id(line.as_ptr()) != safe_cf_number_get_type_id()
            || !safe_cf_number_get_value(
                line.as_ptr(),
                CF_NUMBER_SINT64,
                (&mut number as *mut i64).cast(),
            )
    } || number < 0
    {
        return None;
    }
    let value = parameterized(focus, "AXRangeForLine", line.as_ptr()).ok()?;
    let range = extract_range(&value)?;
    let start = usize::try_from(range.location).ok()?;
    let len = usize::try_from(range.length).ok()?;
    let end = start.checked_add(len)?;
    (start <= caret && caret <= end && end <= count).then_some((start, len))
}

impl ReaderSession {
    fn remove_observer(&mut self) {
        self.remove_focus_observer();
        if let Some(source) = self.observer_source.take() {
            unsafe { safe_cf_run_loop_remove_source(source.as_ptr()) };
        }
        self.observer = None;
    }

    // Re-resolve an explicitly scoped synthetic fixture target. No generic
    // runtime AOM identity is accepted here; this is not a C3 action port.
    fn fixture_focus(&self, pid: i32, generation: u64) -> Option<AXElement> {
        if generation == 0
            || generation != self.focus_generation
            || self.previous_pid != pid
            || !reader_accessibility_trusted()
            || !crate::reader_application_matches(pid, &["org.allaloud.validation"])
            || crate::reader_frontmost_pid() != Some(pid)
        {
            return None;
        }
        let old = self.previous_focus.as_ref()?;
        let old_window = self.previous_window.as_ref()?;
        let (current_pid, app) = self.focused_application()?;
        if current_pid != pid {
            return None;
        }
        let focus = object_attr(&app, "AXFocusedUIElement")?;
        let window = object_attr(&app, "AXFocusedWindow")?;
        if !same(Some(old), Some(&focus)) || !same(Some(old_window), Some(&window)) {
            return None;
        }
        let mut owner = 0;
        (unsafe { safe_ax_get_pid(focus.as_ptr(), &mut owner) } == AX_ERROR_SUCCESS && owner == pid)
            .then_some(focus)
    }

    /// Explicit test-only action. The caller must separately verify application
    /// state and the fixture's independent effect journal; a receipt is not success.
    pub fn press_fixture_checkbox(&self, pid: i32, generation: u64) -> Option<i32> {
        let focus = self.fixture_focus(pid, generation)?;
        let ptr = focus.as_ptr();
        if ax_string(ptr, "AXRole").as_deref() != Some("AXCheckBox")
            || ax_string(ptr, "AXIdentifier").as_deref() != Some("allaloud.fixture.action-checkbox")
            || ax_bool(ptr, "AXEnabled") != Some(true)
            || ax_number_i32(ptr, "AXValue") != Some(0)
            || !ax_action_names(ptr).iter().any(|name| name == "AXPress")
        {
            return None;
        }
        // Check current scope again immediately before dispatch. A native call
        // may race subsequent focus changes; never retry an ambiguous receipt.
        let current = self.fixture_focus(pid, generation)?;
        if !same(Some(&focus), Some(&current))
            || ax_number_i32(current.as_ptr(), "AXValue") != Some(0)
        {
            return None;
        }
        Some(do_perform_action(
            current.as_ptr(),
            &CFString::new("AXPress"),
        ))
    }

    /// Explicitly scoped by the caller to a trusted test app, never a generic UI dump.
    /// Reads only AXTextArea, bounds the document before requesting AXValue and rejects
    /// changed selection/focus. A provider that does not supply a range is unsupported.
    pub fn read_text(&self, generation: u64, max_units: usize) -> Option<ReaderText> {
        if generation == 0 || generation != self.focus_generation || !reader_accessibility_trusted()
        {
            return None;
        }
        let old = self.previous_focus.as_ref()?;
        let (pid, app) = self.focused_application()?;
        if pid != self.previous_pid {
            return None;
        }
        let focus = object_attr(&app, "AXFocusedUIElement")?;
        if !same(Some(old), Some(&focus)) {
            return None;
        }
        if ax_string(focus.as_ptr(), "AXRole")?.as_str() != "AXTextArea" {
            return None;
        }
        if ax_string(focus.as_ptr(), "AXSubrole").as_deref() == Some("AXSecureTextField") {
            return None;
        }
        let count = usize::try_from(ax_number_i64(focus.as_ptr(), "AXNumberOfCharacters")?).ok()?;
        if count > max_units {
            return None;
        }
        let before = selected_range(&focus)?;
        let end = usize::try_from(before.location.checked_add(before.length)?).ok()?;
        if end > count {
            return None;
        }
        let text = read_bounded_text(&focus, count)?;
        let line = if before.length == 0 {
            visual_line(&focus, usize::try_from(before.location).ok()?, count)
        } else {
            None
        };
        let after = selected_range(&focus)?;
        // Recheck length; this detects size-changing mutations, not an atomic
        // revision or all equal-length edits. C3/C5 own revision semantics.
        if usize::try_from(ax_number_i64(focus.as_ptr(), "AXNumberOfCharacters")?).ok()? != count {
            return None;
        }
        let (now_pid, now_app) = self.focused_application()?;
        if now_pid != pid {
            return None;
        }
        let now_focus = object_attr(&now_app, "AXFocusedUIElement")?;
        if !reader_accessibility_trusted()
            || before != after
            || !same(Some(&focus), Some(&now_focus))
        {
            return None;
        }
        let start = usize::try_from(after.location).ok()?;
        let length = usize::try_from(after.length).ok()?;
        if start.checked_add(length)? > count {
            return None;
        }
        Some(ReaderText {
            text,
            start,
            length,
            line,
        })
    }
}

impl Drop for ReaderSession {
    fn drop(&mut self) {
        self.remove_observer();
    }
}

fn reconcile_foreground(ax: Option<i32>, workspace: Option<i32>) -> Option<i32> {
    match (ax, workspace) {
        (Some(a), Some(b)) if a != b => None,
        (Some(a), _) => Some(a),
        (_, Some(b)) => Some(b),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn foreground_identity_fallback_and_conflict() {
        assert_eq!(reconcile_foreground(None, Some(42)), Some(42));
        assert_eq!(reconcile_foreground(Some(42), None), Some(42));
        assert_eq!(reconcile_foreground(Some(42), Some(42)), Some(42));
        assert_eq!(reconcile_foreground(Some(42), Some(43)), None);
        assert_eq!(reconcile_foreground(None, None), None);
    }
}

fn bounded_children(ptr: AXUIElementRef, limit: usize) -> Option<Vec<AXElement>> {
    let mut array: CFArrayRef = std::ptr::null();
    let status = unsafe { safe_reader_children(ptr, isize::try_from(limit).ok()?, &mut array) };
    if matches!(status, AX_ERROR_ATTRIBUTE_UNSUPPORTED | AX_ERROR_NO_VALUE) {
        return Some(Vec::new());
    }
    if status != AX_ERROR_SUCCESS {
        return None;
    }
    if array.is_null() {
        return Some(Vec::new());
    }
    let owned = AXElement::from_owned(array as CFTypeRef);
    if unsafe { safe_cf_get_type_id(array) != safe_cf_array_get_type_id() } {
        return None;
    }
    let count = usize::try_from(unsafe { safe_cf_array_get_count(array) }).ok()?;
    if count > limit {
        return None;
    }
    let children = (0..count)
        .map(|index| {
            let child = unsafe { safe_cf_array_get_value(array, isize::try_from(index).ok()?) };
            unsafe { safe_reader_is_element(child) }.then(|| AXElement::from_borrowed(child))
        })
        .collect();
    drop(owned);
    children
}
